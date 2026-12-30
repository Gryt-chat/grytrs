use gryt_core::lang::{Msg, tr};
use gryt_core::trf;
use gryt_core::notification_prefs::{level_words, menu_choices, parse_stored, stored_json, Level, Placement, Prefs, Scope};
use gryt_core::protocol::Message;
use gryt_core::push_rules::{loud_conversations, muted_conversations, push_level};
use gryt_core::sound::{MESSAGE_SOUNDS, RINGTONES};
use gryt_session::state::ServerState;
use gryt_session::storage::Storage;
use serde_json::{json, Map, Value};

const KEY: &str = "notificationPrefs";
const DM_TEXT: &str = "notify.dmText";
const SOUNDS: [(&str, &str, &[(&str, Msg)]); 2] = [("message_sound", "notify.messageSound", &MESSAGE_SOUNDS), ("ringtone", "notify.ringtone", &RINGTONES)];

pub struct Push {
    pub off: bool,
    pub muted: Vec<String>,
    pub loud: Vec<String>,
    pub dm_text: bool,
}

fn prefs(store: Option<&dyn Storage>) -> Prefs {
    store.and_then(|s| s.get(KEY).ok().flatten()).map_or_else(Prefs::default, |b| parse_stored(&String::from_utf8_lossy(&b)))
}

fn dm_text(store: Option<&dyn Storage>) -> bool {
    store.and_then(|s| s.get(DM_TEXT).ok().flatten()).is_none_or(|b| b != b"0")
}

pub fn sound(store: Option<&dyn Storage>, which: &str) -> &'static str {
    let (_, key, presets) = SOUNDS.iter().find(|(w, ..)| *w == which).unwrap_or(&SOUNDS[0]);
    let id = store.and_then(|s| s.get(key).ok().flatten()).map(|b| String::from_utf8_lossy(&b).into_owned());
    presets.iter().find(|(p, _)| Some(*p) == id.as_deref()).unwrap_or(&presets[0]).0
}

pub fn view(store: Option<&dyn Storage>) -> Value {
    let p = prefs(store);
    let servers: Map<String, Value> = p.servers.iter().filter_map(|(host, s)| Some((host.clone(), json!(s.server?.as_str())))).collect();
    let conversations: Vec<Value> = p.servers.iter().flat_map(|(host, s)| s.channels.iter().map(move |(id, l)| json!({ "host": host, "id": id, "level": l.as_str() }))).collect();
    let mut out = json!({ "type": "notify_prefs", "global": p.global.as_str(), "servers": servers, "conversations": conversations, "dm_text": dm_text(store) });
    for (which, _, presets) in SOUNDS {
        out[which] = json!(sound(store, which));
        out[format!("{which}s")] = presets.iter().map(|(id, label)| json!({ "id": id, "label": tr(*label) })).collect();
    }
    out
}

pub fn set(store: Option<&dyn Storage>, command: &Value) -> Value {
    let Some(s) = store else { return json!({ "type": "error", "message": tr("Nowhere to keep notification settings on this device.") }) };
    let picked = SOUNDS.iter().find(|(which, ..)| command.get(which).is_some());
    let saved = if let Some((which, key, presets)) = picked {
        match command[which].as_str().filter(|id| *id != presets[0].0) {
            Some(id) if presets.iter().any(|(p, _)| *p == id) => s.put(key, id.as_bytes()),
            Some(_) => return json!({ "type": "error", "message": format!("no {which} by that name") }),
            None => s.delete(key),
        }
    } else if let Some(on) = command["dm_text"].as_bool() {
        s.put(DM_TEXT, if on { b"1" } else { b"0" })
    } else {
        let level = command["level"].as_str().and_then(Level::parse);
        let mut p = prefs(store);
        match (command["host"].as_str(), level) {
            (Some(host), level) => p.set_level(host, &command["conversation_id"].as_str().map_or(Scope::Server, |id| Scope::Channel(id.into())), level),
            (None, Some(level)) => p.global = level,
            (None, None) => return json!({ "type": "error", "message": "notify_set needs a level" }),
        }
        s.put(KEY, stored_json(&p).as_bytes())
    };
    match saved {
        Ok(()) => view(store),
        Err(e) => json!({ "type": "error", "message": trf!("Couldn't save the notification setting: {why}", why = e) }),
    }
}

fn levels(st: &ServerState) -> Vec<(&str, Option<Level>)> {
    st.channels.iter().map(|c| (c.id.as_str(), c.level.as_deref().and_then(Level::parse))).collect()
}

pub fn push(store: Option<&dyn Storage>, host: &str, st: &ServerState) -> Push {
    let p = prefs(store);
    let channels = levels(st);
    Push { off: push_level(&p, host) == Level::None, muted: muted_conversations(&p, host, &channels), loud: loud_conversations(&p, host, &channels), dm_text: dm_text(store) }
}

