use std::collections::HashMap;
use std::sync::Mutex;

use gryt_core::dm_archive::{self, Content};
use gryt_core::lang::{dates::Moment, msg, tr, Msg};
use gryt_core::mls_store::{open_as, seal_as};
use gryt_core::protocol::Attachment;
use gryt_core::sealed_attachment::SealedAttachmentKey;
use gryt_core::{trf, trn};
use crate::friends::Entry;
use crate::state::ServerState;
use crate::storage::Storage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const KEY: &str = "notices";
const LABEL: &str = "gryt notices";
const KEPT: usize = 100;
const DAY: i64 = 86_400_000;
const OLDER_SHOWN: usize = 10;
const WHEN: [Msg; 5] = [msg("Today"), msg("Yesterday"), msg("Last 7 days"), msg("Last 30 days"), msg("Older")];
// Around a name in a finished sentence, so a translation can put it anywhere.
const BOLD: [char; 2] = ['\u{2}', '\u{3}'];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: String,
    pub kind: String,
    pub host: String,
    pub conversation_id: Option<String>,
    pub sender_id: Option<String>,
    pub sender: String,
    pub place: Option<String>,
    pub text: String,
    // What it did beyond writing: mention or reply.
    pub what: String,
    // Files with no words: picture, voice or file, and how many.
    pub sent: String,
    pub count: usize,
    // The message it's about, when that isn't the notice's own.
    pub about: Option<String>,
    // The thread it was written in.
    pub thread: Option<String>,
    pub emoji: Option<String>,
    pub picture: Option<Value>,
    // Opens the picture after a restart, before its chat has loaded.
    pub key: Option<SealedAttachmentKey>,
    pub at: i64,
    // The badge counts the unseen ones. Read is when the conversation itself was opened.
    pub seen: bool,
    pub read: bool,
}

// Sealed like the message archive, because these lines quote direct messages.
fn load(store: &dyn Storage) -> Option<([u8; 32], Vec<Notice>)> {
    let seed = store.seed().ok()??;
    let held = store.get(KEY).ok()?.and_then(|b| open_as(LABEL, &seed, "", &b).ok()).and_then(|b| serde_json::from_slice(&b).ok());
    Some((seed, held.unwrap_or_default()))
}

// Every server's connection writes to the same list.
fn change(store: &dyn Storage, f: impl FnOnce(&mut Vec<Notice>) -> bool) -> Option<Value> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (seed, mut list) = load(store)?;
    if !f(&mut list) {
        return None;
    }
    list.sort_by_key(|n| std::cmp::Reverse(n.at));
    list.truncate(KEPT);
    let _ = store.put(KEY, &seal_as(LABEL, &seed, "", &serde_json::to_vec(&list).ok()?));
    Some(json(&list))
}

// What only the app knows, sent along each time it asks for the list.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Phone {
    utc_offset: i64,
    servers: HashMap<String, String>,
}

fn phone() -> &'static Mutex<Phone> {
    static PHONE: std::sync::OnceLock<Mutex<Phone>> = std::sync::OnceLock::new();
    PHONE.get_or_init(Default::default)
}

fn json(list: &[Notice]) -> Value {
    let (incoming, unconfirmed, _) = crate::friends::store().groups();
    let phone = phone().lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut out = view(list, incoming.into_iter().chain(unconfirmed).collect(), &phone, crate::mls_dm::now_ms());
    out["message_requests"] = json!(message_requests(list, crate::dm_feeds::store().requests(), &phone));
    out
}

fn view(list: &[Notice], asks: Vec<Entry>, phone: &Phone, now: i64) -> Value {
    let names = |host: &str, id: Option<&str>, said: &str| name(list, &asks, host, id, said);
    let local = |ms: i64| (ms + phone.utc_offset * 60_000).div_euclid(DAY);
    // Plain messages: one row for a chat and day, or a busy chat fills the page.
    let plain = |n: &Notice| matches!(n.kind.as_str(), "dm" | "group" | "channel") && n.what.is_empty() && n.conversation_id.is_some();
    let mut merged: Vec<Vec<&Notice>> = Vec::new();
    for n in list.iter().filter(|n| !matches!(n.kind.as_str(), "friend" | "request")) {
        let same = |o: &Notice| (&o.host, &o.kind) == (&n.host, &n.kind)
            && ((n.about.is_some() && o.about == n.about) || (plain(n) && plain(o) && o.conversation_id == n.conversation_id && local(o.at) == local(n.at)));
        match merged.iter_mut().find(|g| same(g[0])) {
            Some(g) => g.push(n),
            None => merged.push(vec![n]),
        }
    }
    let mut groups: [Vec<Value>; 5] = Default::default();
    for g in &merged {
        let days = local(now) - local(g[0].at);
        groups[match days { ..1 => 0, 1 => 1, 2..=7 => 2, 8..=30 => 3, _ => 4 }].push(row(g, &names, phone, now));
    }
    let groups: Vec<Value> = groups.into_iter().enumerate().filter(|(_, rows)| !rows.is_empty()).map(|(when, rows)| {
        let short = (when == 4 && rows.len() > OLDER_SHOWN).then_some(OLDER_SHOWN);
        json!({ "title": tr(WHEN[when]), "rows": rows, "short": short })
    }).collect();
    json!({ "type": "notices", "unseen": list.iter().filter(|n| !n.seen).count(), "requests": requests(list, &asks, &names, phone), "groups": groups })
}

