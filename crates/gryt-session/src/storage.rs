use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use gryt_core::identity::Identity;
use gryt_core::identity_backup::{self, Key};
use gryt_core::peer_pins::Pins as PeerPins;
use gryt_core::push_rules::PushState;
use gryt_core::seed::{assert_usable_seed, generate_seed, SEED_BYTES};
use gryt_core::server_pins::Pins;

pub const PINS_KEY: &str = "server-pins";
pub const PUSH_KEY: &str = "push";
pub const INSTALL_ID_KEY: &str = "push-install-id";
pub const PROFILE_KEY: &str = "profile";
pub const PEER_PINS_KEY: &str = "peer-pins";
pub const IMPORTED_KEY: &str = "imported-identities";
pub const DM_TEXT_KEY: &str = "notify.dmText";
pub const SEED_SIGNS_DM_KEY: &str = "seed-signs-dm-key";
pub const BACKUP_UNREACHABLE: Msg = msg("Gryt couldn\u{2019}t reach your backup.");
const IMPORTED_LABEL: &str = "gryt-rs-imported-identities-v1";

static SHARED_KEYS: Mutex<()> = Mutex::new(());

pub fn shared_keys() -> MutexGuard<'static, ()> {
    SHARED_KEYS.lock().unwrap_or_else(|e| e.into_inner())
}

pub trait Storage: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn put(&self, key: &str, value: &[u8]) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
    fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String>;
    fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String>;
}

pub struct Seed {
    pub bytes: [u8; SEED_BYTES],
    pub created: bool,
}

pub fn seed_or_create(store: &dyn Storage) -> Result<Seed, String> {
    let _held = shared_keys();
    let seed = match store.seed()? {
        Some(bytes) => Seed { bytes, created: false },
        None => {
            let bytes = generate_seed();
            store.put_seed(&bytes)?;
            Seed { bytes, created: true }
        }
    };
    assert_usable_seed(&seed.bytes)?;
    Ok(seed)
}

pub fn imported_keys(store: &dyn Storage, seed: &[u8; SEED_BYTES]) -> Result<Vec<Key>, String> {
    let Some(sealed) = store.get(IMPORTED_KEY)? else { return Ok(Vec::new()) };
    // Sealed to the seed, so keys kept under an earlier seed don't open and go with it.
    let Ok(plain) = gryt_core::mls_store::open_as(IMPORTED_LABEL, seed, "", &sealed) else { return Ok(Vec::new()) };
    Ok(identity_backup::restore(&String::from_utf8_lossy(&plain))?.keys)
}

pub fn put_imported_keys(store: &dyn Storage, seed: &[u8; SEED_BYTES], keys: &[Key]) -> Result<(), String> {
    let _held = shared_keys();
    if keys.is_empty() {
        return store.delete(IMPORTED_KEY);
    }
    store.put(IMPORTED_KEY, &gryt_core::mls_store::seal_as(IMPORTED_LABEL, seed, "", identity_backup::export(None, keys, 0).as_bytes()))
}

pub fn identity_for(store: &dyn Storage, seed: &[u8; SEED_BYTES], scope: &str) -> Result<Identity, String> {
    match imported_keys(store, seed)?.into_iter().find(|k| k.scope == scope) {
        Some(k) => Ok(k.identity),
        None => gryt_core::seed::local_identity(seed, scope),
    }
}

fn seed_tag(seed: &[u8; SEED_BYTES]) -> String {
    gryt_core::seed::hkdf_sha256(seed, b"", b"gryt seed signs dm key", 16).iter().map(|b| format!("{b:02x}")).collect()
}

// Tagged with the seed, so a later seed from linking doesn't sign with a key nobody published.
pub fn note_seed_signs_dm_key(store: &dyn Storage, seed: &[u8; SEED_BYTES], scopes: &[&str]) -> Result<(), String> {
    store.put(SEED_SIGNS_DM_KEY, serde_json::json!({ "seed": seed_tag(seed), "scopes": scopes }).to_string().as_bytes())
}

