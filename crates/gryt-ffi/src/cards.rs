use gryt_core::lang::tr;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gryt_core::invite_dialog::{self as id, Lookup, Sent};
use gryt_core::links::Preview;
use gryt_core::server_scheme as scheme;
use gryt_core::theme::create::Appearance;
use gryt_core::theme::document::GrytTheme;
use gryt_core::theme::library as lib;
use gryt_core::{add_server, embeds};
use gryt_session::storage::Storage;
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};

use crate::sealed::{self, Files};
use crate::{push, Events, HostStorage};

const FRESH_MS: i64 = 5 * 60_000;

type Invites = HashMap<(String, String), (Lookup, Sent, i64)>;
static INVITES: PerAccount<Mutex<Invites>> = PerAccount::new();

fn wrap(kind: &str, key: &str, body: Value) -> Value {
    json!({ "kind": kind, "site": "", "ratio": 1.0, "thumbnail": false, "host": "", key: body })
}

pub fn twitch(files: &Files, url: &str, data: Option<&Preview>) -> Option<Value> {
    let embeds::Twitch::Channel(login) = embeds::twitch(url)? else { return None };
    let Some(data) = data else { return Some(json!({ "state": "loading", "name": login })) };
    let s = embeds::twitch_card(&login, Some(data), true, crate::now_ms(), |id| sealed::preview_image(files, id));
    let state = if s.missing { "missing" } else if s.live { "live" } else { "offline" };
    let (meta, watching) = if s.live { (s.meta(false), s.watching()) } else { (s.offline.clone(), None) };
    Some(json!({
        "state": state,
        "tag": match state { "missing" => Some(tr("Not found")), "offline" => Some(tr("Offline")), _ => None },
        "title": s.title,
        "text": if s.missing { Some(tr(embeds::TWITCH_MISSING).to_string()) } else { s.bio.clone() },
        "meta": meta,
        "meta_playing": s.meta(true),
        "watching": watching,
        "avatar": s.avatar.clone().or_else(|| crate::art::avatar_url(&s.name, None, None)),
        "banner": s.banner,
        "thumb": s.thumb,
        "colour": s.colour.map(|c| format!("#{c:06x}")),
        "name": s.name,
    }))
}

fn invite_json(host: &str, code: &str, held: Option<(&Lookup, &Sent)>, member: bool) -> Value {
    let now = crate::now_ms();
    let view = |mine| {
        let c = id::card(host, held, member, mine, now);
        json!({ "line": c.line, "main": c.main, "go": member, "open": c.main == Some(tr(id::OPEN_INVITE)) })
    };
    let c = id::card(host, held, member, false, now);
    let info = held.and_then(|(l, _)| if let Lookup::Info(i) = l { Some(i) } else { None });
    let base = info.map(|i| format!("{}://{host}", if i.secure { "https" } else { "http" }));
    wrap("invite", "invite", json!({
        "host": host,
        "code": code,
        "secure": info.map(|i| i.secure),
        "name": c.name,
        "loading": c.loading,
        "gone": c.gone.map(id::gone_text),
        "description": c.description,
        "members": c.members,
        "expires": c.expires,
        "icon": base.as_ref().map(|b| format!("{b}/icon")),
        "banner": info.zip(base.as_ref()).and_then(|(i, b)| Some(format!("{b}/banner?v={}", i.banner.as_ref()?))),
        "colour": info.and_then(|i| i.banner_colour).map(|c| format!("#{c:06x}")),
        "mine": view(true),
        "theirs": view(false),
    }))
}

fn look_up(host: &str, code: &str, store: Option<&dyn Storage>) -> (Lookup, Sent) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return (Lookup::Error(tr(id::NOTHING_ANSWERED).into()), Sent::Unknown) };
    let kept = || store.and_then(|s| s.get(scheme::KEY).ok().flatten()).and_then(|b| String::from_utf8(b).ok());
    let remembered = scheme::remembered(kept().as_deref(), host);
    let (lookup, served) = rt.block_on(id::fetch_info_from(host, remembered));
    if let (Some(s), Some(secure)) = (store, served.filter(|s| Some(*s) != remembered)) {
        let _ = s.put(scheme::KEY, scheme::remember(kept().as_deref(), host, secure).as_bytes());
    }
    let sent = match &lookup {
        Lookup::Error(_) => Sent::Unknown,
        _ if code.is_empty() => Sent::Unknown,
        _ => rt.block_on(id::fetch_sent(host, code, served.or(remembered).unwrap_or(true))),
    };
    (lookup, sent)
}