type Names<'a> = &'a dyn Fn(&str, Option<&str>, &str) -> String;

// Its own name first, then wherever else that person is known on that server.
fn name(list: &[Notice], asks: &[Entry], host: &str, id: Option<&str>, said: &str) -> String {
    if !said.is_empty() {
        return said.into();
    }
    let elsewhere = || {
        let id = id?;
        list.iter().find(|n| n.host == host && n.sender_id.as_deref() == Some(id) && !n.sender.is_empty()).map(|n| n.sender.clone())
            .or_else(|| asks.iter().find(|e| e.host == host && e.person.server_user_id == id)?.person.nickname.clone())
            .or_else(|| crate::dm_feeds::store().for_host(host).iter().flat_map(|c| c.members.iter().chain(&c.other)).find(|p| p.server_user_id == id).map(|p| p.nickname.clone()))
            .filter(|n| !n.is_empty())
    };
    elsewhere().unwrap_or_else(|| tr("Somebody").into())
}

fn requests(list: &[Notice], asks: &[Entry], names: Names, phone: &Phone) -> Option<Value> {
    let mut here: Vec<&Entry> = asks.iter().filter(|e| phone.servers.is_empty() || phone.servers.contains_key(&e.host)).collect();
    here.sort_by(|a, b| b.person.at.cmp(&a.person.at));
    let people: Vec<_> = here.iter().map(|e| (e.host.as_str(), e.person.server_user_id.as_str())).collect();
    let who = names(people.first()?.0, Some(people[0].1), "");
    asked(list, "friend", tr("Friend requests"), who, &people)
}

fn message_requests(list: &[Notice], waiting: Vec<gryt_core::dm::Entry>, phone: &Phone) -> Option<Value> {
    let here: Vec<_> = waiting.iter().filter(|e| phone.servers.is_empty() || phone.servers.contains_key(&e.host)).filter_map(|e| Some((e.host.as_str(), e.conversation.other.as_ref()?))).collect();
    let people: Vec<_> = here.iter().map(|(host, p)| (*host, p.server_user_id.as_str())).collect();
    asked(list, "request", tr(gryt_core::message_requests::TITLE), here.first()?.1.nickname.clone(), &people)
}

// One row on top of the page: who asked last, how many others, and a dot until it's opened.
fn asked(list: &[Notice], kind: &str, title: &str, who: String, here: &[(&str, &str)]) -> Option<Value> {
    let line = match here.len() - 1 {
        0 => who,
        n => trn!(n, "{who} + {count} other", "{who} + {count} others", who),
    };
    let unread = list.iter().any(|n| n.kind == kind && !n.read && here.iter().any(|(host, id)| *host == n.host && Some(*id) == n.sender_id.as_deref()));
    let people: Vec<Value> = here.iter().take(2).map(|(host, id)| json!({ "host": host, "id": id })).collect();
    Some(json!({ "kind": kind, "title": title, "line": line, "people": people, "unread": unread }))
}

