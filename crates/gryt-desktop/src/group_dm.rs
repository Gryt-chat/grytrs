use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::dm_privacy::{Blocked, Decision};
use gryt_core::protocol::Message;
use gryt_core::sealed_message::{self as sm, SealDecision};
use gryt_core::seed::DmKeyPair;
use gryt_core::session::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::composer::Staged;
use crate::{toasts, Shared};

static KEYS: LazyLock<Mutex<HashMap<String, (String, DmKeyPair, String)>>> = LazyLock::new(Default::default);
static PLAINTEXT_OK: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
static SEALED_V1: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
static SETTLED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
static OLDER: LazyLock<Mutex<HashMap<String, (bool, bool)>>> = LazyLock::new(Default::default);
static WAITING: LazyLock<Mutex<Vec<(UnboundedSender<Command>, Held)>>> = LazyLock::new(Default::default);

#[derive(Clone)]
pub struct Held {
    pub conversation_id: String,
    pub text: String,
    pub reply_to: Option<String>,
    pub files: Vec<Staged>,
    pub edit: Option<String>,
    pub edit_files: bool,
    pub asked_for: Option<String>,
}

pub fn set_keys(shared: &Arc<Mutex<Shared>>, scope: &str, me: &str, keys: DmKeyPair) {
    let host = shared.lock().expect("ui state").host.clone();
    KEYS.lock().expect("dm keys").insert(host, (me.to_string(), keys, scope.to_string()));
    reopen(shared);
    flush(shared);
}

pub fn settle(shared: &Arc<Mutex<Shared>>) {
    SETTLED.lock().expect("settled").insert(shared.lock().expect("ui state").host.clone());
    reopen(shared);
}

// Rows wait while their sender has no pin, so this runs again whenever member keys are evaluated.
pub fn reopen(shared: &Arc<Mutex<Shared>>) {
    let mut st = shared.lock().expect("ui state");
    let host = st.host.clone();
    let mut files = BTreeMap::new();
    for list in st.state.lists_mut() {
        for m in list.iter_mut() {
            files.extend(open_one(&host, m).into_iter().map(|(id, k)| (id, (m.conversation_id.clone(), k))));
        }
    }
    st.revision += 1;
    drop(st);
    for (id, (conversation, key)) in files {
        crate::sealed_files::register(&id, &conversation, key, shared.clone());
    }
    crate::wake();
}

pub fn flush(shared: &Arc<Mutex<Shared>>) {
    let waiting = std::mem::take(&mut *WAITING.lock().expect("group waiting"));
    for (commands, held) in waiting {
        send(shared, commands, held, false);
    }
}

fn open_one(host: &str, m: &mut Message) -> BTreeMap<String, gryt_core::sealed_attachment::SealedAttachmentKey> {
    if m.sealed.is_none() {
        return BTreeMap::new();
    }
    let keys = KEYS.lock().expect("dm keys");
    let Some((me, k, scope)) = keys.get(host) else { return sm::open_row(m, None, |_| None, false) };
    let settled = SETTLED.lock().expect("settled").contains(host);
    sm::open_row(m, Some((me, k)), |sender| if sender == me { Some(k.public_key) } else { crate::mls_desktop::pinned_dm_key(scope, sender) }, settled)
}

pub fn open(shared: &Arc<Mutex<Shared>>, host: &str, m: &mut Message) {
    for (id, key) in open_one(host, m) {
        crate::sealed_files::register(&id, &m.conversation_id, key, shared.clone());
    }
}

// Also a 1:1 DM in sealed_v1 mode, which Gryt sends down this same server path.
pub fn group(host: &str, conversation_id: &str) -> Option<gryt_core::dm::Conversation> {
    let sealed_v1 = SEALED_V1.lock().expect("sealed v1").contains(&format!("{host}::{conversation_id}"));
    crate::dm_feeds::store().for_host(host).into_iter().find(|c| c.conversation_id == conversation_id && (c.is_group() || sealed_v1))
}

pub fn set_sealed_v1(host: &str, conversation_id: &str, on: bool) -> bool {
    let key = format!("{host}::{conversation_id}");
    let mut set = SEALED_V1.lock().expect("sealed v1");
    if on {
        set.insert(key)
    } else {
        set.remove(&key)
    }
}

pub fn open_group(st: &Shared) -> Option<String> {
    match (st.panel, st.dm_open.as_ref(), st.mls.is_some()) {
        (crate::Panel::Messages, Some(c), true) if group(&st.host, c).is_some() => Some(c.clone()),
        _ => None,
    }
}

