use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use gryt_core::member_keys::PinnedPeople;
use gryt_core::mls_driver::{Answer, Decrypted, LogEntry, MlsPins, Refusal, Wire};
use gryt_core::mls_store::{open_as, seal_as};
use gryt_core::old_mls::{decode_stash, encode_stash, read_pending, Entry, OldGroup, Who, Zeroizing};
use serde_json::{json, Value};

use crate::mls_dm::{key, now_ms};
use crate::storage::Storage;

pub const OLD_GROUPS: &str = "gryt-rs-mls-old-groups-v1";
pub const OLD_LOG: &str = "gryt-rs-mls-old-log-v1";
const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const PAGE: u64 = 10;
const SAVE_EVERY: usize = 10;
const BETWEEN_PAGES: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_millis(300) };
const RATE_LIMIT_TRIES: usize = 3;
const RATE_LIMIT_MAX_WAIT: Duration = Duration::from_secs(5);
const AGAIN_FIRST: Duration = Duration::from_secs(30);
const AGAIN_MOST: Duration = Duration::from_secs(15 * 60);

pub enum Found {
    Message(Decrypted),
    Settled(String),
    Released(String),
    Kept(Vec<String>),
}

pub fn stash(store: &dyn Storage, seed: &[u8; 32], scope: &str, groups: &[OldGroup]) -> Result<(), String> {
    store.put(&key(scope, "old_groups"), &seal_as(OLD_GROUPS, seed, scope, &encode_stash(now_ms(), groups)))
}

// What the old app's groups still owe; a stash past the server's retention is dropped unread.
pub fn stashed(store: &dyn Storage, seed: &[u8; 32], scope: &str) -> Vec<OldGroup> {
    let Some(sealed) = store.get(&key(scope, "old_groups")).ok().flatten() else { return Vec::new() };
    let plain = open_as(OLD_GROUPS, seed, scope, &sealed).ok().map(Zeroizing::new);
    match plain.as_deref().and_then(|p| decode_stash(p)) {
        Some((at, groups)) if now_ms() - at < KEEP_MS => groups,
        _ => {
            let _ = store.delete(&key(scope, "old_groups"));
            drop_logs(store, scope);
            Vec::new()
        }
    }
}

pub fn settle(store: &dyn Storage, seed: &[u8; 32], scope: &str, conversation_id: &str) -> Result<(), String> {
    let Some(sealed) = store.get(&key(scope, "old_groups"))? else { return Ok(()) };
    let Some((at, groups)) = open_as(OLD_GROUPS, seed, scope, &sealed).ok().map(Zeroizing::new).and_then(|p| decode_stash(&p)) else {
        drop_logs(store, scope);
        return store.delete(&key(scope, "old_groups"));
    };
    drop_log(store, scope, conversation_id);
    let left: Vec<OldGroup> = groups.into_iter().filter(|g| g.conversation_id != conversation_id).collect();
    if left.is_empty() {
        drop_logs(store, scope);
        return store.delete(&key(scope, "old_groups"));
    }
    store.put(&key(scope, "old_groups"), &seal_as(OLD_GROUPS, seed, scope, &encode_stash(at, &left)))
}