fn row(g: &[&Notice], names: Names, phone: &Phone, now: i64) -> Value {
    let n = g[0];
    let mut people: Vec<(Option<&str>, String)> = Vec::new();
    for m in g {
        let who = (m.sender_id.as_deref(), names(&m.host, m.sender_id.as_deref(), &m.sender));
        if !people.contains(&who) {
            people.push(who);
        }
    }
    let bold = |s: &str| format!("{}{}{}", BOLD[0], s.replace(BOLD, ""), BOLD[1]);
    let who = match &people[..] {
        [a, b, rest @ ..] if !rest.is_empty() => trf!("{names} and {others}", names = format!("{}, {}", bold(&a.1), bold(&b.1)), others = bold(&trn!(rest.len(), "{count} other", "{count} others"))),
        few => gryt_core::lang::list(&few.iter().map(|p| bold(&p.1)).collect::<Vec<_>>()),
    };
    let server = phone.servers.get(&n.host).filter(|_| phone.servers.len() > 1);
    let place = n.place.as_deref().filter(|p| !p.is_empty()).map(|p| match (n.kind.as_str(), server) {
        ("channel", Some(server)) => trf!("#{channel} on {server}", channel = p.trim_start_matches('#'), server),
        ("channel", None) => format!("#{}", p.trim_start_matches('#')),
        _ => p.to_string(),
    }.replace(BOLD, ""));
    let many = if n.about.is_none() { g.len() } else { 1 };
    let room = if n.picture.is_some() { 72 } else { 96 };
    let used = wide(&sentence(n, many, &who, place.as_deref(), "").replace(BOLD, "")) + 1;
    let said = sentence(n, many, &who, place.as_deref(), &excerpt(&n.text.replace(BOLD, ""), room.max(used + 24) - used));
    let parts: Vec<Value> = said.split(BOLD).enumerate().filter(|(_, text)| !text.is_empty()).map(|(i, text)| json!({ "text": text, "bold": i % 2 == 1 })).collect();
    let kind = if !n.what.is_empty() { &n.what } else { &n.kind };
    let ids: Vec<&str> = people.iter().take(2).filter_map(|(id, _)| *id).collect();
    json!({ "id": n.id, "kind": n.kind, "badge": kind, "emoji": n.emoji, "host": n.host, "conversation_id": n.conversation_id, "message_id": n.about.as_ref().unwrap_or(&n.id), "thread_id": n.thread,
            "people": ids, "parts": parts, "age": age(n.at, now, phone.utc_offset), "picture": n.picture, "read": g.iter().all(|m| m.read) })
}

fn sentence(n: &Notice, many: usize, who: &str, place: Option<&str>, text: &str) -> String {
    match (n.kind.as_str(), n.what.as_str(), n.sent.as_str(), place) {
        ("security" | "device", ..) => format!("{who} {text}"),
        ("reaction", ..) => trf!("{who} reacted to: {text}", who, text),
        ("call", ..) => trf!("{who} called you", who),
        ("invite", ..) => trf!("{who} invited you to {server}", who, server = text),
        (_, "mention", _, Some(place)) => trf!("{who} mentioned you in {place}: {text}", who, place, text),
        (_, "mention", _, None) => trf!("{who} mentioned you: {text}", who, text),
        (_, "reply", _, Some(place)) => trf!("{who} replied to you in {place}: {text}", who, place, text),
        (_, "reply", _, None) => trf!("{who} replied to you: {text}", who, text),
        (_, _, "", Some(place)) if many > 1 => trn!(many, "{who} sent {count} message in {place}: {text}", "{who} sent {count} messages in {place}: {text}", who, place, text),
        (_, _, "", None) if many > 1 => trn!(many, "{who} sent you {count} message: {text}", "{who} sent you {count} messages: {text}", who, text),
        (_, _, "picture", Some(place)) => trn!(n.count, "{who} sent a picture in {place}", "{who} sent {count} pictures in {place}", who, place),
        (_, _, "picture", None) => trn!(n.count, "{who} sent a picture", "{who} sent {count} pictures", who),
        (_, _, "voice", Some(place)) => trf!("{who} sent a voice message in {place}", who, place),
        (_, _, "voice", None) => trf!("{who} sent a voice message", who),
        (_, _, "file", Some(place)) => trn!(n.count, "{who} sent a file in {place}", "{who} sent {count} files in {place}", who, place),
        (_, _, "file", None) => trn!(n.count, "{who} sent a file", "{who} sent {count} files", who),
        (_, _, _, Some(place)) => trf!("{who} wrote in {place}: {text}", who, place, text),
        _ => trf!("{who} wrote to you: {text}", who, text),
    }
}

// Letters drawn about twice as wide count twice.
fn wide(text: &str) -> usize {
    text.chars().map(|c| if c as u32 >= 0x1100 { 2 } else { 1 }).sum()
}

// Cut here, so the age after it always has room on the third line.
fn excerpt(text: &str, room: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    for w in words {
        let gap = usize::from(!out.is_empty());
        if wide(&out) + gap + wide(w) > room {
            if out.is_empty() {
                let mut left = room;
                out = w.chars().take_while(|c| { let n = wide(c.encode_utf8(&mut [0; 4])); let fits = n <= left; left = left.saturating_sub(n); fits }).collect();
            }
            return out.trim_end_matches(|c: char| ",.;:".contains(c)).to_string() + "…";
        }
        out.push_str(if gap == 1 { " " } else { "" });
        out.push_str(w);
    }
    out
}

