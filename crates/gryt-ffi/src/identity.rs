use gryt_core::lang::tr;
use std::collections::BTreeSet;
use std::sync::Mutex;

use gryt_core::seed::{generate_seed, identity_scope_for, seed_to_words, words_to_seed, SEED_BYTES};
use gryt_session::mls_dm;
use gryt_session::old_messages::OldMessages;
use gryt_session::storage::{try_load_pins, seed_or_create, shared_keys, Storage, BACKUP_UNREACHABLE};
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

pub fn old_app(store: &dyn Storage, command: &Value) -> Value {
    let none = serde_json::Map::new();
    let old = gryt_session::old_app::OldApp { values: command["values"].as_object().unwrap_or(&none), imported_keys: command["imported_keys"].as_str() };
    let mut out = match seed_or_create(store).and_then(|s| gryt_session::old_app::carry_over(store, &s.bytes, &old)) {
        Ok(out) => out,
        Err(message) => return json!({ "type": "old_app", "ok": false, "message": message }),
    };
    if let Err(message) = crate::account::keep_old(store, command) {
        return json!({ "type": "old_app", "ok": false, "message": message });
    }
    (out["type"], out["ok"]) = ("old_app".into(), true.into());
    out
}

// Rows come a page at a time and get no answer; the last command has `done`, and its answer says whether they were kept.
pub fn old_messages(store: &dyn Storage, read: &Mutex<OldMessages>, command: &Value) -> Option<Value> {
    let mut read = read.lock().expect("old messages");
    if command["done"] != true {
        let old_key = command["key"].as_str().unwrap_or_default();
        read.add(old_key, command["rows"].as_array().map_or(&[], Vec::as_slice));
        read.add_devices(old_key, command["devices"].as_array().map_or(&[], Vec::as_slice));
        read.add_groups(old_key, command["groups"].as_array().map_or(&[], Vec::as_slice));
        return None;
    }
    let old = std::mem::take(&mut *read);
    let skipped = old.skipped;
    Some(match seed_or_create(store).and_then(|s| old.keep(store, &s.bytes)) {
        Ok(unfiled) => json!({ "type": "old_messages", "ok": true, "skipped": skipped + unfiled }),
        Err(message) => json!({ "type": "old_messages", "ok": false, "message": message }),
    })
}

pub fn restore(store: &dyn Storage, command: &Value) -> Value {
    let typed = command.get("words").and_then(Value::as_str).unwrap_or_default();
    restored(words_to_seed(typed).and_then(|seed| new_seed(store, &seed, hosts(command))))
}

// Only while the backup can't be read, so it never replaces an identity that's there.
pub fn start_new(store: &dyn Storage, command: &Value) -> Value {
    restored(match store.seed() {
        Err(e) if e == tr(BACKUP_UNREACHABLE) => new_seed(store, &generate_seed(), hosts(command)),
        Err(e) => Err(e),
        Ok(_) => Err(tr("Gryt can reach your backup now. Choose Try again.").into()),
    })
}

fn hosts(command: &Value) -> impl Iterator<Item = String> + '_ {
    command.get("hosts").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string)
}

fn restored(result: Result<(), String>) -> Value {
    match result {
        Ok(()) => json!({ "type": "seed_restored", "ok": true }),
        Err(message) => json!({ "type": "seed_restored", "ok": false, "message": message }),
    }
}

pub use mls_dm::finish_reset;

pub fn new_seed(store: &dyn Storage, seed: &[u8; SEED_BYTES], hosts: impl IntoIterator<Item = String>) -> Result<(), String> {
    let pins = try_load_pins(store)?;
    let hosts: BTreeSet<String> = hosts.into_iter().chain(pins.host_index.keys().cloned()).collect();
    let scopes: Vec<String> = hosts.iter().map(|h| identity_scope_for(h, pins.origin_key_id(h).as_deref())).collect();
    let held = shared_keys();
    mls_dm::change_seed(store, seed, &scopes)?;
    drop(held);
    finish_reset(store);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_store::Memory;
    use mls_dm::RESET;

    #[test]
    fn the_server_is_told_the_old_apps_nobody() {
        use gryt_core::session::{Action, Session};
        let phone = Memory::default();
        let values = json!({ "gryt:contactPrefs": json!({ "global": { "messages": "nobody", "calls": "everyone" }, "servers": {} }).to_string() });
        let taken = old_app(&phone, &json!({ "type": "old_app", "values": values }));
        let mut kept = if taken["contact_prefs"].is_null() { json!({ "messages": "friends", "calls": "friends" }) } else { taken["contact_prefs"].clone() };
        kept["type"] = "contact_prefs".into();
        let (commands, mut sent) = tokio::sync::mpsc::unbounded_channel();
        assert!(crate::dm::contact_prefs(&commands, "a.example", &kept).is_none());
        let mut session = Session::new(gryt_core::identity::Identity::generate(), "Kari", "a.example");
        assert!(session.apply(sent.try_recv().unwrap()).is_none());
        let told: Vec<String> = session
            .on_frame(r#"42["server:joined",{"accessToken":"at"}]"#)
            .into_iter()
            .filter_map(|a| if let Action::Send(f) = a { Some(f) } else { None })
            .filter(|f| f.starts_with(r#"42["contact:prefs:set""#))
            .collect();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains(r#""messages":"nobody""#) && told[0].contains(r#""calls":"nobody""#), "{}", told[0]);
    }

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
    fn an_unreachable_backup_takes_the_words_or_a_new_identity_and_nothing_else() {
        let down = || Memory { unreachable: true.into(), ..Memory::default() };
        let phone = down();
        assert_eq!(words(&phone)["message"], tr(BACKUP_UNREACHABLE));
        assert!(phone.seed.lock().unwrap().is_none(), "no new seed was made");
        let mine = words(&Memory::default())["words"].clone();
        assert_eq!(restore(&phone, &json!({ "words": mine }))["ok"], true);
        assert_eq!(words(&phone)["words"], mine);
        assert_eq!(start_new(&phone, &json!({}))["ok"], false, "there's an identity to keep");
        assert_eq!(words(&phone)["words"], mine);

        let fresh = down();
        joined(&fresh, "one.example");
        assert_eq!(start_new(&fresh, &json!({ "hosts": ["one.example"] }))["ok"], true);
        assert_eq!(mls(&fresh, "one.example"), 0);
        assert_ne!(words(&fresh)["words"], mine);
    }

    #[test]
    fn old_messages_come_a_page_at_a_time_and_answer_once() {
        let (phone, read) = (Memory::default(), Mutex::default());
        let old: Value = serde_json::from_str(include_str!("../../gryt-session/src/old_messages_fixture.json")).unwrap();
        for row in old["rows"].as_array().unwrap() {
            assert!(old_messages(&phone, &read, &json!({ "type": "old_messages", "key": old["key"], "rows": [row] })).is_none());
        }
        assert_eq!(mls(&phone, "a.example"), 0, "nothing is written halfway");
        let done = json!({ "type": "old_messages", "done": true });
        assert_eq!(old_messages(&phone, &read, &done), Some(json!({ "type": "old_messages", "ok": true, "skipped": 0 })));
        assert_eq!(mls(&phone, "a.example"), 1);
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