// A channel's level picker, as TS pickNotificationLevel: the choices, then Default naming what it falls back to.
pub fn menu(store: Option<&dyn Storage>, host: &str, st: &ServerState, id: &str) -> Value {
    let p = prefs(store);
    let channel = st.channels.iter().find(|c| c.id == id);
    let placement = Placement { channel_id: id.into(), parent: None, default_level: channel.and_then(|c| c.level.as_deref()).and_then(Level::parse) };
    let choices = menu_choices(p.inherited(host, Some(&placement)));
    let own = p.own_level(host, &Scope::Channel(id.into()));
    let now = own.map_or_else(|| choices[3].0.clone(), |l| level_words(l).to_string());
    let name = channel.map_or(id, |c| c.name.as_str());
    let choices: Vec<Value> = choices.into_iter().map(|(label, level)| json!({ "label": label, "level": level.map(Level::as_str) })).collect();
    json!({ "type": "notify_menu", "host": host, "conversation_id": id, "message": format!("{name}\n\n{}", trf!("Now: {level}", level = now)), "choices": choices })
}

fn hide_key(host: &str) -> String {
    format!("hideMuted:{host}")
}

pub fn set_hide_muted(store: Option<&dyn Storage>, host: &str, on: bool) {
    let _ = store.map(|s| if on { s.put(&hide_key(host), b"1") } else { s.delete(&hide_key(host)) });
}

// The rows to leave out when muted channels are hidden. The open one and any that mention you stay.
pub fn hidden_rows(store: Option<&dyn Storage>, host: &str, st: &ServerState) -> Option<std::collections::BTreeSet<String>> {
    store?.get(&hide_key(host)).ok().flatten()?;
    let mine = st.roster.iter().map(|(_, c)| c).filter(|c| c["serverUserId"] == json!(st.me)).filter_map(|c| c["voiceChannelId"].as_str().map(String::from));
    let keep: Vec<String> = st.open.iter().chain(st.mentions.iter().filter(|(_, n)| **n > 0).map(|(id, _)| id)).cloned().chain(mine).collect();
    let defaults: Vec<(String, Option<Level>)> = levels(st).into_iter().map(|(id, l)| (id.to_string(), l)).collect();
    Some(gryt_core::notification_prefs::hidden_muted_rows(&prefs(store), host, &crate::sidebar::items(st), &defaults, &keep).0)
}

pub fn muted(store: Option<&dyn Storage>, host: &str, st: &ServerState) -> std::collections::HashSet<String> {
    muted_conversations(&prefs(store), host, &levels(st)).into_iter().collect()
}

// The banner and sound for a message on a server that isn't on screen; the app checks which one is.
pub fn notice(store: Option<&dyn Storage>, st: &ServerState, host: &str, m: &Message) -> Option<Value> {
    if m.is_system || m.sender_id.as_deref() == Some("system") {
        return None;
    }
    let channel = st.channels.iter().find(|c| c.id == m.conversation_id);
    let placement = Placement { channel_id: m.conversation_id.clone(), parent: None, default_level: channel.and_then(|c| c.level.as_deref()).and_then(Level::parse) };
    let n = st.message_notice(m, prefs(store).announce_level(host, Some(&placement)), false, false, true)?;
    Some(json!({ "channel": channel.map(|c| &c.name), "sender": n.title, "text": n.body, "sound": sound(store, "message_sound") }))
}

pub fn silent(store: &dyn Storage, host: &str, conversation_id: &str) -> bool {
    prefs(Some(store)).conversation_level(host, conversation_id, None) == Level::None
}