fn age(at: i64, now: i64, utc_offset: i64) -> String {
    let gone = (now - at).max(0);
    let since = match gone / 60_000 {
        0 => return tr("now").into(),
        m @ 1..60 => trf!("{count} min", count = m),
        m @ 60..1440 => trf!("{count} h", count = m / 60),
        m if m < 7 * 1440 => trf!("{count} d", count = m / 1440),
        _ => {
            let [then, today] = [at, now].map(|ms| Moment::utc(ms + utc_offset * 60_000));
            then.show(if then.year == today.year { tr("{day} {mon}") } else { tr("{day} {mon} {year}") })
        }
    };
    since.replace(' ', "\u{a0}")
}

// The list to show when this one is new, None when it was there already.
pub fn add(store: Option<&dyn Storage>, notice: Notice) -> Option<Value> {
    change(store?, |list| {
        match list.iter_mut().find(|n| n.id == notice.id) {
            // A tapped push knows less than the message itself, which can land after it.
            Some(n) if n.sender_id.is_none() && notice.sender_id.is_some() => *n = Notice { at: n.at, seen: n.seen, read: n.read, ..notice },
            Some(_) => return false,
            None => list.push(notice),
        }
        true
    })
}

// What opens the kept pictures from this server: conversation, file and key.
pub fn picture_keys(store: &dyn Storage, host: &str) -> Vec<(String, String, SealedAttachmentKey)> {
    let kept = load(store).map(|(_, list)| list).unwrap_or_default();
    kept.into_iter().filter(|n| n.host == host).filter_map(|n| Some((n.conversation_id?, n.picture?["id"].as_str()?.to_string(), n.key?))).collect()
}

pub fn sent(wordless: bool, files: &[Attachment]) -> &'static str {
    match files {
        [_, ..] if wordless && files.iter().all(Attachment::is_image) => "picture",
        [one] if wordless && one.voice.is_some() => "voice",
        [_, ..] if wordless => "file",
        _ => "",
    }
}

pub fn from_message(host: &str, st: &ServerState, m: &gryt_core::protocol::Message, banner: &Value, picture: impl FnOnce(&Attachment) -> (Value, Option<SealedAttachmentKey>)) -> Notice {
    let text = |key: &str| banner[key].as_str().map(String::from);
    let group = crate::dm_feeds::store().for_host(host).into_iter().find(|c| c.conversation_id == m.conversation_id);
    let mine = |id: &str| st.messages.iter().chain(st.cache.values().flatten()).any(|o| o.message_id == id && o.sender_id.as_deref() == Some(&st.me));
    let what = if st.mentions_me(m, false) { "mention" } else if m.reply_to.as_deref().is_some_and(mine) { "reply" } else { "" };
    let (picture, key) = m.files().iter().find(|a| a.is_image() && !a.deleted).map(picture).unzip();
    Notice {
        id: m.message_id.clone(),
        kind: if group.is_some() { "group" } else { "channel" }.into(),
        host: host.into(),
        conversation_id: Some(m.conversation_id.clone()),
        sender_id: m.sender_id.clone(),
        sender: text("sender").unwrap_or_default(),
        place: text("channel").or_else(|| group.as_ref().map(gryt_core::dm::conversation_title)),
        text: text("text").unwrap_or_default(),
        what: what.into(),
        thread: m.thread_id.clone().filter(|t| !t.is_empty()),
        sent: sent(m.body().trim().is_empty(), m.files()).into(),
        count: m.files().len(),
        picture,
        key: key.flatten(),
        at: m.created_at_ms().unwrap_or_else(crate::mls_dm::now_ms),
        ..Default::default()
    }
}

pub fn dm_keys(attachments: Option<&serde_json::Map<String, Value>>) -> Vec<(String, SealedAttachmentKey)> {
    attachments.into_iter().flatten().filter_map(|(id, k)| Some((id.clone(), serde_json::from_value(k.clone()).ok()?))).collect()
}

pub fn dm_file(id: &str, k: &SealedAttachmentKey) -> Attachment {
    Attachment { file_id: id.into(), mime: k.mime.clone(), size: k.size, original_name: k.name.clone(), width: k.width, height: k.height, voice: k.voice.clone(), open_sealed: true, ..Default::default() }
}

