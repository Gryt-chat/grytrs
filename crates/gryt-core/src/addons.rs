use crate::lang::tr;
use serde_json::Value;

pub const CAPABILITIES: [&str; 6] = ["status", "messaging", "display", "processes", "media", "activity"];

pub fn capability_label(c: &str) -> &'static str {
    match c {
        "status" => tr("Set what you are doing, on every server you are on"),
        "messaging" => tr("Exchange its own messages with the servers you are on"),
        "display" => tr("Show its own panel beside the member list"),
        "processes" => tr("See which of your listed programs are running"),
        "media" => tr("See what your computer's media controls say is playing"),
        "activity" => tr("Put a card on your profile, like \"Listening to\", on every server you are on"),
        _ => "",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    Low,
    Medium,
    High,
}

pub fn capability_risk(c: &str) -> Risk {
    match c {
        "display" => Risk::Low,
        "messaging" => Risk::High,
        _ => Risk::Medium,
    }
}

pub fn risk_label(r: Risk) -> &'static str {
    match r {
        Risk::Low => tr("Low: only changes what you see"),
        Risk::Medium => tr("Medium: can show things about you to others"),
        Risk::High => tr("High: can send data to the servers you're on"),
    }
}

pub fn addon_risk(capabilities: &[&str]) -> Option<Risk> {
    (!capabilities.is_empty()).then(|| capabilities.iter().map(|c| capability_risk(c)).fold(Risk::Low, Risk::max))
}

pub fn declared_capabilities(value: &Value) -> Vec<&'static str> {
    let Value::Array(list) = value else { return Vec::new() };
    CAPABILITIES.iter().copied().filter(|c| list.iter().any(|v| v.as_str() == Some(c))).collect()
}

const GRANT_PREFIX: &str = "addons.capabilities.";

pub fn grant_key(addon_id: &str) -> String {
    format!("{GRANT_PREFIX}{addon_id}")
}

pub fn fingerprint(manifest: &Value, module: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::new().chain_update(manifest.to_string()).chain_update([0]).chain_update(module).finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn pinned_grant_key(addon_id: &str, fingerprint: &str) -> String {
    format!("{}@{fingerprint}", grant_key(addon_id))
}

pub fn granted_capabilities(stored: Option<&str>) -> Vec<&'static str> {
    match stored.filter(|s| !s.is_empty()).map(serde_json::from_str::<Value>) {
        Some(Ok(v)) => declared_capabilities(&v),
        _ => Vec::new(),
    }
}

pub fn grant_value(capabilities: &[&str]) -> String {
    let list = Value::Array(capabilities.iter().map(|c| Value::String(c.to_string())).collect());
    Value::Array(declared_capabilities(&list).into_iter().map(|c| Value::String(c.into())).collect()).to_string()
}

fn grant_id(key: &str) -> Option<&str> {
    let rest = key.strip_prefix(GRANT_PREFIX)?;
    match rest.rsplit_once('@') {
        Some((id, hash)) if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) => Some(id),
        _ => Some(rest),
    }
}

pub fn stale_grants(stored_keys: &[String], installed: &[&str]) -> Vec<String> {
    if installed.is_empty() {
        return Vec::new();
    }
    stored_keys.iter().filter(|k| grant_id(k).is_some_and(|id| !installed.contains(&id))).cloned().collect()
}

pub fn outdated_grants(stored_keys: &[String], current_keys: &[String]) -> Vec<String> {
    let current_ids: Vec<&str> = current_keys.iter().filter_map(|k| grant_id(k)).collect();
    stored_keys.iter().filter(|k| !current_keys.contains(k) && grant_id(k).is_some_and(|id| current_ids.contains(&id))).cloned().collect()
}

pub fn addon_may(stored_grant: Option<&str>, capability: &str, declared: &[&str]) -> bool {
    declared.contains(&capability) && granted_capabilities(stored_grant).contains(&capability)
}

pub fn is_valid_repository(value: &Value) -> bool {
    let Some(s) = value.as_str() else { return false };
    let parts: Vec<&str> = s.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            (1..=100).contains(&p.len())
                && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                && *p != "."
                && *p != ".."
        })
}

fn text(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| !crate::js::trim(s).is_empty())
}

fn absent(v: Option<&Value>) -> bool {
    v.is_none_or(Value::is_null)
}