// The React Native app signed in with whatever key it had for a server but always signed its DM key with the seed's, so the server holds that one.
pub fn dm_identity_for(store: &dyn Storage, seed: &[u8; SEED_BYTES], scope: &str) -> Result<Identity, String> {
    let noted: serde_json::Value = store.get(SEED_SIGNS_DM_KEY)?.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let seed_signs = noted["seed"] == seed_tag(seed).as_str() && noted["scopes"].as_array().is_some_and(|s| s.iter().any(|s| s == scope));
    match seed_signs {
        true => gryt_core::seed::local_identity(seed, scope),
        false => identity_for(store, seed, scope),
    }
}

fn read_pins(store: &dyn Storage) -> Result<Pins, String> {
    let key = PINS_KEY;
    match store.get(key)? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| trf!("Could not read saved {key}.", key)),
        None => Ok(Pins::default()),
    }
}

pub fn try_load_pins(store: &dyn Storage) -> Result<Pins, String> {
    let _held = shared_keys();
    let mut pins: Pins = read_pins(store)?;
    let before = pins.clone();
    pins.clear_withdrawn_blocks_once();
    if pins != before {
        write_pins(store, &pins)?;
    }
    Ok(pins)
}

pub fn load_pins(store: &dyn Storage) -> Pins {
    try_load_pins(store).unwrap_or_else(|_| Pins { withdrawn_cleared: true, ..Default::default() })
}

pub fn save_pin_changes(store: &dyn Storage, before: &Pins, after: &Pins) -> Result<Pins, String> {
    let _held = shared_keys();
    let mut pins: Pins = read_pins(store)?;
    merge_changes(&mut pins.pins, &before.pins, &after.pins);
    merge_changes(&mut pins.host_index, &before.host_index, &after.host_index);
    merge_changes(&mut pins.lineage_hints, &before.lineage_hints, &after.lineage_hints);
    pins.blocked.retain(|b| after.blocked.contains(b) || !before.blocked.contains(b));
    for b in after.blocked.iter().filter(|b| !before.blocked.contains(b)) {
        if !pins.blocked.contains(b) {
            pins.blocked.push(b.clone());
        }
    }
    pins.withdrawn_cleared |= after.withdrawn_cleared;
    write_pins(store, &pins)?;
    Ok(pins)
}

pub fn load_peer_pins(store: &dyn Storage) -> Result<PeerPins, String> {
    match store.get(PEER_PINS_KEY)? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| tr("Could not read saved peer pins.").to_string()),
        None => Ok(PeerPins::default()),
    }
}

pub fn save_peer_pin_changes(store: &dyn Storage, before: &PeerPins, after: &PeerPins) -> Result<PeerPins, String> {
    let _held = shared_keys();
    let mut pins = load_peer_pins(store)?;
    merge_changes(&mut pins, before, after);
    store.put(PEER_PINS_KEY, &serde_json::to_vec(&pins).map_err(|e| e.to_string())?)?;
    Ok(pins)
}

fn merge_changes<V: Clone + PartialEq>(into: &mut BTreeMap<String, V>, before: &BTreeMap<String, V>, after: &BTreeMap<String, V>) {
    for (k, v) in after.iter().filter(|(k, v)| before.get(*k) != Some(*v)) {
        into.insert(k.clone(), v.clone());
    }
    for k in before.keys().filter(|k| !after.contains_key(*k)) {
        into.remove(k);
    }
}

pub fn save_pins(store: &dyn Storage, pins: &Pins) {
    let _ = write_pins(store, pins);
}

fn write_pins(store: &dyn Storage, pins: &Pins) -> Result<(), String> {
    store.put(PINS_KEY, &serde_json::to_vec(pins).map_err(|e| e.to_string())?)
}

pub fn load_push(store: &dyn Storage) -> PushState {
    let raw = store.get(PUSH_KEY).ok().flatten().and_then(|b| String::from_utf8(b).ok());
    PushState::parse(raw.as_deref())
}