// One that came while the app was closed counts too. The banner is only for live ones.
pub fn from_direct(host: &str, st: &ServerState, conversation_id: &str, sender: &str, at: i64, content: &Content, picture: impl FnOnce(&Attachment) -> Value) -> Option<Notice> {
    let Content::Message { id, text: written, attachments, .. } = content else { return None };
    if *sender == st.me {
        return None;
    }
    let text = gryt_core::mentions::plain_text(&dm_archive::notification_line(content)?, &|_, _| None);
    let (rows, keys): (Vec<_>, Vec<_>) = dm_keys(attachments.as_ref()).into_iter().map(|(id, key)| (dm_file(&id, &key), key)).unzip();
    let (picture, key) = rows.iter().zip(keys).find(|(row, _)| row.is_image()).map(|(row, key)| (picture(row), key)).unzip();
    Some(Notice {
        id: id.clone(),
        kind: "dm".into(),
        host: host.into(),
        conversation_id: Some(conversation_id.into()),
        sender_id: Some(sender.into()),
        sender: st.members.iter().find(|m| m.id == sender).map(|m| m.name.clone()).unwrap_or_default(),
        text,
        sent: sent(written.trim().is_empty(), &rows).into(),
        count: rows.len(),
        picture,
        key,
        at,
        ..Default::default()
    })
}

pub fn friend_requests(store: Option<&dyn Storage>, host: &str) -> Option<Value> {
    let (incoming, ..) = crate::friends::store().groups();
    let asks = incoming.into_iter().filter(|e| e.host == host).map(|e| Notice {
        id: format!("friend/{host}/{}", e.person.server_user_id),
        kind: "friend".into(),
        host: host.into(),
        sender: e.person.nickname.clone().unwrap_or_default(),
        sender_id: Some(e.person.server_user_id),
        at: crate::mls_dm::now_ms(),
        ..Default::default()
    });
    asks.for_each(|n| drop(add(store, n)));
    list(store)
}

pub fn told_requests(store: Option<&dyn Storage>, host: &str) -> Option<Value> {
    for e in crate::dm_feeds::store().requests().into_iter().filter(|e| e.host == host) {
        let Some(from) = e.conversation.other else { continue };
        let at = e.conversation.last_message_at.unwrap_or_default();
        add(store, Notice {
            id: format!("request/{host}/{}/{at}", e.conversation.conversation_id),
            kind: "request".into(),
            host: host.into(),
            sender: from.nickname,
            sender_id: Some(from.server_user_id),
            at: gryt_core::protocol::iso_to_ms(&at).unwrap_or_else(crate::mls_dm::now_ms),
            ..Default::default()
        });
    }
    list(store)
}

pub fn list(store: Option<&dyn Storage>) -> Option<Value> {
    Some(json(&load(store?)?.1))
}