pub fn is_valid_manifest(data: &Value) -> bool {
    let Value::Object(o) = data else { return false };
    if !text(o.get("id")) || !text(o.get("name")) || !text(o.get("version")) {
        return false;
    }
    let kind = o.get("type").and_then(Value::as_str);
    if !matches!(kind, Some("plugin" | "theme")) {
        return false;
    }
    for key in ["banner", "description", "author"] {
        if !absent(o.get(key)) && !o[key].is_string() {
            return false;
        }
    }
    if !absent(o.get("repository")) && !is_valid_repository(&o["repository"]) {
        return false;
    }
    match kind {
        Some("theme") => matches!(o.get("styles"), Some(Value::Array(s)) if s.iter().all(|s| text(Some(s)))),
        _ => text(o.get("main")) && (absent(o.get("requiresReloadOnDisable")) || o["requiresReloadOnDisable"].is_boolean()),
    }
}

fn decode_uri_component(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok().filter(|_| hex.bytes().all(|c| c.is_ascii_hexdigit()))?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn release_tag(location: Option<&str>) -> Option<(String, String)> {
    let location = location.filter(|l| !l.is_empty())?;
    let (_, tag) = location.rsplit_once("/releases/tag/")?;
    if tag.is_empty() || tag.contains(['/', '?', '#']) {
        return None;
    }
    Some((decode_uri_component(tag)?, location.to_string()))
}

pub fn tag_version(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

pub fn addon_card(addon_id: &str, raw: &Value, now_ms: i64) -> Option<crate::rich_presence::DetectedApp> {
    use crate::rich_presence::{CardType, DetectedApp};
    let line = |key: &str, max| raw.get(key).and_then(Value::as_str).and_then(|t| crate::now_playing::clean(t, max));
    let name = line("name", 64)?;
    let id: String = addon_id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(40).collect();
    let kind = match raw.get("type").and_then(Value::as_str) {
        Some("listening") => CardType::Listening,
        Some("watching") => CardType::Watching,
        Some("using") => CardType::Using,
        _ => CardType::Playing,
    };
    let since = raw.get("startedAt").and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(now_ms, |n| n as i64);
    Some(DetectedApp { app_id: format!("addon:{id}"), since, name: Some(name), kind: Some(kind), details: line("details", 128), state: line("state", 128) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich_presence::CardType;
    use serde_json::json;

    #[test]
    fn a_listening_card_keeps_its_lines_and_gets_the_addon_id() {
        let card = addon_card("spot ify!", &json!({ "type": "listening", "name": "Spotify", "details": "Song", "state": "Band", "startedAt": 5 }), 9).unwrap();
        assert_eq!((card.app_id.as_str(), card.kind, card.since), ("addon:spotify", Some(CardType::Listening), 5));
        assert_eq!((card.name.as_deref(), card.details.as_deref(), card.state.as_deref()), (Some("Spotify"), Some("Song"), Some("Band")));
    }

    #[test]
    fn grants_are_pinned_to_the_manifest_and_module() {
        let m = json!({ "id": "a", "main": "a.wasm" });
        let key = pinned_grant_key("a", &fingerprint(&m, b"one"));
        assert!(key.starts_with("addons.capabilities.a@"));
        assert_eq!(key, pinned_grant_key("a", &fingerprint(&m, b"one")));
        assert_ne!(key, pinned_grant_key("a", &fingerprint(&m, b"two")));
        assert_ne!(key, pinned_grant_key("a", &fingerprint(&json!({ "id": "a", "main": "b.wasm" }), b"one")));
    }

    #[test]
    fn pruning_reads_the_id_before_the_hash() {
        let (old, new) = (pinned_grant_key("a", &fingerprint(&json!({}), b"1")), pinned_grant_key("a", &fingerprint(&json!({}), b"2")));
        let gone = pinned_grant_key("b", &fingerprint(&json!({}), b"1"));
        let keys = [old.clone(), new.clone(), gone.clone(), grant_key("a"), grant_key("x@y"), "theme.radius".to_string()];
        assert_eq!(stale_grants(&keys, &["a", "x@y"]), [gone.clone()]);
        assert_eq!(outdated_grants(&keys, &[new.clone()]), [old, grant_key("a")]);
        assert_eq!(outdated_grants(&keys, &[]), Vec::<String>::new());
    }

    #[test]
    fn no_name_is_no_card_and_an_odd_type_is_playing() {
        assert_eq!(addon_card("a", &json!({ "type": "listening", "name": "  " }), 9), None);
        assert_eq!(addon_card("a", &json!(null), 9), None);
        let card = addon_card("a", &json!({ "type": "dancing", "name": "X" }), 9).unwrap();
        assert_eq!((card.kind, card.since), (Some(CardType::Playing), 9));
    }
}