fn invite(url: &str, storage: Option<Arc<HostStorage>>, events: &Events, command: &Value) -> Option<Value> {
    let add_server::ServerInput { host, code } = add_server::posted_invite(url)?;
    let member = command["hosts"].as_array().into_iter().flatten().any(|h| h.as_str() == Some(host.as_str()));
    let open = command["open"].as_bool() == Some(true);
    let invites = INVITES.get();
    let mut held = invites.lock().expect("invites");
    let key = (host.clone(), code.clone());
    let had = held.get(&key).cloned();
    // Asking shows whoever runs that address this phone's IP, so a stranger's server waits for a tap.
    if had.is_none() && !open && !member && !gryt_core::cloud::is_cloud_host(&host) {
        return Some(invite_json(&host, &code, None, member));
    }
    let now = crate::now_ms();
    if let Some((l, s, _)) = had.as_ref().filter(|(.., at)| !open && now - at < FRESH_MS) {
        return Some(invite_json(&host, &code, Some((l, s)), member));
    }
    let (l, s, _) = had.filter(|_| !open).unwrap_or((Lookup::Loading, Sent::Unknown, now));
    let shown = invite_json(&host, &code, Some((&l, &s)), member);
    held.insert(key.clone(), (l, s, now));
    drop(held);
    let (events, url) = (events.clone(), url.to_string());
    turn::spawn(move || {
        let (lookup, sent) = look_up(&host, &code, storage.as_deref().map(|s| s as &dyn Storage));
        let card = invite_json(&host, &code, Some((&lookup, &sent)), member);
        INVITES.get().lock().expect("invites").insert(key, (lookup, sent, crate::now_ms()));
        push(&events, json!({ "type": "link_preview", "url": url, "card": card }));
    });
    Some(shown)
}

// The desktop's little picture of the app in a theme, as rounded boxes on a 1040 by 620 sheet: x, y, w, h, radius, colour, opacity.
fn drawing(theme: &GrytTheme, appearance: Appearance) -> Value {
    let vars = crate::theme::colours(theme, appearance);
    let c = |k: &str| vars[k].as_str().unwrap_or("#888888").to_string();
    let r = |k: &str| theme.radius.get(k).copied().unwrap_or(0.0);
    let mut out: Vec<Value> = Vec::new();
    let mut at = |x: f64, y: f64, w: f64, h: f64, radius: f64, colour: &str, opacity: f64| out.push(json!([x, y, w, h, radius.min(w / 2.0).min(h / 2.0), c(colour), opacity]));
    for (x, w, head) in [(16.0, 56.0, 0.0), (88.0, 240.0, 0.56), (344.0, 424.0, 0.28), (784.0, 240.0, 0.4)] {
        at(x, 16.0, w, 588.0, r("lg"), "border", 1.0);
        at(x + 2.0, 18.0, w - 4.0, 584.0, r("lg") - 2.0, "surface", 1.0);
        if head > 0.0 {
            at(x + 2.0, 56.0, w - 4.0, 2.0, 0.0, "border", 1.0);
            at(x + 12.0, 31.0, (w - 24.0) * head, 11.0, 2.0, "text", 0.85);
        }
    }
    for (i, k) in ["accent", "secondary", "muted"].into_iter().enumerate() {
        at(28.0, 28.0 + i as f64 * 46.0, 32.0, 32.0, r("md"), k, if i > 1 { 0.45 } else { 1.0 });
    }
    for (i, w) in [0.66, 0.48, 0.74, 0.41, 0.58, 0.69].into_iter().enumerate() {
        let (y, on) = (74.0 + i as f64 * 40.0, i == 2);
        if on {
            at(96.0, y, 224.0, 36.0, r("full"), "surfaceHover", 1.0);
        }
        at(108.0, y + 10.0, 16.0, 16.0, r("sm"), if on { "accent" } else { "muted" }, if on { 1.0 } else { 0.45 });
        at(132.0, y + 13.0, 176.0 * w, 10.0, 2.0, if on { "accent" } else { "muted" }, if on { 0.95 } else { 0.5 });
    }
    for (i, (hue, a, b)) in [("secondary", 0.93, 0.58), ("warning", 0.7, 0.0), ("accent", 0.86, 0.47)].into_iter().enumerate() {
        let y = 300.0 + i as f64 * 76.0;
        at(360.0, y, 51.0, 51.0, 26.0, hue, 1.0);
        at(424.0, y + 2.0, 78.0, 10.0, 2.0, "text", 0.78);
        at(424.0, y + 21.0, 328.0 * a, 10.0, 2.0, "muted", 0.6);
        at(424.0, y + 40.0, 328.0 * b, 10.0, 2.0, "muted", 0.6);
    }
    at(358.0, 540.0, 396.0, 48.0, r("lg"), "border", 1.0);
    at(360.0, 542.0, 392.0, 44.0, r("lg") - 2.0, "surfaceRaised", 1.0);
    at(376.0, 559.0, 160.0, 10.0, 2.0, "muted", 0.45);
    at(716.0, 553.0, 22.0, 22.0, 11.0, "accent", 1.0);
    for (i, (hue, w)) in [("accent", 0.56), ("secondary", 0.42), ("success", 0.64), ("muted", 0.37), ("muted", 0.5)].into_iter().enumerate() {
        let (y, off) = (74.0 + i as f64 * 48.0, i > 2);
        at(802.0, y + 6.0, 32.0, 32.0, 16.0, hue, if off { 0.4 } else { 1.0 });
        at(842.0, y + 17.0, 164.0 * w, 10.0, 2.0, "text", if off { 0.32 } else { 0.6 });
    }
    json!({ "bg": c("bg"), "shapes": out })
}