// A live DM or group message gets the same banner; the app adds who sent it and checks the server isn't on screen.
pub fn dm_notice(store: &dyn Storage, host: &str, event: &mut Value) {
    if event["type"] != "dm_message" || event["live"] != true {
        return;
    }
    let id = event["conversation_id"].as_str().unwrap_or_default();
    if silent(store, host, id) {
        return;
    }
    let plain = gryt_core::mentions::plain_text(event["text"].as_str().unwrap_or_default(), &|_, _| None);
    event["notice"] = json!({ "channel": null, "sender": "", "text": gryt_core::notification_prefs::notification_body(&plain, 0), "sound": sound(Some(store), "message_sound") });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_kept_and_decide_what_push_carries() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let ids = vec!["a".to_string(), "b".to_string()];
        let mut st = ServerState::default();
        st.apply_channels(ids.iter().map(|id| serde_json::from_value(json!({ "id": id })).unwrap()).collect());
        assert_eq!(view(s)["global"], "all");
        assert_eq!(push(s, "h", &st).loud, ids);
        let mut own = ServerState::default();
        own.apply_channels(vec![serde_json::from_value(json!({ "id": "bots", "defaultNotificationLevel": "none" })).unwrap()]);
        assert_eq!(push(s, "h", &own).muted, ["bots"]);
        assert_eq!(set(s, &json!({ "host": "h", "level": "mentions" }))["servers"]["h"], "mentions");
        assert!(push(s, "h", &st).loud.is_empty());
        set(s, &json!({ "host": "h", "level": "none" }));
        let quiet = push(s, "h", &st);
        assert!(quiet.off && quiet.muted == ids);
        set(s, &json!({ "host": "h" }));
        set(s, &json!({ "level": "none" }));
        assert!(push(s, "h", &st).off);
        assert_eq!(set(s, &json!({ "dm_text": false }))["dm_text"], false);
        assert!(!push(s, "h", &st).dm_text);
        assert_eq!(view(s)["ringtone"], "classic");
        assert_eq!(set(s, &json!({ "ringtone": "warm" }))["ringtone"], "warm");
        assert_eq!(set(s, &json!({ "ringtone": "classic" }))["ringtone"], "classic");
        assert!(store.get("notify.ringtone").unwrap().is_none());
        assert_eq!(set(s, &json!({ "message_sound": "boing" }))["message_sounds"][4]["id"], "boing");
        assert_eq!(sound(s, "message_sound"), "boing");
        assert_eq!(set(s, &json!({ "message_sound": "nope" }))["type"], "error");
    }

    #[test]
    fn the_channel_menu_names_the_default_and_the_current_level() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let mut st = ServerState::default();
        st.channels = vec![gryt_session::state::ChannelRow {
            id: "c".into(), name: "General".into(), kind: "text".into(), description: String::new(), layout: None, automated: false, level: Some("mentions".into()),
            require_ptt: false, disable_rnnoise: false, esports: false, text_in_voice: false, max_bitrate: None, forum_tags: vec![], poster: None, colour: None, icon: None, takes_icon: false, answers: Default::default(), readme: None,
        }];
        let m = menu(s, "h", &st, "c");
        assert_eq!((m["choices"][3]["label"].as_str(), m["choices"][3]["level"].is_null()), (Some("Default (only mentions)"), true));
        assert_eq!(m["message"], "General\n\nNow: Default (only mentions)");
        set(s, &json!({ "host": "h", "conversation_id": "c", "level": "none" }));
        assert_eq!(menu(s, "h", &st, "c")["message"], "General\n\nNow: nothing");
        assert_eq!(menu(s, "h", &st, "c")["choices"][0], json!({ "label": "Everything", "level": "all" }));
    }

    #[test]
    fn a_live_dm_gets_a_notice_unless_its_conversation_is_muted() {
        let store = crate::test_store::Memory::default();
        let dm = |live: bool| json!({ "type": "dm_message", "conversation_id": "dm_a", "text": "hi", "live": live });
        let mut e = dm(true);
        dm_notice(&store, "h", &mut e);
        assert_eq!(e["notice"]["text"], "hi");
        let mut old = dm(false);
        dm_notice(&store, "h", &mut old);
        assert!(old.get("notice").is_none());
        let muted = set(Some(&store), &json!({ "host": "h", "conversation_id": "dm_a", "level": "none" }));
        assert_eq!(muted["conversations"], json!([{ "host": "h", "id": "dm_a", "level": "none" }]));
        assert_eq!(muted["servers"]["h"], Value::Null);
        assert_eq!(push(Some(&store), "h", &ServerState::default()).muted, ["dm_a"]);
        let mut one = dm(true);
        dm_notice(&store, "h", &mut one);
        assert!(one.get("notice").is_none());
        assert_eq!(set(Some(&store), &json!({ "host": "h", "conversation_id": "dm_a" }))["conversations"], json!([]));
        set(Some(&store), &json!({ "level": "none" }));
        let mut quiet = dm(true);
        dm_notice(&store, "h", &mut quiet);
        assert!(quiet.get("notice").is_none());
    }

    #[test]
    fn a_notice_follows_the_level_and_skips_my_own_and_the_servers() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let st = ServerState { me: "me".into(), ..Default::default() };
        let msg = |sender: &str, text: &str| serde_json::from_value::<Message>(json!({ "conversation_id": "c", "sender_server_user_id": sender, "sender_nickname": "Sindre", "text": text })).unwrap();
        assert_eq!(notice(s, &st, "h", &msg("u", "hi")).unwrap()["text"], "hi");
        assert!(notice(s, &st, "h", &msg("me", "hi")).is_none());
        assert!(notice(s, &st, "h", &msg("system", "joined")).is_none());
        set(s, &json!({ "host": "h", "level": "mentions" }));
        assert!(notice(s, &st, "h", &msg("u", "hi")).is_none());
        assert!(notice(s, &st, "h", &msg("u", "[@me](mention:me) hi")).is_some());
    }
}