pub fn save_push(store: &dyn Storage, state: &PushState) -> Result<(), String> {
    store.put(PUSH_KEY, state.to_json().to_string().as_bytes())
}

pub fn install_id(store: &dyn Storage) -> Result<String, String> {
    if let Some(id) = store.get(INSTALL_ID_KEY)?.and_then(|b| String::from_utf8(b).ok()) {
        return Ok(id);
    }
    let id = gryt_core::push_client::new_install_id(&mut rand_core::OsRng);
    store.put(INSTALL_ID_KEY, id.as_bytes())?;
    Ok(id)
}

fn profile(store: &dyn Storage) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    Ok(store.get(PROFILE_KEY)?.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
}

pub fn nickname(store: &dyn Storage) -> Result<String, String> {
    if let Some(name) = profile(store)?.get("nickname").and_then(|n| n.as_str()).filter(|n| !n.trim().is_empty()) {
        return Ok(name.to_string());
    }
    let name = gryt_core::random_name::pick();
    let _ = set_nickname(store, name);
    Ok(name.to_string())
}

pub fn set_nickname(store: &dyn Storage, nickname: &str) -> Result<(), String> {
    let mut kept = profile(store)?;
    kept.insert("nickname".into(), nickname.trim().into());
    store.put(PROFILE_KEY, serde_json::Value::Object(kept).to_string().as_bytes())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Memory {
        fail_reads: std::sync::atomic::AtomicBool,
        values: Mutex<HashMap<String, Vec<u8>>>,
        seed: Mutex<Option<[u8; SEED_BYTES]>>,
    }

    impl Storage for Memory {
        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            if self.fail_reads.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("temporary read failure".into());
            }
            Ok(self.values.lock().unwrap().get(key).cloned())
        }
        fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
            self.values.lock().unwrap().insert(key.into(), value.into());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            self.values.lock().unwrap().remove(key);
            Ok(())
        }
        fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
            Ok(*self.seed.lock().unwrap())
        }
        fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
            *self.seed.lock().unwrap() = Some(*seed);
            Ok(())
        }
    }

    struct Locked;

    impl Storage for Locked {
        fn get(&self, _: &str) -> Result<Option<Vec<u8>>, String> {
            Err("locked".into())
        }
        fn put(&self, _: &str, _: &[u8]) -> Result<(), String> {
            Err("locked".into())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Err("locked".into())
        }
        fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
            Err("locked".into())
        }
        fn put_seed(&self, _: &[u8; SEED_BYTES]) -> Result<(), String> {
            Err("locked".into())
        }
    }

    #[test]
    fn a_seed_is_made_once_and_kept() {
        let store = Memory::default();
        let first = seed_or_create(&store).unwrap();
        assert!(first.created);
        let again = seed_or_create(&store).unwrap();
        assert!(!again.created);
        assert_eq!(again.bytes, first.bytes);
    }

    #[test]
    fn a_locked_or_broken_seed_is_an_error_not_a_new_identity() {
        assert_eq!(seed_or_create(&Locked).err().unwrap(), "locked");
        let store = Memory::default();
        *store.seed.lock().unwrap() = Some([7; SEED_BYTES]);
        assert!(seed_or_create(&store).is_err());
        assert_eq!(*store.seed.lock().unwrap(), Some([7; SEED_BYTES]));
    }

    #[test]
    fn imported_keys_are_used_for_their_scope_and_dropped_with_the_seed() {
        let store = Memory::default();
        let seed = seed_or_create(&store).unwrap().bytes;
        let key = Key { scope: "srv:abc".into(), host: Some("chat.example".into()), identity: Identity::generate() };
        let subject = key.identity.subject().to_string();
        put_imported_keys(&store, &seed, &[key]).unwrap();
        assert!(!String::from_utf8_lossy(&store.get(IMPORTED_KEY).unwrap().unwrap()).contains("privateJwk"), "kept sealed");
        assert_eq!(identity_for(&store, &seed, "srv:abc").unwrap().subject(), subject);
        assert_eq!(identity_for(&store, &seed, "other.example").unwrap().subject(), gryt_core::seed::local_identity(&seed, "other.example").unwrap().subject());
        assert!(imported_keys(&store, &generate_seed()).unwrap().is_empty());
        assert!(imported_keys(&Locked, &seed).is_err());
        put_imported_keys(&store, &seed, &[]).unwrap();
        assert!(store.get(IMPORTED_KEY).unwrap().is_none());
    }

    #[test]
    fn push_state_and_install_id_are_kept() {
        let store = Memory::default();
        let id = install_id(&store).unwrap();
        assert_eq!(install_id(&store).unwrap(), id);
        assert!(install_id(&Locked).is_err());
        let mut state = load_push(&store);
        state.caps.insert("chat.example.com".into(), "p_cap".into());
        save_push(&store, &state).unwrap();
        assert_eq!(load_push(&store), state);
    }

    #[test]
    fn a_nickname_is_picked_once_and_kept_beside_the_rest_of_the_profile() {
        let store = Memory::default();
        store.put(PROFILE_KEY, br#"{"avatarUri":"file:///a.jpg","nickname":"  "}"#).unwrap();
        let picked = nickname(&store).unwrap();
        assert!(gryt_core::random_name::NAME_POOL.contains(&picked.as_str()));
        assert_eq!(nickname(&store).unwrap(), picked);
        set_nickname(&store, " Kari ").unwrap();
        assert_eq!(nickname(&store).unwrap(), "Kari");
        let kept: serde_json::Value = serde_json::from_slice(&store.get(PROFILE_KEY).unwrap().unwrap()).unwrap();
        assert_eq!(kept["avatarUri"], "file:///a.jpg");
        assert!(nickname(&Locked).is_err());
    }

    #[test]
    fn pins_round_trip_and_withdrawn_blocks_clear_once() {
        let store = Memory::default();
        let mut pins = load_pins(&store);
        assert!(pins.withdrawn_cleared);
        assert!(store.get(PINS_KEY).unwrap().is_some());
        pins.save_pin("k1", serde_json::json!({}), "chat.example.com", None, 0);
        save_pins(&store, &pins);
        assert_eq!(load_pins(&store), pins);
        store.put(PINS_KEY, b"not json").unwrap();
        assert_eq!(load_pins(&store), Pins { withdrawn_cleared: true, ..Default::default() });
        assert_eq!(load_pins(&Locked), Pins { withdrawn_cleared: true, ..Default::default() });
    }

    #[test]
    fn read_errors_do_not_overwrite_pins_and_retry_merges() {
        use std::sync::atomic::Ordering;
        let store = Memory::default();
        let mut old = Pins::default();
        old.host_index.insert("a.example".into(), "a".into());
        save_pins(&store, &old);
        let mut new = old.clone();
        new.host_index.insert("b.example".into(), "b".into());
        store.put(PEER_PINS_KEY, b"{ }").unwrap();
        store.fail_reads.store(true, Ordering::Relaxed);
        assert!(try_load_pins(&store).is_err());
        assert!(save_pin_changes(&store, &old, &new).is_err());
        assert!(save_peer_pin_changes(&store, &PeerPins::default(), &PeerPins::default()).is_err());
        store.fail_reads.store(false, Ordering::Relaxed);
        assert_eq!(read_pins(&store).unwrap(), old);
        assert_eq!(store.get(PEER_PINS_KEY).unwrap().unwrap(), b"{ }");
        assert_eq!(save_pin_changes(&store, &old, &new).unwrap(), new);
        for key in [PINS_KEY, PEER_PINS_KEY] {
            store.put(key, b"broken").unwrap();
        }
        assert!(try_load_pins(&store).is_err());
        assert!(save_pin_changes(&store, &old, &new).is_err());
        assert!(save_peer_pin_changes(&store, &PeerPins::default(), &PeerPins::default()).is_err());
        for key in [PINS_KEY, PEER_PINS_KEY] {
            assert_eq!(store.get(key).unwrap().unwrap(), b"broken");
        }
    }

    #[test]
    fn two_sessions_on_one_store_keep_each_others_server_pins() {
        use gryt_core::server_pins::{BlockReason, BlockedServer};
        let store = Memory::default();
        let (a, b) = (load_pins(&store), load_pins(&store));
        let mut a_after = a.clone();
        a_after.save_pin("ka", serde_json::json!({}), "a.example", None, 1);
        let a_now = save_pin_changes(&store, &a, &a_after).unwrap();
        let mut b_after = b.clone();
        b_after.save_pin("kb", serde_json::json!({}), "b.example", None, 2);
        let blocked = BlockedServer { host: "b.example".into(), key_id: Some("kx".into()), expected_key_id: "kb".into(), blocked_at: 3, reason: BlockReason::KeyMismatch };
        b_after.block(blocked.clone());
        save_pin_changes(&store, &b, &b_after).unwrap();
        let stored = load_pins(&store);
        assert_eq!(stored.expected_key_id("a.example"), Some("ka"));
        assert_eq!(stored.expected_key_id("b.example"), Some("kb"));
        assert_eq!(stored.blocked, vec![blocked.clone()]);
        let mut a_forgot = a_now.clone();
        a_forgot.forget_host("a.example");
        let a_now = save_pin_changes(&store, &a_now, &a_forgot).unwrap();
        assert_eq!(a_now, load_pins(&store));
        assert_eq!(a_now.expected_key_id("a.example"), None);
        assert_eq!(a_now.expected_key_id("b.example"), Some("kb"));
        assert_eq!(a_now.blocked, vec![blocked]);
    }

    #[test]
    fn two_sessions_on_one_store_keep_each_others_peer_pins() {
        let store = Memory::default();
        let pin = |at| gryt_core::peer_pins::PeerPin { thumbprint: "t".into(), dm_public_key: "k".into(), person_public_key: None, first_seen_at: at, last_seen_at: at, compared_at: None, dm_proven_at: None, person_proven_at: None };
        let (a, b) = (load_peer_pins(&store).unwrap(), load_peer_pins(&store).unwrap());
        let mut a_after = a.clone();
        a_after.insert("a.example u1".into(), pin(1));
        save_peer_pin_changes(&store, &a, &a_after).unwrap();
        let mut b_after = b.clone();
        b_after.insert("b.example u2".into(), pin(2));
        let now = save_peer_pin_changes(&store, &b, &b_after).unwrap();
        assert_eq!(now.keys().collect::<Vec<_>>(), ["a.example u1", "b.example u2"]);
        assert_eq!(load_peer_pins(&store).unwrap(), now);
    }

    struct SlowOnce(Memory);

    impl Storage for SlowOnce {
        fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            self.0.get(key)
        }
        fn put(&self, key: &str, value: &[u8]) -> Result<(), String> {
            self.0.put(key, value)
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            self.0.delete(key)
        }
        fn seed(&self) -> Result<Option<[u8; SEED_BYTES]>, String> {
            let seed = self.0.seed();
            std::thread::sleep(std::time::Duration::from_millis(20));
            seed
        }
        fn put_seed(&self, seed: &[u8; SEED_BYTES]) -> Result<(), String> {
            match self.0.seed()? {
                Some(_) => Err("already saved".into()),
                None => self.0.put_seed(seed),
            }
        }
    }

    #[test]
    fn sessions_starting_together_make_one_seed() {
        let store = std::sync::Arc::new(SlowOnce(Memory::default()));
        let runs: Vec<_> = (0..4).map(|_| store.clone()).map(|s| std::thread::spawn(move || seed_or_create(&*s))).collect();
        let seeds: Vec<Seed> = runs.into_iter().map(|t| t.join().unwrap().unwrap()).collect();
        assert_eq!(seeds.iter().filter(|s| s.created).count(), 1);
        assert!(seeds.iter().all(|s| s.bytes == seeds[0].bytes));
    }
}
