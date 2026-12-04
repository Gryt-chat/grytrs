use gryt_core::notification_prefs::{parse_stored, stored_json, Level, Prefs, Scope};
use gryt_core::push_rules::{loud_conversations, muted_conversations, push_level};
use gryt_session::storage::Storage;
use serde_json::{json, Map, Value};

const KEY: &str = "notificationPrefs";
const DM_TEXT: &str = "notify.dmText";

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

pub fn view(store: Option<&dyn Storage>) -> Value {
    let p = prefs(store);
    let servers: Map<String, Value> = p.servers.iter().filter_map(|(host, s)| Some((host.clone(), json!(s.server?.as_str())))).collect();
    json!({ "type": "notify_prefs", "global": p.global.as_str(), "servers": servers, "dm_text": dm_text(store) })
}

pub fn set(store: Option<&dyn Storage>, command: &Value) -> Value {
    let Some(s) = store else { return json!({ "type": "error", "message": "Nowhere to keep notification settings on this device." }) };
    let saved = if let Some(on) = command["dm_text"].as_bool() {
        s.put(DM_TEXT, if on { b"1" } else { b"0" })
    } else {
        let level = command["level"].as_str().and_then(Level::parse);
        let mut p = prefs(store);
        match (command["host"].as_str(), level) {
            (Some(host), level) => p.set_level(host, &Scope::Server, level),
            (None, Some(level)) => p.global = level,
            (None, None) => return json!({ "type": "error", "message": "notify_set needs a level" }),
        }
        s.put(KEY, stored_json(&p).as_bytes())
    };
    match saved {
        Ok(()) => view(store),
        Err(e) => json!({ "type": "error", "message": format!("Couldn't save the notification setting: {e}") }),
    }
}

pub fn push(store: Option<&dyn Storage>, host: &str, channel_ids: &[String]) -> Push {
    let p = prefs(store);
    let channels: Vec<(&str, Option<Level>)> = channel_ids.iter().map(|id| (id.as_str(), None)).collect();
    Push { off: push_level(&p, host) == Level::None, muted: muted_conversations(&p, host, &channels), loud: loud_conversations(&p, host, &channels), dm_text: dm_text(store) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_kept_and_decide_what_push_carries() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let ids = vec!["a".to_string(), "b".to_string()];
        assert_eq!(view(s)["global"], "all");
        assert_eq!(push(s, "h", &ids).loud, ids);
        assert_eq!(set(s, &json!({ "host": "h", "level": "mentions" }))["servers"]["h"], "mentions");
        assert!(push(s, "h", &ids).loud.is_empty());
        set(s, &json!({ "host": "h", "level": "none" }));
        let quiet = push(s, "h", &ids);
        assert!(quiet.off && quiet.muted == ids);
        set(s, &json!({ "host": "h" }));
        set(s, &json!({ "level": "none" }));
        assert!(push(s, "h", &ids).off);
        assert_eq!(set(s, &json!({ "dm_text": false }))["dm_text"], false);
        assert!(!push(s, "h", &ids).dm_text);
    }
}