pub fn older(host: &str, conversation_id: &str) -> (bool, bool) {
    OLDER.lock().expect("group older").get(&format!("{host}/{conversation_id}")).copied().unwrap_or_default()
}

pub fn load_older(st: &Shared, conversation_id: &str) -> Option<Command> {
    let key = format!("{}/{conversation_id}", st.host);
    let mut all = OLDER.lock().expect("group older");
    let (loading, exhausted) = all.get(&key).copied().unwrap_or_default();
    let rows = st.state.cache.get(conversation_id).map(Vec::as_slice).unwrap_or_default();
    let (before, before_id) = gryt_core::chat_view::older_cursor(rows, loading, exhausted)?;
    all.insert(key, (true, false));
    Some(Command::FetchBefore { conversation_id: conversation_id.to_string(), limit: crate::PAGE, before, before_id: Some(before_id) })
}

// The one that's read stays whole, so it never jumps.
pub fn cap_history(st: &mut Shared) {
    let reading = open_group(st);
    for id in st.state.cap_cache(reading.as_deref()) {
        OLDER.lock().expect("group older").remove(&format!("{}/{id}", st.host));
    }
}

pub fn fetch_refused(host: &str) {
    let prefix = format!("{host}/");
    for (key, (loading, _)) in OLDER.lock().expect("group older").iter_mut() {
        if key.starts_with(&prefix) {
            *loading = false;
        }
    }
}

pub fn paged(host: &str, of: &gryt_core::protocol::PageOf, got: usize) -> bool {
    let Some(id) = of.conversation_id.as_str().filter(|id| group(host, id).is_some()) else { return false };
    let more = gryt_core::chat_view::has_older(of, got, crate::PAGE as usize);
    OLDER.lock().expect("group older").insert(format!("{host}/{id}"), (false, !more));
    true
}

pub fn decision(st: &Shared, c: &gryt_core::dm::Conversation) -> SealDecision {
    let keys = KEYS.lock().expect("dm keys");
    let me = keys.get(&st.host).map(|(me, k, _)| (me.as_str(), k.public_key));
    sm::decide_for_members(c.members.iter().map(|m| m.server_user_id.as_str()), &st.key_states, me)
}

pub fn shown(d: &SealDecision) -> (Decision, Vec<Blocked>) {
    match d {
        SealDecision::Seal(_) => (Decision::Seal, Vec::new()),
        SealDecision::Plaintext(b) => (
            Decision::Plaintext,
            b.iter()
                .map(|(_, r)| match r {
                    sm::Blocked::Changed => Blocked::Changed,
                    sm::Blocked::Unusable => Blocked::Unusable,
                    sm::Blocked::NoKey => Blocked::NoKey,
                    sm::Blocked::OwnKey => Blocked::OwnKey,
                    sm::Blocked::Conflict => Blocked::Conflict,
                    sm::Blocked::Claimed => Blocked::Claimed,
                })
                .collect(),
        ),
    }
}

fn gate_key(conversation_id: &str, d: &SealDecision) -> Option<String> {
    let SealDecision::Plaintext(blocked) = d else { return None };
    let mut who: Vec<String> = blocked.iter().map(|(m, r)| format!("{m}:{}", r.as_str())).collect();
    who.sort();
    Some(format!("{conversation_id}::{}", who.join("|")))
}

