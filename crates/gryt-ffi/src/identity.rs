use std::collections::BTreeSet;

use gryt_core::seed::{hkdf_sha256, identity_scope_for, seed_to_words, words_to_seed, SEED_BYTES};
use gryt_session::mls_dm;
use gryt_session::storage::{load_pins, seed_or_create, Storage};
use serde_json::{json, Value};

fn error(message: impl Into<String>) -> Value {
    json!({ "type": "error", "message": message.into() })
}

pub fn words(store: &dyn Storage) -> Value {
    match seed_or_create(store).and_then(|s| seed_to_words(&s.bytes)) {
        Ok(words) => json!({ "type": "seed_words", "words": words }),
        Err(message) => error(message),
    }
}

pub fn restore(store: &dyn Storage, command: &Value) -> Value {
    let typed = command.get("words").and_then(Value::as_str).unwrap_or_default();
    let seed = match words_to_seed(typed) {
        Ok(seed) => seed,
        Err(message) => return json!({ "type": "seed_restored", "ok": false, "message": message }),
    };
    let hosts = command.get("hosts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string);
    match new_seed(store, &seed, hosts) {
        Ok(()) => json!({ "type": "seed_restored", "ok": true }),
        Err(message) => json!({ "type": "seed_restored", "ok": false, "message": message }),
    }
}

const RESET: &str = "mls/reset-pending";

fn tag(seed: &[u8; SEED_BYTES]) -> String {
    hkdf_sha256(seed, b"", b"gryt mls reset", 16).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn new_seed(store: &dyn Storage, seed: &[u8; SEED_BYTES], hosts: impl IntoIterator<Item = String>) -> Result<(), String> {
    let pins = load_pins(store);
    let hosts: BTreeSet<String> = hosts.into_iter().chain(pins.host_index.keys().cloned()).collect();
    let scopes: Vec<String> = hosts.iter().map(|h| identity_scope_for(h, pins.origin_key_id(h).as_deref())).collect();
    if store.seed()?.as_ref() == Some(seed) {
        store.put_seed(seed)?;
        for scope in &scopes {
            let _ = store.delete(&mls_dm::key(scope, "removed"));
        }
        return Ok(());
    }
    store.put(RESET, json!({ "seed": tag(seed), "scopes": scopes }).to_string().as_bytes())?;
    if let Err(e) = store.put_seed(seed) {
        let _ = store.delete(RESET);
        return Err(e);
    }
    finish_reset(store);
    Ok(())
}

pub fn finish_reset(store: &dyn Storage) {
    let Ok(Some(bytes)) = store.get(RESET) else { return };
    let marker: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    let Ok(stored) = store.seed() else { return };
    if stored.map(|s| tag(&s)).as_deref() == marker["seed"].as_str() {
        let scopes = marker["scopes"].as_array().into_iter().flatten().filter_map(Value::as_str);
        if !scopes.map(|scope| mls_dm::forget(store, scope)).fold(true, |ok, r| ok & r.is_ok()) {
            return;
        }
    }
    let _ = store.delete(RESET);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;

    #[test]
    fn the_words_restore_the_same_seed_on_another_store() {
        let phone = Memory::default();
        let shown = words(&phone);
        assert_eq!(shown["type"], "seed_words");
        assert_eq!(shown["words"].as_str().unwrap().split(' ').count(), 24);
        let other = Memory::default();
        other.put(&mls_dm::key("one.example", "removed"), b"1").unwrap();
        other.put(&mls_dm::key("two.example", "removed"), b"1").unwrap();
        let done = restore(&other, &json!({ "words": shown["words"], "hosts": ["one.example"] }));
        assert_eq!(done, json!({ "type": "seed_restored", "ok": true }));
        assert_eq!(*other.seed.lock().unwrap(), *phone.seed.lock().unwrap());
        assert!(other.get(&mls_dm::key("one.example", "removed")).unwrap().is_none());
        assert!(other.get(&mls_dm::key("two.example", "removed")).unwrap().is_some());
    }

    fn mls(store: &Memory, host: &str) -> usize {
        let scope = identity_scope_for(host, None);
        ["state", "archive", "seen", "removed"].iter().filter(|k| store.get(&mls_dm::key(&scope, k)).unwrap().is_some()).count()
    }

    fn joined(store: &Memory, host: &str) {
        let scope = identity_scope_for(host, None);
        for kind in ["state", "archive", "seen"] {
            store.put(&mls_dm::key(&scope, kind), b"old").unwrap();
        }
    }

    #[test]
    fn a_new_seed_forgets_this_phones_mls_state_for_its_servers() {
        let phone = Memory::default();
        let old = words(&phone);
        joined(&phone, "one.example");
        joined(&phone, "elsewhere.example");
        let other = words(&Memory::default());
        assert_eq!(restore(&phone, &json!({ "words": other["words"], "hosts": ["one.example"] }))["ok"], true);
        assert_eq!(mls(&phone, "one.example"), 0);
        assert_eq!(mls(&phone, "elsewhere.example"), 3);
        assert_ne!(words(&phone)["words"], old["words"]);
    }

    #[test]
    fn the_same_words_again_keep_the_mls_state() {
        let phone = Memory::default();
        let same = words(&phone);
        joined(&phone, "one.example");
        assert_eq!(restore(&phone, &json!({ "words": same["words"], "hosts": ["one.example"] }))["ok"], true);
        assert_eq!(mls(&phone, "one.example"), 3);
    }

    #[test]
    fn a_failed_restore_leaves_the_old_seed_and_mls_state() {
        let phone = Memory::default();
        let old = words(&phone);
        joined(&phone, "one.example");
        let other = words(&Memory::default());
        let wrong = restore(&phone, &json!({ "words": "owl owl owl", "hosts": ["one.example"] }));
        assert_eq!(wrong["ok"], false);
        let locked = Memory { seed_fails: true, ..Memory::default() };
        *locked.seed.lock().unwrap() = *phone.seed.lock().unwrap();
        joined(&locked, "one.example");
        let refused = restore(&locked, &json!({ "words": other["words"], "hosts": ["one.example"] }));
        assert_eq!(refused, json!({ "type": "seed_restored", "ok": false, "message": "locked" }));
        for store in [&phone, &locked] {
            assert_eq!(words(store)["words"], old["words"]);
            assert_eq!(mls(store, "one.example"), 3);
            assert!(store.get(RESET).unwrap().is_none());
        }
    }

    #[test]
    fn a_reset_cut_short_finishes_on_the_next_start() {
        let phone = Memory::default();
        words(&phone);
        joined(&phone, "one.example");
        let other = words(&Memory::default());
        phone.deletes_fail.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(restore(&phone, &json!({ "words": other["words"], "hosts": ["one.example"] }))["ok"], true);
        assert_eq!(mls(&phone, "one.example"), 3);
        finish_reset(&phone);
        assert!(phone.get(RESET).unwrap().is_some(), "the marker stays until every delete works");
        phone.deletes_fail.store(false, std::sync::atomic::Ordering::Relaxed);
        finish_reset(&phone);
        assert_eq!(mls(&phone, "one.example"), 0);
        assert!(phone.get(RESET).unwrap().is_none());
    }

    #[test]
    fn a_marker_for_a_seed_that_never_landed_is_dropped() {
        let phone = Memory::default();
        words(&phone);
        joined(&phone, "one.example");
        phone.put(RESET, json!({ "seed": "not this one", "scopes": ["one.example"] }).to_string().as_bytes()).unwrap();
        finish_reset(&phone);
        assert_eq!(mls(&phone, "one.example"), 3);
        assert!(phone.get(RESET).unwrap().is_none());
    }

    #[test]
    fn wrong_words_change_nothing_and_say_why() {
        let store = Memory::default();
        let out = restore(&store, &json!({ "words": "owl owl owl" }));
        assert_eq!(out["ok"], false);
        assert!(out["message"].as_str().unwrap().contains("24"));
        assert!(store.seed.lock().unwrap().is_none());
    }
}