fn theme(store: Option<&dyn Storage>, url: &str, command: &Value) -> Value {
    let Some(theme) = lib::theme_in(url) else { return wrap("theme", "theme", json!({ "name": tr(lib::NO_THEME_TITLE), "mine": tr(lib::NO_THEME), "theirs": tr(lib::NO_THEME), "anyone": tr(lib::NO_THEME) })) };
    let saved = lib::saved_id(&crate::theme::saved(store), &theme);
    let using = saved.is_some() && saved.as_deref() == command["theme"].as_str();
    let state = if using { tr(lib::IN_USE) } else if saved.is_some() { tr(lib::SAVED) } else { "" };
    wrap("theme", "theme", json!({
        "name": lib::name_of(&theme),
        // {who} is filled in by the app, which knows who posted this link.
        "mine": lib::shared_line(None, true, state),
        "theirs": lib::shared_line(Some("{who}"), false, state),
        "anyone": lib::shared_line(None, false, state),
        "main": if using { tr(lib::APPLIED) } else if saved.is_some() { tr(lib::APPLY) } else { tr(lib::SAVE) },
        "using": using,
        "saved": saved,
        "dark": drawing(&theme, Appearance::Dark),
        "light": drawing(&theme, Appearance::Light),
    }))
}

pub fn is_own(url: &str) -> bool {
    lib::is_theme_link(url) || gryt_core::add_server::posted_invite(url).is_some()
}

// Gryt's own links make their card on the phone, so no server is asked to preview them.
pub fn own(url: &str, storage: Option<Arc<HostStorage>>, events: &Events, command: &Value) -> Option<Value> {
    if lib::is_theme_link(url) {
        return Some(theme(storage.as_deref().map(|s| s as &dyn Storage), url, command));
    }
    invite(url, storage, events, command)
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEME: &str = "https://ui.gryt.chat/theme/generator?accent=8a3ffc&name=Dusk";

    #[test]
    fn a_shared_theme_is_saved_then_applied_then_in_use() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let fresh = theme(s, THEME, &json!({}))["theme"].clone();
        assert_eq!((fresh["name"].as_str(), fresh["main"].as_str(), fresh["theirs"].as_str()), (Some("Dusk"), Some(tr(lib::SAVE)), Some("{who} shared a theme")));
        let id = crate::theme::save(s, &json!({ "input": THEME, "name": "Mine" }))["id"].clone();
        let kept = theme(s, THEME, &json!({}))["theme"].clone();
        assert_eq!((kept["main"].as_str(), kept["mine"].as_str(), &kept["saved"]), (Some(tr(lib::APPLY)), Some("Your theme \u{b7} Saved"), &id));
        assert_eq!(theme(s, THEME, &json!({ "theme": id }))["theme"]["using"], true);
        assert_eq!(theme(s, tr(lib::GENERATOR), &json!({}))["theme"]["name"], tr(lib::NO_THEME_TITLE));
    }

    #[test]
    fn the_little_picture_stays_on_its_sheet_and_in_plain_hex() {
        let t = lib::theme_in(THEME).unwrap();
        for a in [Appearance::Dark, Appearance::Light] {
            let d = drawing(&t, a);
            for s in d["shapes"].as_array().unwrap() {
                let n = |i: usize| s[i].as_f64().unwrap();
                assert!(n(0) + n(2) <= 1040.0 && n(1) + n(3) <= 620.0 && n(4) >= 0.0, "{s}");
                assert!(gryt_core::links::parse_hex(s[5].as_str().unwrap()).is_some(), "{s}");
            }
        }
    }

    #[test]
    fn a_strangers_server_is_not_asked_until_the_invite_is_tapped() {
        let card = own("https://gryt.chat/invite?host=finches.example&code=abc", None, &Events::default(), &json!({ "hosts": ["other.example"] })).unwrap();
        assert_eq!((card["kind"].as_str(), card["invite"]["theirs"]["line"].as_str(), card["invite"]["theirs"]["open"].as_bool()), (Some("invite"), Some(tr(id::NEVER_SEEN)), Some(true)));
        assert!(card["invite"]["icon"].is_null());
        assert!(INVITES.get().lock().unwrap().is_empty());
        assert!(own("https://example.com/x", None, &Events::default(), &json!({})).is_none());
    }

    #[test]
    fn a_twitch_channel_starts_as_loading_and_a_clip_is_not_a_channel() {
        let files = Files::default();
        assert_eq!(twitch(&files, "https://www.twitch.tv/finch", None).unwrap()["state"], "loading");
        assert!(twitch(&files, "https://clips.twitch.tv/Abc", None).is_none());
        let p = Preview { twitch: Some(serde_json::from_value(json!({ "name": "Finch", "missing": true })).unwrap()), ..Default::default() };
        let gone = twitch(&files, "https://www.twitch.tv/finch", Some(&p)).unwrap();
        assert_eq!((gone["tag"].as_str(), gone["text"].as_str()), (Some("Not found"), Some(tr(embeds::TWITCH_MISSING))));
    }
}