pub fn send(shared: &Arc<Mutex<Shared>>, commands: UnboundedSender<Command>, mut held: Held, asked: bool) {
    if held.edit.is_none() {
        crate::let_in::store().wrote(&shared.lock().expect("ui state").host.clone(), &held.conversation_id);
    }
    let (host, decision, edited) = {
        let mut st = shared.lock().expect("ui state");
        let Some(c) = group(&st.host, &held.conversation_id) else { return };
        if !KEYS.lock().expect("dm keys").contains_key(&st.host) || st.key_states.is_empty() {
            let first = WAITING.lock().expect("group waiting").is_empty();
            WAITING.lock().expect("group waiting").push((commands, held));
            if first {
                toasts::push(&mut st, toasts::line("group-waiting", tr("Waiting for encryption keys to load. Your message goes out once they have."), toasts::Tone::Plain, crate::now_ms()));
            }
            return;
        }
        let row = |id: &String| st.state.cache.get(&held.conversation_id).and_then(|rows| rows.iter().find(|m| &m.message_id == id).cloned());
        let edited = held.edit.as_ref().map(row);
        (st.host.clone(), decision(&st, &c), edited)
    };
    match edited {
        Some(None) => return failed(shared, tr("Not edited: that message isn't loaded.").into()),
        Some(Some(m)) if !m.readable() => return failed(shared, tr("Not edited: that message hasn't opened on this device.").into()),
        Some(Some(m)) if m.sealed.is_some() => return edit_sealed(shared, commands, held, &m, decision, &host),
        _ => {}
    }
    let gate = gate_key(&held.conversation_id, &decision).or_else(|| held.edit.as_ref().map(|_| format!("{}::edit", held.conversation_id)));
    if let Some(key) = gate {
        let mut ok = PLAINTEXT_OK.lock().expect("plaintext ok");
        if asked && held.asked_for.as_deref() == Some(key.as_str()) {
            if held.edit.is_none() {
                ok.insert(key);
            }
        } else if held.edit.is_some() || !ok.contains(&key) {
            held.asked_for = Some(key);
            shared.lock().expect("ui state").group_plaintext = Some(held);
            crate::wake();
            return;
        }
    }
    let keys = KEYS.lock().expect("dm keys").get(&host).map(|(_, k, _)| DmKeyPair { private_key: k.private_key, public_key: k.public_key });
    let Held { conversation_id, text, reply_to, files, edit, edit_files, .. } = held;
    if let Some(message_id) = edit {
        let command = Command::Edit { conversation_id, message_id, text, attachments: None };
        if edit_files {
            crate::attach_upload::edit(shared, commands, files, command);
        } else {
            let _ = commands.send(command);
        }
        return;
    }
    let keys = match (&decision, keys) {
        (SealDecision::Plaintext(_), _) => {
            let command = Command::Send { thread_id: None, conversation_id, text, reply_to, attachments: Vec::new() };
            if files.is_empty() {
                let _ = commands.send(command);
            } else {
                crate::attach_upload::send(shared, commands, files, command);
            }
            return;
        }
        (SealDecision::Seal(_), None) => return failed(shared, tr("Not sent: this device's key isn't ready yet.").into()),
        (SealDecision::Seal(_), Some(k)) => k,
    };
    let shared = shared.clone();
    let (base, token) = {
        let st = shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    std::thread::spawn(move || {
        let (ids, uploaded) = match crate::attach_upload::upload_sealed(&base, &token, &conversation_id, &files) {
            Ok(up) => up,
            Err(why) => return failed(&shared, why),
        };
        crate::attach_upload::forget_recordings(&files);
        let files = uploaded;
        match sm::seal_for_conversation(&text, &conversation_id, &keys, &decision, &files) {
            Ok(Some(sealed)) => {
                let _ = commands.send(Command::SendSealed { conversation_id, sealed, reply_to, attachments: ids });
                crate::wake();
            }
            Ok(None) => {}
            Err(why) => failed(&shared, trf!("Not sent: {why}", why)),
        }
    });
}

// The envelope holds the only copy of each file's key, so every kept file goes back in.
fn edit_sealed(shared: &Arc<Mutex<Shared>>, commands: UnboundedSender<Command>, held: Held, row: &Message, decision: SealDecision, host: &str) {
    let Held { conversation_id, text, files, edit, edit_files, .. } = held;
    let Some(message_id) = edit else { return };
    let files: Vec<Staged> = if edit_files { files } else { row.files().iter().filter(|f| !f.deleted).map(|f| Staged::kept(f, None)).collect() };
    let draft = crate::attach_upload::Draft { dm: true, conversation_id: conversation_id.clone(), thread_id: None, text: text.clone(), files: files.clone(), reply_to: None, edit: Some(message_id.clone()) };
    let keys = KEYS.lock().expect("dm keys").get(host).map(|(_, k, _)| DmKeyPair { private_key: k.private_key, public_key: k.public_key });
    let (SealDecision::Seal(_), Some(keys)) = (&decision, keys) else {
        return crate::attach_upload::restore(shared, draft, tr("Not edited: this conversation can't be encrypted right now, and the edit would go out readable.").into());
    };
    let shared = shared.clone();
    let (base, token) = {
        let st = shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    std::thread::spawn(move || {
        let fresh: Vec<Staged> = files.iter().filter(|f| f.kept.is_none()).cloned().collect();
        let (new_ids, new_keys) = match crate::attach_upload::upload_sealed(&base, &token, &conversation_id, &fresh) {
            Ok(up) => up,
            Err(why) => return crate::attach_upload::restore(&shared, draft, why),
        };
        crate::attach_upload::forget_recordings(&fresh);
        let mut new = new_ids.iter();
        let (mut ids, mut keyed) = (Vec::with_capacity(files.len()), BTreeMap::new());
        for f in &files {
            let entry = match &f.kept {
                Some(id) => crate::sealed_files::key(id, &conversation_id).map(|k| (id.clone(), serde_json::to_value(k).expect("a key serializes"))),
                None => new.next().and_then(|id| Some((id.clone(), new_keys.get(id)?.clone()))),
            };
            let Some((id, key)) = entry else { return crate::attach_upload::restore(&shared, draft, trf!("Not edited: {file} couldn't be kept.", file = f.name)) };
            ids.push(id.clone());
            keyed.insert(id, key);
        }
        match sm::seal_for_conversation(&text, &conversation_id, &keys, &decision, &keyed) {
            Ok(Some(sealed)) => {
                let _ = commands.send(Command::EditSealed { conversation_id, message_id, sealed, attachments: ids });
                crate::wake();
            }
            Ok(None) => {}
            Err(why) => crate::attach_upload::restore(&shared, draft, trf!("Not edited: {why}", why)),
        }
    });
}

fn failed(shared: &Arc<Mutex<Shared>>, why: String) {
    let mut st = shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("attach", why, toasts::Tone::Bad, crate::now_ms()));
    crate::wake();
}

pub fn plaintext_description(st: &Shared, held: &Held) -> String {
    let mut out = tr("This conversation cannot be encrypted right now, so whoever runs this server will be able to read what you send, in the clear.").to_string();
    let now = group(&st.host, &held.conversation_id).map(|c| decision(st, &c));
    if held.edit.is_some() && matches!(now, Some(SealDecision::Seal(_))) {
        return tr("This message went out unencrypted, so the edit will too. Whoever runs this server will be able to read it.").into();
    }
    let Some(SealDecision::Plaintext(blocked)) = now else { return out };
    if blocked.is_empty() {
        out.push(' ');
        out.push_str(tr("This device's key isn't ready yet."));
        return out;
    }
    let lines: Vec<String> = blocked
        .iter()
        .map(|(id, reason)| {
            let who = st.members.iter().find(|m| &m.id == id).map(|m| m.name.clone()).unwrap_or_else(|| tr("Somebody in this conversation").into());
            match reason {
                sm::Blocked::Changed => trf!("{who} changed their key", who),
                sm::Blocked::Unusable if st.key_states.get(id).is_some_and(|k| k.key_conflict()) => trf!("{who}'s key is already another member's here", who),
                sm::Blocked::Unusable => trf!("{who}'s key did not check out", who),
                sm::Blocked::NoKey => trf!("{who} has not published a key", who),
                sm::Blocked::Claimed => trf!("{who}'s key is already another member's here", who),
                sm::Blocked::Conflict => trf!("{who} has the same key as another member here", who),
                sm::Blocked::OwnKey => tr("This device has no DM key yet").into(),
            }
        })
        .collect();
    out.push_str(&format!(" {}.", lines.join(", ")));
    out
}

pub fn leave_prompt(view: &Shared, cx: &mut gpui::Context<crate::Client>) -> Option<gpui::AnyElement> {
    use gpui::{div, IntoElement, ParentElement};
    let (id, title) = view.leaving_group.clone()?;
    let on_confirm = cx.listener(move |this, _, _, cx| {
        this.shared.lock().expect("ui state").leaving_group = None;
        this.leave_group(&id);
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").leaving_group = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("group-dm-leave", trf!("Leave {title}?", title), tr("Leave group"), Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(tr("You stop getting its messages and drop off its member list. Anybody still in it can add you back.")).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

pub fn prompt(view: &Shared, cx: &mut gpui::Context<crate::Client>) -> Option<gpui::AnyElement> {
    use gpui::{div, IntoElement, ParentElement};
    let held = view.group_plaintext.clone()?;
    let description = plaintext_description(view, &held);
    let on_confirm = cx.listener(move |this, _, _, cx| {
        let held = this.shared.lock().expect("ui state").group_plaintext.take();
        if let Some(held) = held {
            send(&this.shared, this.commands.clone(), held, true);
        }
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        let held = this.shared.lock().expect("ui state").group_plaintext.take();
        if let Some(held) = held {
            this.shared.lock().expect("ui state").editing = held.edit.clone();
            this.composer.update(cx, |c, cx| {
                c.set_text_quietly(held.text, cx);
                c.staged = held.files;
            });
        }
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("group-dm-plaintext", tr("Send this without encryption?"), tr("Send unencrypted"), Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(description).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}
