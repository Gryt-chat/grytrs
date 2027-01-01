use serde_json::{json, Map, Value};

use crate::history_chunks::{self, Record};
use crate::pairing_envelope::{self, Envelope};
use crate::server_pins::Pins;

pub const PROTOCOL: u64 = 1;
pub const MAX_LINE: usize = 4 * 1024 * 1024;
pub const STATUS_FLAG: &str = "--handover-status";
pub const IMPORT_FLAG: &str = "--import-from-electron";
pub const AFTER_FLAG: &str = "--after-electron";

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub version: String,
    pub handover_protocol: u64,
    pub has_identity: bool,
    pub person_key_fingerprint: Option<String>,
    pub other_accounts: Vec<String>,
}

pub fn fingerprint(seed: &[u8]) -> Option<String> {
    crate::seed::local_identity(seed, crate::account_cert::PROOF_SCOPE).ok().map(|k| k.public_jwk().thumbprint())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Fresh,
    Same,
    Added,
}

impl Case {
    pub fn name(self) -> &'static str {
        match self {
            Case::Fresh => "fresh",
            Case::Same => "same",
            Case::Added => "added",
        }
    }
}

pub fn decide(has_identity: bool, mine: Option<&str>, others: &[String], theirs: &str, new_account: bool) -> Result<Case, &'static str> {
    if mine == Some(theirs) || others.iter().any(|o| o == theirs) {
        return Ok(Case::Same);
    }
    match (has_identity, new_account) {
        (false, _) => Ok(Case::Fresh),
        (true, true) => Ok(Case::Added),
        (true, false) => Err("other_identity"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FromElectron {
    Hello { protocol: u64, app: String, pid: u32, new_account: bool },
    Envelope { envelope: Box<Envelope>, global: Map<String, Value>, user: Map<String, Value> },
    History(Vec<Record>),
    HistoryEnd,
    Retired { host: String },
    Done,
    Unknown,
}

fn host_of(v: &Value) -> Result<String, String> {
    v["host"].as_str().filter(|h| !h.is_empty()).map(str::to_string).ok_or_else(|| "A handover message names no server.".into())
}

pub fn read(line: &str) -> Result<FromElectron, String> {
    if line.len() > MAX_LINE {
        return Err("A handover line is too long.".into());
    }
    let v: Value = serde_json::from_str(line).map_err(|_| "A handover line isn't JSON.".to_string())?;
    Ok(match v["t"].as_str() {
        Some("hello") => FromElectron::Hello {
            protocol: v["protocol"].as_u64().ok_or("The handover hello has no protocol.")?,
            app: v["app"].as_str().unwrap_or_default().into(),
            pid: v["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).filter(|p| *p > 0).ok_or("The handover hello has no process id.")?,
            new_account: v["newAccount"] == json!(true),
        },
        Some("envelope") => {
            if v["envelope"].get("history").is_some() {
                return Err("The handover envelope carries history; that comes as records.".into());
            }
            let envelope = pairing_envelope::decode(&serde_json::to_vec(&v["envelope"]).map_err(|e| e.to_string())?)?;
            let map = |key: &str| match &v[key] {
                Value::Object(m) => Ok(m.clone()),
                Value::Null => Ok(Map::new()),
                _ => Err(format!("The handover's {key} isn't an object.")),
            };
            let global = map("global")?;
            if global.values().any(|g| !g.is_string()) {
                return Err("The handover's global values have to be strings.".into());
            }
            FromElectron::Envelope { envelope: Box::new(envelope), global, user: map("user")? }
        }
        Some("history") => {
            let records = v["records"].as_array().ok_or("A handover history message has no records.")?;
            if records.len() > history_chunks::MAX_RECORDS {
                return Err("A handover history message has too many records.".into());
            }
            FromElectron::History(records.iter().map(history_chunks::check_record).collect::<Result<_, _>>()?)
        }
        Some("historyEnd") => FromElectron::HistoryEnd,
        Some("retired") => FromElectron::Retired { host: host_of(&v)? },
        Some("done") => FromElectron::Done,
        _ => FromElectron::Unknown,
    })
}

const GLOBAL_KEYS: [&str; 10] = [
    "gryt_notification_prefs",
    "gryt_contact_prefs",
    "gryt:pinnedConversations",
    crate::server_scheme::KEY,
    crate::guest_claims::HISTORY_KEY,
    crate::guest_claims::CLAIMS_KEY,
    "gryt_custom_auth",
    "gryt_custom_identity",
    "gryt.hasSeenWelcome",
    "gryt_words_unsaved",
];

pub fn global_kept(key: &str) -> bool {
    key.starts_with("theme.") || GLOBAL_KEYS.contains(&key)
}

// Chromium's device ids mean nothing to the native audio stack, so the devices start at the system default.
pub fn user_kept(key: &str) -> bool {
    key != "outputDeviceID" && (crate::user_store::audio_defaults().contains_key(key) || [crate::user_store::USER_VOLUMES, "afkTimeoutMinutes", "deafenWhenAway"].contains(&key))
}

pub fn missing<'a>(theirs: &'a Map<String, Value>, kept: fn(&str) -> bool, have: impl Fn(&str) -> bool + 'a) -> impl Iterator<Item = (&'a String, &'a Value)> + 'a {
    theirs.iter().filter(move |(k, _)| kept(k) && !have(k))
}

pub fn server_pins(global: &Map<String, Value>) -> Option<Pins> {
    let parsed = |key: &str| global.get(key).and_then(Value::as_str).and_then(|t| serde_json::from_str::<Value>(t).ok());
    let mut all = Map::new();
    for key in ["serverIdentityPins", "serverIdentityHostIndex", "serverIdentityBlocklist", "serverIdentityWithdrawnBlocksCleared", "serverIdentityLineageHints"] {
        if let Some(v) = parsed(key) {
            all.insert(key.into(), v);
        }
    }
    serde_json::from_value::<Pins>(Value::Object(all)).ok().filter(|p| !p.pins.is_empty())
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToElectron {
    Hello { version: String },
    Saved(Case),
    SignIn { user_code: String, binding: String },
    Device { host: String, device_id: String },
    Full { host: String },
    Confirmed { servers: Vec<(String, bool)>, history: usize },
    Failed { reason: &'static str },
}

pub fn line(m: &ToElectron) -> String {
    let v = match m {
        ToElectron::Hello { version } => json!({ "t": "hello", "protocol": PROTOCOL, "version": version }),
        ToElectron::Saved(case) => json!({ "t": "saved", "case": case.name() }),
        ToElectron::SignIn { user_code, binding } => json!({ "t": "signIn", "userCode": user_code, "binding": binding }),
        ToElectron::Device { host, device_id } => json!({ "t": "device", "host": host, "deviceId": device_id }),
        ToElectron::Full { host } => json!({ "t": "full", "host": host }),
        ToElectron::Confirmed { servers, history } => {
            let servers: Vec<Value> = servers.iter().map(|(host, signed_in)| json!({ "host": host, "signedIn": signed_in })).collect();
            json!({ "t": "confirmed", "servers": servers, "history": history })
        }
        ToElectron::Failed { reason } => json!({ "t": "failed", "reason": reason }),
    };
    format!("{v}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope() -> Value {
        let f: Value = serde_json::from_str(include_str!("../tests/pairing_envelope_fixtures.json")).unwrap();
        let mut e: Value = serde_json::from_str(f["good"].as_str().unwrap()).unwrap();
        e.as_object_mut().unwrap().remove("history");
        e
    }

    #[test]
    fn hello_needs_a_protocol_and_a_process() {
        let hello = read(r#"{"t":"hello","protocol":1,"app":"1.17.0","pid":42,"newAccount":true}"#).unwrap();
        assert_eq!(hello, FromElectron::Hello { protocol: 1, app: "1.17.0".into(), pid: 42, new_account: true });
        assert!(read(r#"{"t":"hello","pid":42}"#).is_err());
        assert!(read(r#"{"t":"hello","protocol":1,"pid":0}"#).is_err());
    }

    #[test]
    fn the_envelope_is_the_linking_one_without_history() {
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": { "theme.accent": "violet" }, "user": { "micVolume": 80 } }).to_string();
        let FromElectron::Envelope { envelope: e, global, user } = read(&line).unwrap() else { panic!("not an envelope") };
        assert_eq!(e.from, "Wren's Mac");
        assert_eq!((global["theme.accent"].as_str(), user["micVolume"].as_u64()), (Some("violet"), Some(80)));
        let mut with_history = envelope();
        with_history["history"] = json!({});
        assert!(read(&json!({ "t": "envelope", "envelope": with_history }).to_string()).is_err());
        assert!(read(&json!({ "t": "envelope", "envelope": envelope(), "global": { "n": 1 } }).to_string()).is_err());
        assert!(read(&json!({ "t": "envelope", "envelope": { "v": 1 } }).to_string()).is_err());
    }

    #[test]
    fn history_records_are_checked_like_linking_ones() {
        let record = json!({ "scope": "srv:k", "conversationId": "c", "messageId": "m", "sentAt": 5, "message": { "text": "hi" } });
        assert!(matches!(read(&json!({ "t": "history", "records": [record] }).to_string()).unwrap(), FromElectron::History(r) if r.len() == 1));
        assert!(read(&json!({ "t": "history", "records": [{ "scope": "srv:k" }] }).to_string()).is_err());
        let many = vec![record; history_chunks::MAX_RECORDS + 1];
        assert!(read(&json!({ "t": "history", "records": many }).to_string()).is_err());
    }

    #[test]
    fn an_unknown_message_is_ignored_and_a_broken_one_is_not() {
        assert_eq!(read(r#"{"t":"later","x":1}"#).unwrap(), FromElectron::Unknown);
        assert_eq!(read(r#"{"t":"retired","host":"a.example"}"#).unwrap(), FromElectron::Retired { host: "a.example".into() });
        assert!(read(r#"{"t":"retired"}"#).is_err());
        assert!(read("not json").is_err());
        assert!(read(&" ".repeat(MAX_LINE + 1)).is_err());
    }

    #[test]
    fn the_same_person_imports_nothing_and_another_needs_asking() {
        let others = vec!["b".to_string()];
        assert_eq!(decide(true, Some("a"), &others, "a", false), Ok(Case::Same));
        assert_eq!(decide(true, Some("a"), &others, "b", false), Ok(Case::Same));
        assert_eq!(decide(false, Some("z"), &[], "a", false), Ok(Case::Fresh));
        assert_eq!(decide(true, Some("z"), &[], "a", false), Err("other_identity"));
        assert_eq!(decide(true, Some("z"), &[], "a", true), Ok(Case::Added));
    }

    #[test]
    fn replies_are_single_lines() {
        let confirmed = line(&ToElectron::Confirmed { servers: vec![("a.example".into(), true)], history: 3 });
        let back: Value = serde_json::from_str(confirmed.strip_suffix('\n').unwrap()).unwrap();
        assert_eq!(back, json!({ "t": "confirmed", "servers": [{ "host": "a.example", "signedIn": true }], "history": 3 }));
        assert_eq!(serde_json::from_str::<Value>(&line(&ToElectron::Saved(Case::Added))).unwrap(), json!({ "t": "saved", "case": "added" }));
        assert_eq!(line(&ToElectron::Hello { version: "1.0.0".into() }).matches('\n').count(), 1);
    }

    #[test]
    fn only_known_settings_come_over_and_only_where_none_is_set() {
        let theirs: Map<String, Value> = serde_json::from_value(json!({
            "theme.accent": "violet", "theme.radius": "full", "gryt_notification_prefs": "{}", "accessToken_a.example": "t", "serverIdentityPins": "{}",
        }))
        .unwrap();
        let mut taken: Vec<&str> = missing(&theirs, global_kept, |k| k == "theme.radius").map(|(k, _)| k.as_str()).collect();
        taken.sort();
        assert_eq!(taken, ["gryt_notification_prefs", "theme.accent"]);
        assert!(user_kept("micVolume") && user_kept("pushToTalkKey") && user_kept("userVolumes"));
        assert!(!user_kept("micID") && !user_kept("outputDeviceID") && !user_kept("servers") && !user_kept("nickname"));
    }

    #[test]
    fn server_pins_come_from_the_gryt_keys() {
        let pin = json!({ "keyId": "k1", "jwk": { "kty": "EC" }, "firstSeenAt": 1, "lastSeenAt": 2, "lastHost": "a.example", "originKeyId": "k1" });
        let global: Map<String, Value> = serde_json::from_value(json!({
            "serverIdentityPins": json!({ "k1": pin }).to_string(),
            "serverIdentityHostIndex": json!({ "a.example": "k1" }).to_string(),
            "serverIdentityWithdrawnBlocksCleared": "true",
        }))
        .unwrap();
        let pins = server_pins(&global).unwrap();
        assert_eq!((pins.expected_key_id("a.example"), pins.withdrawn_cleared), (Some("k1"), true));
        assert!(server_pins(&Map::new()).is_none());
        assert!(server_pins(&serde_json::from_value(json!({ "serverIdentityPins": "broken" })).unwrap()).is_none());
    }

    #[test]
    fn the_fingerprint_is_the_account_cert_key_thumbprint() {
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8);
        let key = crate::seed::local_identity(&seed, "gryt:account-cert").unwrap();
        assert_eq!(fingerprint(&seed), Some(key.public_jwk().thumbprint()));
        assert_ne!(fingerprint(&seed), fingerprint(&std::array::from_fn::<u8, 32, _>(|i| i as u8 + 1)));
    }
}