pub fn handle(store: Option<&dyn Storage>, command: &Value) -> Option<Value> {
    let store = store?;
    let text = |key: &str| command[key].as_str();
    match text("type") {
        Some("notices_read") => change(store, |list| {
            let mut any = false;
            for n in list.iter_mut().filter(|n| !n.read) {
                let here = text("kind").is_none_or(|k| k == n.kind) && text("host").is_none_or(|h| h == n.host) && text("conversation_id").is_none_or(|c| Some(c) == n.conversation_id.as_deref());
                n.read = here;
                n.seen |= here;
                any |= here;
            }
            any
        }),
        Some("notices_seen") => change(store, |list| list.iter_mut().filter(|n| !n.seen).map(|n| n.seen = true).count() > 0),
        Some("notices_clear") => change(store, |list| {
            list.retain(|n| text("host").is_some_and(|h| h != n.host));
            true
        }),
        _ => {
            if let Ok(told) = serde_json::from_value(command.clone()) {
                *phone().lock().unwrap_or_else(|e| e.into_inner()) = told;
            }
            Some(json(&load(store).map(|(_, list)| list).unwrap_or_default()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::Memory;

    fn notice(id: &str, conversation: &str, at: i64) -> Notice {
        Notice { id: id.into(), kind: "dm".into(), host: "h".into(), conversation_id: Some(conversation.into()), text: "a secret".into(), at, ..Default::default() }
    }

    fn first(v: &Value) -> &Value {
        &v["groups"][0]["rows"][0]
    }

    fn said(row: &Value) -> String {
        row["parts"].as_array().unwrap().iter().map(|p| p["text"].as_str().unwrap()).collect()
    }

    fn ask(host: &str, id: &str, nickname: &str, at: &str) -> Entry {
        Entry { host: host.into(), person: gryt_core::friend_list::Person { server_user_id: id.into(), nickname: Some(nickname.into()), at: at.into() } }
    }

    // 2026-12-28 12:00 UTC.
    const NOW: i64 = 1_798_459_200_000;
    const HOUR: i64 = 3_600_000;

    #[test]
    fn days_fall_into_groups_by_the_phones_own_midnight() {
        let at = |hours: i64| Notice { sender: "Finch".into(), ..notice(&hours.to_string(), &hours.to_string(), NOW - hours * HOUR) };
        let list: Vec<Notice> = [1, 13, 24 * 7, 24 * 8, 24 * 30, 24 * 31].map(at).into();
        let titles = |v: &Value| v["groups"].as_array().unwrap().iter().map(|g| (g["title"].as_str().unwrap().to_string(), g["rows"].as_array().unwrap().len())).collect::<Vec<_>>();
        let of = |a: &[(&str, usize)]| a.iter().map(|(t, n)| (t.to_string(), *n)).collect::<Vec<_>>();
        assert_eq!(titles(&view(&list, vec![], &Phone::default(), NOW)), of(&[("Today", 1), ("Yesterday", 1), ("Last 7 days", 1), ("Last 30 days", 2), ("Older", 1)]));
        assert_eq!(titles(&view(&list, vec![], &Phone { utc_offset: 60, ..Default::default() }, NOW))[0], ("Today".to_string(), 2));
        assert_eq!(view(&[], vec![], &Phone::default(), NOW)["groups"], json!([]));
        let old: Vec<Notice> = (0..12).map(|i| at(24 * 40 + i)).collect();
        assert_eq!(view(&old, vec![], &Phone::default(), NOW)["groups"][0]["short"], 10);
        assert_eq!(view(&old[..10], vec![], &Phone::default(), NOW)["groups"][0]["short"], Value::Null);
    }

    #[test]
    fn ages_are_short_and_a_date_after_a_week() {
        let ago = |ms: i64| age(NOW - ms, NOW, 0).replace('\u{a0}', " ");
        assert_eq!([ago(5_000), ago(12 * 60_000), ago(4 * HOUR), ago(3 * DAY), ago(8 * DAY), ago(400 * DAY), ago(-HOUR)], ["now", "12 min", "4 h", "3 d", "20 Dec", "23 Nov 2025", "now"]);
        assert_eq!(age(NOW - 8 * DAY, NOW, 13 * 60), "21\u{a0}Dec");
    }

    #[test]
    fn each_kind_says_what_happened() {
        let phone = Phone::default();
        let base = Notice { sender: "Finch".into(), text: "Pasta or pizza?".into(), place: Some("general".into()), ..notice("a", "c", NOW) };
        let line = |n: Notice, phone: &Phone| said(first(&view(&[n], vec![], phone, NOW)));
        let of = |kind: &str, what: &str| Notice { kind: kind.into(), what: what.into(), ..base.clone() };
        assert_eq!(line(Notice { place: None, ..of("dm", "") }, &phone), "Finch wrote to you: Pasta or pizza?");
        assert_eq!(line(of("channel", ""), &phone), "Finch wrote in #general: Pasta or pizza?");
        assert_eq!(line(of("channel", "mention"), &phone), "Finch mentioned you in #general: Pasta or pizza?");
        assert_eq!(line(of("group", "reply"), &phone), "Finch replied to you in general: Pasta or pizza?");
        let two = Phone { servers: HashMap::from([("h".into(), "Pond".into()), ("i".into(), "Lake".into())]), ..Default::default() };
        assert_eq!(line(of("channel", ""), &two), "Finch wrote in #general on Pond: Pasta or pizza?");
        assert_eq!(line(Notice { sent: "picture".into(), count: 1, place: None, ..of("dm", "") }, &phone), "Finch sent a picture");
        assert_eq!(line(Notice { sent: "picture".into(), count: 3, ..of("channel", "") }, &phone), "Finch sent 3 pictures in #general");
        assert_eq!(line(Notice { sender: "\u{3}Fi{who}\u{2}".into(), ..of("dm", "reply") }, &phone), "Fi{who} replied to you in general: Pasta or pizza?");
        assert_eq!(first(&view(&[of("channel", "mention")], vec![], &phone, NOW))["parts"], json!([{ "text": "Finch", "bold": true }, { "text": " mentioned you in #general: Pasta or pizza?", "bold": false }]));
        assert_eq!(line(Notice { sender: "New sign-in".into(), text: "Approve it if it’s you.".into(), ..of("security", "") }, &phone), "New sign-in Approve it if it’s you.");
        assert_eq!(first(&view(&[of("channel", "mention")], vec![], &phone, NOW))["badge"], "mention");
    }

    #[test]
    fn reactions_to_one_message_share_a_row() {
        let react = |i: i64, who: &str| Notice { kind: "reaction".into(), about: Some("m".into()), emoji: Some("🦉".into()), sender: who.into(), sender_id: Some(who.into()), text: "Pasta or pizza?".into(), read: true, ..notice(&format!("r{i}"), "c", NOW - i * HOUR) };
        let names = ["Finch", "Heron", "Otter", "Wren", "Finch"];
        let list: Vec<Notice> = names.iter().enumerate().map(|(i, who)| react(i as i64, who)).collect();
        let shown = |n: usize| said(first(&view(&list[..n], vec![], &Phone::default(), NOW)));
        assert_eq!([shown(1), shown(2), shown(3), shown(5)], ["Finch reacted to: Pasta or pizza?", "Finch and Heron reacted to: Pasta or pizza?", "Finch, Heron and 1 other reacted to: Pasta or pizza?", "Finch, Heron and 2 others reacted to: Pasta or pizza?"]);
        let v = view(&[react(0, "Finch"), Notice { read: false, ..react(30, "Heron") }, Notice { about: Some("other".into()), ..react(1, "Otter") }], vec![], &Phone::default(), NOW);
        assert_eq!((v["groups"].as_array().unwrap().len(), v["groups"][0]["rows"].as_array().unwrap().len()), (1, 2));
        assert_eq!((&first(&v)["read"], &first(&v)["message_id"], &first(&v)["people"]), (&json!(false), &json!("m"), &json!(["Finch", "Heron"])));
    }

    #[test]
    fn a_busy_chat_shares_a_row_for_the_day() {
        let wrote = |i: i64, c: &str| Notice { sender: "Finch".into(), text: format!("line {i}"), read: i != 2, ..notice(&format!("n{i}"), c, NOW - i * HOUR) };
        let asked = Notice { what: "reply".into(), ..wrote(3, "c") };
        let v = view(&[wrote(0, "c"), wrote(1, "d"), wrote(2, "c"), asked, wrote(30, "c")], vec![], &Phone::default(), NOW);
        let rows = |g: usize| v["groups"][g]["rows"].as_array().unwrap().iter().map(said).collect::<Vec<_>>();
        assert_eq!(rows(0), ["Finch sent you 2 messages: line 0", "Finch wrote to you: line 1", "Finch replied to you: line 3"]);
        assert_eq!((rows(1), &first(&v)["message_id"], &first(&v)["read"]), (vec!["Finch wrote to you: line 30".to_string()], &json!("n0"), &json!(false)));
    }

    #[test]
    fn a_long_message_leaves_room_for_the_age() {
        assert_eq!(excerpt("one  two\nthree four", 13), "one two three…");
        assert_eq!(excerpt("abcdefgh", 4), "abcd…");
        assert_eq!(excerpt("鳥鳥鳥", 4), "鳥鳥…");
        let long = Notice { sender: "Finch".into(), text: "word ".repeat(80), ..notice("a", "c", NOW) };
        assert!(wide(&said(first(&view(&[long.clone()], vec![], &Phone::default(), NOW)))) <= 96);
        assert!(wide(&said(first(&view(&[Notice { picture: Some(json!({})), ..long }], vec![], &Phone::default(), NOW)))) <= 72);
    }

    #[test]
    fn requests_sit_on_top_and_leave_the_list() {
        let asked = Notice { kind: "friend".into(), sender_id: Some("f".into()), sender: "Finch".into(), ..notice("friend/h/f", "c", NOW) };
        let asks = || vec![ask("h", "o", "Otter", "2026-12-01"), ask("h", "f", "Finch", "2026-12-27"), ask("gone", "x", "Wren", "2026-12-28")];
        let here = Phone { servers: HashMap::from([("h".into(), "Pond".into())]), ..Default::default() };
        let v = view(&[asked.clone()], asks(), &here, NOW);
        assert_eq!((&v["groups"], &v["unseen"], &v["requests"]["line"], &v["requests"]["unread"]), (&json!([]), &json!(1), &json!("Finch + 1 other"), &json!(true)));
        assert_eq!(v["requests"]["people"], json!([{ "host": "h", "id": "f" }, { "host": "h", "id": "o" }]));
        let one = view(&[Notice { read: true, ..asked }], asks()[1..2].to_vec(), &here, NOW);
        assert_eq!((&one["requests"]["line"], &one["requests"]["unread"]), (&json!("Finch"), &json!(false)));
        assert_eq!(view(&[], vec![], &here, NOW)["requests"], Value::Null);
    }

    #[test]
    fn message_requests_have_a_row_of_their_own() {
        let from = |host: &str, id: &str, name: &str| gryt_core::dm::Entry { host: host.into(), conversation: serde_json::from_value(json!({ "conversation_id": id, "other": { "server_user_id": id, "nickname": name } })).unwrap() };
        let told = Notice { kind: "request".into(), sender_id: Some("w".into()), ..notice("request/h/w", "c", NOW) };
        let here = Phone { servers: HashMap::from([("h".into(), "Pond".into())]), ..Default::default() };
        let v = message_requests(&[told.clone()], vec![from("gone", "x", "Otter"), from("h", "w", "Wren"), from("h", "f", "Finch")], &here).unwrap();
        assert_eq!((&v["kind"], &v["title"], &v["line"], &v["unread"]), (&json!("request"), &json!("Message requests"), &json!("Wren + 1 other"), &json!(true)));
        assert_eq!(message_requests(&[], vec![from("h", "w", "Wren")], &here).unwrap()["unread"], false);
        assert_eq!(message_requests(&[told.clone()], vec![], &here), None);
        assert_eq!(view(&[told], vec![], &here, NOW)["groups"], json!([]), "it's never a line in the list");
    }

    #[test]
    fn the_message_itself_fills_in_a_tapped_push() {
        let store = Memory::default();
        store.put_seed(&[7; 32]).unwrap();
        add(Some(&store), notice("a", "c", 1));
        let full = add(Some(&store), Notice { sender_id: Some("f".into()), sender: "Finch".into(), ..notice("a", "c", 9) }).unwrap();
        assert_eq!(first(&full)["people"], json!(["f"]));
        assert!(add(Some(&store), Notice { sender_id: Some("f".into()), ..notice("a", "c", 9) }).is_none());
    }

    #[test]
    fn keeps_the_newest_once_each_and_never_in_the_clear() {
        let store = Memory::default();
        assert!(add(Some(&store), notice("a", "c", 1)).is_none(), "nothing to seal with yet");
        store.put_seed(&[7; 32]).unwrap();
        assert_eq!(add(Some(&store), notice("a", "c", 1)).unwrap()["unseen"], 1);
        assert!(add(Some(&store), notice("a", "c", 1)).is_none());
        let list = add(Some(&store), notice("b", "d", 2)).unwrap();
        assert_eq!(first(&list)["id"], "b");
        assert!(!String::from_utf8_lossy(&store.get(KEY).unwrap().unwrap()).contains("secret"));
        for i in 0..KEPT as i64 + 20 {
            add(Some(&store), notice(&format!("n{i}"), "c", 10 + i));
        }
        let all = handle(Some(&store), &json!({ "type": "notices" })).unwrap();
        assert_eq!(all["unseen"], KEPT);
        assert_eq!(first(&all)["id"], format!("n{}", KEPT + 19));
    }

    #[test]
    fn reading_one_conversation_leaves_the_others_unread() {
        let store = Memory::default();
        store.put_seed(&[7; 32]).unwrap();
        add(Some(&store), notice("a", "c", 1));
        add(Some(&store), notice("b", "d", 2));
        let read = handle(Some(&store), &json!({ "type": "notices_read", "host": "h", "conversation_id": "c" })).unwrap();
        assert_eq!((first(&read)["read"].as_bool(), read["groups"][0]["rows"][1]["read"].as_bool()), (Some(false), Some(true)));
        assert!(handle(Some(&store), &json!({ "type": "notices_read", "host": "h", "conversation_id": "c" })).is_none());
        let seen = handle(Some(&store), &json!({ "type": "notices_seen" })).unwrap();
        assert_eq!((seen["unseen"].as_i64(), first(&seen)["read"].as_bool()), (Some(0), Some(false)));
        assert!(handle(Some(&store), &json!({ "type": "notices_seen" })).is_none());
        assert!(handle(Some(&store), &json!({ "type": "notices_read", "kind": "friend" })).is_none());
        assert_eq!(first(&handle(Some(&store), &json!({ "type": "notices_read" })).unwrap())["read"], true);
        assert_ne!(handle(Some(&store), &json!({ "type": "notices_clear", "host": "another" })).unwrap()["groups"], json!([]));
        assert_eq!(handle(Some(&store), &json!({ "type": "notices_clear" })).unwrap()["groups"], json!([]));
    }
}
