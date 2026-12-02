use gryt_core::seed::{identity_scope_for, seed_to_words, words_to_seed};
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
    if let Err(message) = store.put_seed(&seed) {
        return json!({ "type": "seed_restored", "ok": false, "message": message });
    }
    let pins = load_pins(store);
    for host in command.get("hosts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        let scope = identity_scope_for(host, pins.origin_key_id(host).as_deref());
        let _ = store.delete(&mls_dm::key(&scope, "removed"));
    }
    json!({ "type": "seed_restored", "ok": true })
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

    #[test]
    fn wrong_words_change_nothing_and_say_why() {
        let store = Memory::default();
        let out = restore(&store, &json!({ "words": "owl owl owl" }));
        assert_eq!(out["ok"], false);
        assert!(out["message"].as_str().unwrap().contains("24"));
        assert!(store.seed.lock().unwrap().is_none());
    }
}