pub fn old_devices(store: &dyn Storage, scope: &str) -> Vec<String> {
    store.get(&key(scope, "old_devices")).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn keep_old_devices(store: &dyn Storage, scope: &str, devices: &[String]) -> Result<(), String> {
    if devices.is_empty() {
        return store.delete(&key(scope, "old_devices"));
    }
    store.put(&key(scope, "old_devices"), &serde_json::to_vec(devices).map_err(|e| e.to_string())?)
}

pub fn gone_devices(store: &dyn Storage, scope: &str) -> Vec<String> {
    store.get(&key(scope, "old_devices_gone")).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn keep_gone_devices(store: &dyn Storage, scope: &str, devices: &[String]) -> Result<(), String> {
    store.put(&key(scope, "old_devices_gone"), &serde_json::to_vec(devices).map_err(|e| e.to_string())?)
}

type Index = BTreeMap<String, usize>;

fn index(store: &dyn Storage, scope: &str) -> Index {
    store.get(&key(scope, "old_log")).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn keep_index(store: &dyn Storage, scope: &str, index: &Index) {
    let _ = if index.is_empty() { store.delete(&key(scope, "old_log")) } else { serde_json::to_vec(index).map_err(|e| e.to_string()).and_then(|b| store.put(&key(scope, "old_log"), &b)) };
}

fn chunk_key(scope: &str, conversation_id: &str, chunk: usize) -> String {
    let id: String = conversation_id.bytes().map(|b| format!("{b:02x}")).collect();
    key(scope, &format!("old_log.{id}.{chunk}"))
}

fn saved_log(store: &dyn Storage, seed: &[u8; 32], scope: &str, conversation_id: &str) -> Vec<Entry> {
    let mut all = index(store, scope);
    let chunks = all.get(conversation_id).copied().unwrap_or(0);
    let mut entries = Vec::new();
    for i in 0..chunks {
        let sealed = store.get(&chunk_key(scope, conversation_id, i)).ok().flatten();
        let Some(list) = sealed.and_then(|s| open_as(OLD_LOG, seed, scope, &s).ok()).and_then(|p| serde_json::from_slice::<Vec<Value>>(&p).ok()) else {
            all.insert(conversation_id.into(), i);
            keep_index(store, scope, &all);
            break;
        };
        entries.extend(list.iter().filter_map(entry_from));
    }
    entries
}

// Appended in pieces, so a long log costs one write per save rather than the whole log again.
fn append_log(store: &dyn Storage, seed: &[u8; 32], scope: &str, conversation_id: &str, entries: &[Entry]) {
    if entries.is_empty() {
        return;
    }
    let mut all = index(store, scope);
    let chunk = all.get(conversation_id).copied().unwrap_or(0);
    let Ok(plain) = serde_json::to_vec(&entries.iter().map(entry_to).collect::<Vec<_>>()) else { return };
    if store.put(&chunk_key(scope, conversation_id, chunk), &seal_as(OLD_LOG, seed, scope, &plain)).is_ok() {
        all.insert(conversation_id.into(), chunk + 1);
        keep_index(store, scope, &all);
    }
}

fn drop_log(store: &dyn Storage, scope: &str, conversation_id: &str) {
    let mut all = index(store, scope);
    for i in 0..all.remove(conversation_id).unwrap_or(0) {
        let _ = store.delete(&chunk_key(scope, conversation_id, i));
    }
    keep_index(store, scope, &all);
}

pub fn drop_logs(store: &dyn Storage, scope: &str) {
    for c in index(store, scope).keys() {
        drop_log(store, scope, c);
    }
    let _ = store.delete(&key(scope, "old_log"));
}

fn entry_to(e: &Entry) -> Value {
    json!([e.seq, e.kind, e.epoch, e.sender_server_user_id, e.sender_device_id, gryt_core::identity::b64url(&e.data), e.created_at])
}

fn entry_from(v: &Value) -> Option<Entry> {
    let (seq, kind, epoch, sender, device, data, at): (u64, String, u64, String, String, String, String) = serde_json::from_value(v.clone()).ok()?;
    Some(Entry { seq, kind, epoch, sender_server_user_id: sender, sender_device_id: device, data: gryt_core::server_pins::base64url_decode(&data)?, created_at: at })
}

enum Fetched {
    Whole,
    Gone,
    Later,
}

pub enum Pass {
    Done,
    Again,
}

async fn call(wire: &Wire, payload: Value) -> Result<Answer, Refusal> {
    let mut tries = 0;
    loop {
        match wire.call("mls:log:fetch", payload.clone(), vec![]).await {
            Err(r) if r.error == "rate_limited" && tries + 1 < RATE_LIMIT_TRIES => {
                tries += 1;
                let wait = r.body["retryAfterMs"].as_u64().map_or(Duration::from_secs(1), Duration::from_millis);
                tokio::time::sleep(wait.min(RATE_LIMIT_MAX_WAIT)).await;
            }
            other => return other,
        }
    }
}

// Each page is kept as it comes, so a log too long for one connect carries on from there the next time.
async fn fetch(wire: &Wire, g: &OldGroup, have: &mut Vec<Entry>, save: &(dyn Fn(&[Entry]) + Sync)) -> Fetched {
    let mut after = have.last().map_or(g.cursor, |e| e.seq.max(g.cursor));
    let mut kept = have.len();
    let mut page = 0;
    let got = loop {
        if page > 0 {
            tokio::time::sleep(BETWEEN_PAGES).await;
        }
        page += 1;
        let a = match call(wire, json!({ "conversationId": g.conversation_id, "after": after, "limit": PAGE })).await {
            Ok(a) => a,
            Err(r) if r.error == "not_found" || r.error == "not_supported" => break Fetched::Gone,
            Err(_) => break Fetched::Later,
        };
        if a.body["group"]["groupId"].as_str().map(str::to_ascii_lowercase).as_deref() != Some(g.group_id.as_str()) {
            break Fetched::Gone;
        }
        for v in a.body["entries"].as_array().into_iter().flatten() {
            let Some(e) = LogEntry::read(v, &a.binary).filter(|e| e.conversation_id == g.conversation_id && e.group_id.eq_ignore_ascii_case(&g.group_id) && e.seq > after) else { continue };
            have.push(Entry { seq: e.seq, kind: e.kind, epoch: e.epoch, sender_server_user_id: e.sender_server_user_id, sender_device_id: e.sender_device_id, data: e.data, created_at: e.created_at });
        }
        let next = a.body["nextCursor"].as_u64().unwrap_or(after);
        if a.body["hasMore"] != true {
            break Fetched::Whole;
        }
        if next <= after {
            break Fetched::Later;
        }
        after = next;
        if page % SAVE_EVERY == 0 {
            save(&have[kept..]);
            kept = have.len();
        }
    };
    save(&have[kept..]);
    got
}

fn peer_pinned(people: &PinnedPeople, peer: &str) -> bool {
    let pins = people.pins.lock().unwrap_or_else(|e| e.into_inner());
    gryt_core::peer_pins::get(&pins, &people.scope, peer).is_some_and(|p| p.person_public_key.is_some())
}

// Runs until the stash is empty, waiting longer between passes; each pass first says which groups are still stashed.
pub async fn recover(wire: Wire, store: Arc<dyn Storage>, seed: [u8; 32], people: Arc<PinnedPeople>, found: impl Fn(Found) + Send + Sync) {
    let mut wait = AGAIN_FIRST;
    loop {
        let groups = stashed(&*store, &seed, &people.scope);
        found(Found::Kept(groups.iter().map(|g| g.conversation_id.clone()).collect()));
        if groups.is_empty() {
            return;
        }
        let _ = recover_as(&wire, &*store, &seed, &people, &*people, groups, &found).await;
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(AGAIN_MOST);
    }
}

// Only a conversation known to have someone other than exactly one friend is released for good; anything that may still change is held.
async fn recover_as(wire: &Wire, store: &dyn Storage, seed: &[u8; 32], people: &PinnedPeople, pins: &dyn MlsPins, groups: Vec<OldGroup>, found: impl Fn(Found)) -> Pass {
    let scope = people.scope.clone();
    for c in index(store, &scope).into_keys().filter(|c| !groups.iter().any(|g| g.conversation_id == *c)) {
        drop_log(store, &scope, &c);
    }
    let mut again = false;
    for g in groups {
        let members = people.members.lock().unwrap().get(&g.conversation_id).cloned();
        let peer = match members.as_ref().map(|ms| ms.iter().filter(|m| **m != people.me).cloned().collect::<Vec<String>>()) {
            Some(others) if others.len() != 1 => {
                found(Found::Released(g.conversation_id.clone()));
                continue;
            }
            Some(others) => others.into_iter().next(),
            None => None,
        };
        let mut have = saved_log(store, seed, &scope, &g.conversation_id);
        let save = |entries: &[Entry]| append_log(store, seed, &scope, &g.conversation_id, entries);
        if let Fetched::Later = fetch(wire, &g, &mut have, &save).await {
            again = true;
            continue;
        }
        if !peer.is_some_and(|p| peer_pinned(people, &p)) {
            again = true;
            continue;
        }
        let who = Who { scope: &scope, my_person_key: people.own_person_key, pins };
        let read = read_pending(&g, &who, &have);
        if read.unattributed > 0 {
            again = true;
            continue;
        }
        for o in read.opened {
            found(Found::Message(Decrypted { conversation_id: g.conversation_id.clone(), seq: o.seq, epoch: o.epoch, sender_server_user_id: o.sender_id, sender_device_id: o.sender_device_id, plaintext: o.plaintext, created_at: o.created_at }));
        }
        found(Found::Settled(g.conversation_id.clone()));
    }
    if again { Pass::Again } else { Pass::Done }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::old_messages::OldMessages;
    use crate::storage::tests::Memory;
    use gryt_core::peer_pins::{PeerPin, Pins};
    use gryt_core::server_pins::Pins as ServerPins;
    use gryt_core::dm_archive::{read, Content, Read};
    use serde_json::Value;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tokio::sync::mpsc::unbounded_channel;

    const SEED: [u8; 32] = *b"a seed only ever used in a test.";
    const SCOPE: &str = "srv:k1";

    #[derive(Clone, Copy, PartialEq)]
    enum Serve {
        Log,
        OtherGroup,
        Refuse(&'static str),
        Stuck,
        Cut(usize),
        Broken(&'static str),
    }

    // dm_a and dm_b aren't ids derived from the pair, which PinnedPeople::person_of insists on.
    struct AnyChat<'a>(&'a PinnedPeople);

    impl MlsPins for AnyChat<'_> {
        fn person_of(&self, conversation_id: &str, key: &[u8; 32]) -> Option<String> {
            if *key == self.0.own_person_key {
                return Some(self.0.me.clone());
            }
            let presented = gryt_core::identity::b64url(key);
            let pins = self.0.pins.lock().unwrap();
            let members = self.0.members.lock().unwrap();
            members.get(conversation_id)?.iter().find(|m| **m != self.0.me && gryt_core::peer_pins::get(&pins, &self.0.scope, m).and_then(|p| p.person_public_key.as_deref()) == Some(presented.as_str())).cloned()
        }
        fn seen_on_mls(&self, _: &str) -> bool {
            false
        }
        fn mark_seen_on_mls(&self, _: &str) {}
    }

    type Got = (Vec<Decrypted>, Vec<String>, Vec<String>);

    async fn recover_any(wire: &Wire, store: &Memory, people: &PinnedPeople, groups: Vec<OldGroup>) -> Got {
        let got = Mutex::new((Vec::new(), Vec::new(), Vec::new()));
        recover_as(wire, store, &SEED, people, &AnyChat(people), groups, |f| {
            let mut g = got.lock().unwrap();
            match f {
                Found::Message(m) => g.0.push(m),
                Found::Settled(c) => g.1.push(c),
                Found::Released(c) => g.2.push(c),
                Found::Kept(_) => {}
            }
        })
        .await;
        got.into_inner().unwrap()
    }

    fn both() -> Vec<String> {
        vec!["dm_a".into(), "dm_b".into()]
    }

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../../gryt-core/tests/tsmls_pending_fixture.json")).unwrap()
    }

    fn unhex(s: &str) -> Vec<u8> {
        gryt_core::old_archive::unhex(s).unwrap()
    }

    fn imported(f: &Value) -> Memory {
        let store = Memory::default();
        let mut pins = ServerPins { withdrawn_cleared: true, ..Default::default() };
        pins.save_pin("k1", json!({}), "a.example", None, 1);
        crate::storage::save_pins(&store, &pins);
        let mut old = OldMessages::default();
        old.add_groups(f["archiveKey"].as_str().unwrap(), f["groups"].as_array().unwrap());
        old.keep(&store, &SEED).unwrap();
        store
    }

    fn pinned(scope: &str, member: &str, groups: &[OldGroup], mine: &[u8; 32]) -> Pins {
        let key = groups[0].certificates(scope).into_iter().map(|c| c.person_public_key).find(|k| k != mine).unwrap();
        let pin = PeerPin { thumbprint: "t".into(), dm_public_key: "k".into(), person_public_key: Some(gryt_core::identity::b64url(&key)), first_seen_at: 1, last_seen_at: 1, compared_at: None, dm_proven_at: None, person_proven_at: None };
        Pins::from([(format!("{scope} {member}"), pin)])
    }

    fn people(f: &Value) -> Arc<PinnedPeople> {
        let own_person_key = gryt_core::person_key::derive(&unhex(f["mySeed"].as_str().unwrap()), SCOPE).unwrap().public_key;
        let key: [u8; 32] = unhex(f["archiveKey"].as_str().unwrap()).try_into().unwrap();
        let groups: Vec<OldGroup> = f["groups"].as_array().unwrap().iter().filter_map(|r| gryt_core::old_mls::open_mls_group(&key, &serde_json::from_value(r.clone()).unwrap())).collect();
        Arc::new(PinnedPeople {
            pins: Arc::new(std::sync::Mutex::new(pinned(SCOPE, "u2", &groups, &own_person_key))),
            scope: SCOPE.into(),
            me: "u1".into(),
            own_person_key,
            require_proof: false,
            members: Mutex::new(HashMap::from([("dm_a".into(), vec!["u1".into(), "u2".into()]), ("dm_b".into(), vec!["u2".into(), "u1".into()])])),
            seen: Default::default(),
            save_seen: None,
        })
    }

    fn server(f: &Value, store: &Memory, serve: Serve) -> (Wire, Arc<Mutex<usize>>) {
        let logs = f["logs"].clone();
        let ids: HashMap<String, String> = stashed(store, &SEED, SCOPE).into_iter().map(|g| (g.conversation_id, g.group_id)).collect();
        let calls = Arc::new(Mutex::new(0));
        let counted = calls.clone();
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let n = {
                    let mut calls = counted.lock().unwrap();
                    *calls += 1;
                    *calls
                };
                let c = r.payload["conversationId"].as_str().unwrap().to_string();
                let after = r.payload["after"].as_u64().unwrap();
                let group_id = if serve == Serve::OtherGroup { "ff".to_string() } else { ids[&c].clone() };
                let all = logs[&c].as_array().unwrap();
                let page: Vec<&Value> = all.iter().filter(|e| e["seq"].as_u64().unwrap() > after).take(PAGE as usize).collect();
                let binary: Vec<Vec<u8>> = page.iter().map(|e| unhex(e["data"].as_str().unwrap())).collect();
                let entries: Vec<Value> = page
                    .iter()
                    .enumerate()
                    .map(|(i, e)| {
                        let mut v = (*e).clone();
                        (v["conversationId"], v["groupId"], v["data"]) = (json!(c), json!(group_id), json!({ "_placeholder": true, "num": i }));
                        v
                    })
                    .collect();
                let next = page.last().map_or(after, |e| e["seq"].as_u64().unwrap());
                let more = all.iter().any(|e| e["seq"].as_u64().unwrap() > next);
                let body = match serve {
                    Serve::Refuse(error) => json!({ "ok": false, "error": error, "message": "no", "retryAfterMs": 1 }),
                    Serve::Cut(most) if n > most => json!({ "ok": false, "error": "offline", "message": "no" }),
                    Serve::Broken(which) if which == c => json!({ "ok": false, "error": "offline", "message": "no" }),
                    Serve::Stuck => json!({ "ok": true, "group": { "groupId": group_id }, "entries": entries, "nextCursor": after, "hasMore": true, "gap": false }),
                    _ => json!({ "ok": true, "group": { "groupId": group_id }, "entries": entries, "nextCursor": next, "hasMore": more, "gap": false }),
                };
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary });
            }
        });
        (Wire::new(tx), calls)
    }

    async fn recovered(f: &Value, store: &Memory, serve: Serve) -> (Vec<Decrypted>, Vec<String>) {
        let (wire, _) = server(f, store, serve);
        let (messages, settled, _) = recover_any(&wire, store, &people(f), stashed(store, &SEED, SCOPE)).await;
        (messages, settled)
    }

    #[tokio::test]
    async fn each_stashed_group_gives_its_messages_in_order_and_then_is_settled() {
        let f = fixture();
        let store = imported(&f);
        let (messages, settled) = recovered(&f, &store, Serve::Log).await;
        let want: Vec<(&str, u64, &str, &str)> = f["expected"].as_array().unwrap().iter().map(|e| (e["conversationId"].as_str().unwrap(), e["seq"].as_u64().unwrap(), e["senderId"].as_str().unwrap(), e["plaintext"].as_str().unwrap())).collect();
        let got: Vec<(&str, u64, &str, &str)> = messages.iter().map(|m| (m.conversation_id.as_str(), m.seq, m.sender_server_user_id.as_str(), std::str::from_utf8(&m.plaintext).unwrap())).collect();
        assert_eq!(got, want);
        assert_eq!(settled, ["dm_a", "dm_b"]);
    }

    #[tokio::test]
    async fn offline_keeps_everything_for_next_time_and_a_replaced_group_is_settled_empty() {
        let f = fixture();
        let store = imported(&f);
        assert_eq!(recovered(&f, &store, Serve::Refuse("offline")).await, (vec![], vec![]));
        assert_eq!(recovered(&f, &store, Serve::Refuse("rate_limited")).await, (vec![], vec![]));
        assert_eq!(recovered(&f, &store, Serve::Refuse("internal")).await, (vec![], vec![]));
        assert_eq!(recovered(&f, &store, Serve::Stuck).await, (vec![], vec![]), "a log that doesn't move isn't read as the whole log");
        assert_eq!(recovered(&f, &imported(&f), Serve::Refuse("not_found")).await, (vec![], both()));
        assert_eq!(recovered(&f, &imported(&f), Serve::OtherGroup).await, (vec![], both()));
    }

    #[tokio::test]
    async fn a_log_too_long_for_one_connect_carries_on_next_time_and_the_short_one_after_it_is_read_too() {
        let mut f = fixture();
        let last = f["logs"]["dm_a"].as_array().unwrap().last().unwrap().clone();
        let filler: Vec<Value> = (1..=2100u64).map(|i| {
            let mut e = last.clone();
            (e["seq"], e["kind"], e["data"]) = (json!(last["seq"].as_u64().unwrap() + i), json!("application"), json!("00"));
            e
        }).collect();
        f["logs"]["dm_a"].as_array_mut().unwrap().extend(filler);
        let store = imported(&f);
        let (wire, _) = server(&f, &store, Serve::Cut(150));
        let first = recover_any(&wire, &store, &people(&f), stashed(&store, &SEED, SCOPE)).await;
        assert_eq!((first.0.len(), first.1.len()), (0, 0), "cut off in the middle of the long one");
        let (wire, calls) = server(&f, &store, Serve::Log);
        let (messages, settled, released) = recover_any(&wire, &store, &people(&f), stashed(&store, &SEED, SCOPE)).await;
        assert_eq!((settled, released), (both(), vec![]));
        assert_eq!(messages.len(), f["expected"].as_array().unwrap().len());
        assert!(*calls.lock().unwrap() < 100, "the second pass carries on from the pages the first one kept");
    }

    #[tokio::test]
    async fn a_friend_nobody_is_pinned_to_keeps_the_group_for_next_time() {
        let f = fixture();
        let store = imported(&f);
        let (wire, calls) = server(&f, &store, Serve::Log);
        let people = people(&f);
        people.pins.lock().unwrap().clear();
        assert_eq!(recover_any(&wire, &store, &people, stashed(&store, &SEED, SCOPE)).await, (vec![], vec![], vec![]), "held, since a pin may still come");
        assert!(*calls.lock().unwrap() > 0, "its log is kept meanwhile");
    }

    #[tokio::test]
    async fn a_friend_pinned_to_another_key_holds_back_the_whole_group() {
        let f = fixture();
        let store = imported(&f);
        let (wire, _) = server(&f, &store, Serve::Log);
        let people = people(&f);
        for pin in people.pins.lock().unwrap().values_mut() {
            pin.person_public_key = Some(gryt_core::identity::b64url(&[7; 32]));
        }
        assert_eq!(recover_any(&wire, &store, &people, stashed(&store, &SEED, SCOPE)).await, (vec![], vec![], vec![]), "not even your own desktop's message");
    }

    #[tokio::test]
    async fn a_group_dm_is_released_and_one_whose_members_are_not_known_yet_is_held() {
        let f = fixture();
        let store = imported(&f);
        let (wire, calls) = server(&f, &store, Serve::Log);
        let people = people(&f);
        people.members.lock().unwrap().insert("dm_a".into(), vec!["u1".into(), "u2".into(), "u3".into()]);
        people.members.lock().unwrap().remove("dm_b");
        assert_eq!(recover_any(&wire, &store, &people, stashed(&store, &SEED, SCOPE)).await, (vec![], vec![], vec!["dm_a".into()]));
        assert!(*calls.lock().unwrap() > 0, "dm_b's log is kept meanwhile");
        people.members.lock().unwrap().insert("dm_b".into(), vec!["u2".into(), "u1".into()]);
        let (wire, _) = server(&f, &store, Serve::Refuse("offline"));
        let (messages, settled, _) = recover_any(&wire, &store, &people, stashed(&store, &SEED, SCOPE)).await;
        assert_eq!(settled, Vec::<String>::new(), "offline holds dm_b");
        assert!(messages.is_empty());
    }

    #[tokio::test]
    async fn a_group_whose_log_will_not_come_holds_only_itself() {
        let f = fixture();
        let store = imported(&f);
        let (messages, settled) = recovered(&f, &store, Serve::Broken("dm_a")).await;
        assert_eq!(settled, ["dm_b"]);
        assert!(!messages.is_empty() && messages.iter().all(|m| m.conversation_id == "dm_b"));
    }

    #[tokio::test]
    async fn pages_kept_before_the_group_went_are_still_read() {
        let f = fixture();
        let store = imported(&f);
        let groups = stashed(&store, &SEED, SCOPE);
        let cursor = groups.iter().find(|g| g.conversation_id == "dm_a").unwrap().cursor;
        let (wire, _) = server(&f, &store, Serve::Stuck);
        assert_eq!(recover_any(&wire, &store, &people(&f), groups).await, (vec![], vec![], vec![]));
        let first_page = f["logs"]["dm_a"].as_array().unwrap().iter().map(|e| e["seq"].as_u64().unwrap()).filter(|s| *s > cursor).take(PAGE as usize).last().unwrap();
        let (wire, _) = server(&f, &store, Serve::Refuse("not_found"));
        let (messages, settled, _) = recover_any(&wire, &store, &people(&f), stashed(&store, &SEED, SCOPE)).await;
        let want: Vec<u64> = f["expected"].as_array().unwrap().iter().filter(|e| e["conversationId"] == "dm_a" && e["seq"].as_u64().unwrap() <= first_page).map(|e| e["seq"].as_u64().unwrap()).collect();
        assert!(!want.is_empty());
        assert_eq!(messages.iter().filter(|m| m.conversation_id == "dm_a").map(|m| m.seq).collect::<Vec<_>>(), want);
        assert_eq!(settled, both());
    }

    #[test]
    fn settling_drops_one_group_then_the_whole_stash_and_an_old_stash_is_dropped_unread() {
        let f = fixture();
        let store = imported(&f);
        assert_eq!(stashed(&store, &SEED, SCOPE).len(), 2);
        assert!(stashed(&store, &SEED, "a.example").is_empty(), "filed under the server's key, as the archive is");
        settle(&store, &SEED, SCOPE, "dm_a").unwrap();
        assert_eq!(stashed(&store, &SEED, SCOPE).iter().map(|g| g.conversation_id.as_str()).collect::<Vec<_>>(), ["dm_b"]);
        settle(&store, &SEED, SCOPE, "dm_b").unwrap();
        assert!(store.get(&key(SCOPE, "old_groups")).unwrap().is_none());
        let groups = stashed(&imported(&f), &SEED, SCOPE);
        store.put(&key(SCOPE, "old_groups"), &seal_as(OLD_GROUPS, &SEED, SCOPE, &encode_stash(now_ms() - KEEP_MS - 1, &groups))).unwrap();
        assert!(stashed(&store, &SEED, SCOPE).is_empty());
        assert!(store.get(&key(SCOPE, "old_groups")).unwrap().is_none());
        store.put(&key(SCOPE, "old_groups"), b"damaged").unwrap();
        assert!(stashed(&store, &SEED, SCOPE).is_empty());
        assert!(store.get(&key(SCOPE, "old_groups")).unwrap().is_none());
    }

    fn between() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/old_app_between.json")).unwrap()
    }

    #[tokio::test]
    async fn the_real_old_apps_group_row_reads_the_message_that_came_after_it_closed() {
        let f = between();
        let (host, scope, me, peer, conversation) = (f["host"].as_str().unwrap(), f["server_scope"].as_str().unwrap(), f["me"].as_str().unwrap(), f["peer"].as_str().unwrap(), f["conversation_id"].as_str().unwrap());
        let seed: [u8; 32] = unhex(f["identity_seed"].as_str().unwrap()).try_into().unwrap();
        let store = Memory::default();
        let mut pins = ServerPins { withdrawn_cleared: true, ..Default::default() };
        pins.save_pin(scope.strip_prefix("srv:").unwrap(), json!({}), host, None, 1);
        crate::storage::save_pins(&store, &pins);
        let rows: Vec<Value> = f["mls"].as_array().unwrap().iter().map(|r| json!([r["scope"], r["id"], r["iv"], r["ct"]])).collect();
        let mut old = OldMessages::default();
        let devices: Vec<Value> = f["mls"].as_array().unwrap().iter().filter(|r| r["kind"] == "device").map(|r| json!([r["scope"], r["iv"], r["ct"]])).collect();
        old.add_groups(f["archive_key"].as_str().unwrap(), &rows);
        old.add_devices(f["archive_key"].as_str().unwrap(), &devices);
        old.keep(&store, &seed).unwrap();
        assert_eq!(old_devices(&store, scope).len(), 1, "the old phone, to take off the server once its groups are read");
        let groups = stashed(&store, &seed, scope);
        assert_eq!((groups.len(), groups[0].conversation_id.as_str(), groups[0].cursor), (1, conversation, 302));

        let log = f["mls_log"].clone();
        let (tx, mut rx) = unbounded_channel::<gryt_core::transport::Request>();
        tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let after = r.payload["after"].as_u64().unwrap();
                let page: Vec<&Value> = log.as_array().unwrap().iter().filter(|e| e["seq"].as_u64().unwrap() > after).take(PAGE as usize).collect();
                let binary: Vec<Vec<u8>> = page.iter().map(|e| unhex(e["data"].as_str().unwrap())).collect();
                let entries: Vec<Value> = page
                    .iter()
                    .enumerate()
                    .map(|(i, e)| json!({ "conversationId": r.payload["conversationId"], "groupId": e["group_id"], "seq": e["seq"], "kind": e["kind"], "epoch": e["epoch"], "senderServerUserId": e["sender_server_user_id"], "senderDeviceId": e["sender_device_id"], "data": { "_placeholder": true, "num": i }, "createdAt": e["created_at"] }))
                    .collect();
                let next = page.last().map_or(after, |e| e["seq"].as_u64().unwrap());
                let body = json!({ "ok": true, "group": { "groupId": log[0]["group_id"] }, "entries": entries, "nextCursor": next, "hasMore": false, "gap": false });
                let _ = r.reply.send(gryt_core::transport::Reply { data: vec![body], binary });
            }
        });
        let own_person_key = gryt_core::person_key::derive(&unhex(f["identity_seed"].as_str().unwrap()), scope).unwrap().public_key;
        let people = Arc::new(PinnedPeople {
            pins: Arc::new(std::sync::Mutex::new(pinned(scope, peer, &groups, &own_person_key))),
            scope: scope.into(),
            me: me.into(),
            own_person_key,
            require_proof: false,
            members: Mutex::new(HashMap::from([(conversation.to_string(), vec![me.to_string(), peer.to_string()])])),
            seen: Default::default(),
            save_seen: None,
        });
        let got = Mutex::new(Vec::new());
        recover_as(&Wire::new(tx), &store, &seed, &people, &*people, groups, |f| got.lock().unwrap().push(f)).await;
        let got = got.into_inner().unwrap();
        let [Found::Message(m), Found::Settled(c)] = &got[..] else { panic!("one message, then settled") };
        assert_eq!((m.seq, m.sender_server_user_id.as_str(), c.as_str()), (303, peer, conversation));
        let Read::Content(Content::Message { text, .. }) = read(&m.plaintext) else { panic!("a message") };
        assert_eq!(text, f["expected"]["text"].as_str().unwrap());
        assert_eq!(m.created_at, f["mls_log"][10]["created_at"].as_str().unwrap());
    }
}
