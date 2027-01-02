use std::time::Duration;

use gryt_core::member_keys::PinnedPeople;
use gryt_core::mls_driver::{Answer, Decrypted, LogEntry, MlsPins, Refusal, Wire};
use gryt_core::mls_store::{open_as, seal_as};
use gryt_core::old_mls::{decode_stash, encode_stash, read_pending, Entry, OldGroup, Who, Zeroizing};
use serde_json::json;

use crate::mls_dm::{key, now_ms};
use crate::storage::Storage;

pub const OLD_GROUPS: &str = "gryt-rs-mls-old-groups-v1";
const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const PAGE: u64 = 10;
const MOST_PAGES: usize = 200;
const BETWEEN_PAGES: Duration = Duration::from_millis(300);
const RATE_LIMIT_TRIES: usize = 3;
const RATE_LIMIT_MAX_WAIT: Duration = Duration::from_secs(5);
const WITHIN: Duration = Duration::from_secs(60);

pub enum Found {
    Message(Decrypted),
    Settled(String),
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
            Vec::new()
        }
    }
}

pub fn settle(store: &dyn Storage, seed: &[u8; 32], scope: &str, conversation_id: &str) -> Result<(), String> {
    let Some(sealed) = store.get(&key(scope, "old_groups"))? else { return Ok(()) };
    let Some((at, groups)) = open_as(OLD_GROUPS, seed, scope, &sealed).ok().map(Zeroizing::new).and_then(|p| decode_stash(&p)) else {
        return store.delete(&key(scope, "old_groups"));
    };
    let left: Vec<OldGroup> = groups.into_iter().filter(|g| g.conversation_id != conversation_id).collect();
    if left.is_empty() {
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

enum Fetched {
    Entries(Vec<Entry>),
    Gone,
    Later,
}

async fn call(wire: &Wire, payload: serde_json::Value) -> Result<Answer, Refusal> {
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

async fn fetch(wire: &Wire, g: &OldGroup) -> Fetched {
    let mut entries = Vec::new();
    let mut after = g.cursor;
    for page in 0..MOST_PAGES {
        if page > 0 {
            tokio::time::sleep(BETWEEN_PAGES).await;
        }
        let a = match call(wire, json!({ "conversationId": g.conversation_id, "after": after, "limit": PAGE })).await {
            Ok(a) => a,
            Err(r) if r.error == "not_found" || r.error == "not_supported" => return Fetched::Gone,
            Err(_) => return Fetched::Later,
        };
        if a.body["group"]["groupId"].as_str().map(str::to_ascii_lowercase).as_deref() != Some(g.group_id.as_str()) {
            return Fetched::Gone;
        }
        for v in a.body["entries"].as_array().into_iter().flatten() {
            let Some(e) = LogEntry::read(v, &a.binary).filter(|e| e.conversation_id == g.conversation_id && e.group_id.eq_ignore_ascii_case(&g.group_id)) else { continue };
            entries.push(Entry { seq: e.seq, kind: e.kind, epoch: e.epoch, sender_server_user_id: e.sender_server_user_id, sender_device_id: e.sender_device_id, data: e.data, created_at: e.created_at });
        }
        let next = a.body["nextCursor"].as_u64().unwrap_or(after);
        if a.body["hasMore"] != true {
            return Fetched::Entries(entries);
        }
        if next <= after {
            return Fetched::Later;
        }
        after = next;
    }
    Fetched::Later
}

fn peer_pinned(people: &PinnedPeople, peer: &str) -> bool {
    let pins = people.pins.lock().unwrap_or_else(|e| e.into_inner());
    gryt_core::peer_pins::get(&pins, &people.scope, peer).is_some_and(|p| p.person_public_key.is_some())
}

// trap: mls:group:replace deletes the old group's log, so this has to finish before the driver starts.
pub async fn recover(wire: &Wire, people: &PinnedPeople, groups: Vec<OldGroup>) -> (Vec<Found>, bool) {
    recover_as(wire, people, people, groups).await
}

async fn recover_as(wire: &Wire, people: &PinnedPeople, pins: &dyn MlsPins, groups: Vec<OldGroup>) -> (Vec<Found>, bool) {
    let mut found = Vec::new();
    let mut finished = true;
    let work = async {
        for g in groups {
            let members = people.members.lock().unwrap().get(&g.conversation_id).cloned().unwrap_or_default();
            let others: Vec<&String> = members.iter().filter(|m| **m != people.me).collect();
            if others.len() != 1 || !peer_pinned(people, others[0]) {
                finished = false;
                continue;
            }
            let entries = match fetch(wire, &g).await {
                Fetched::Later => {
                    finished = false;
                    return;
                }
                Fetched::Gone => Vec::new(),
                Fetched::Entries(e) => e,
            };
            let who = Who { scope: &people.scope, my_person_key: people.own_person_key, pins };
            let read = read_pending(&g, &who, &entries);
            if read.unattributed > 0 {
                finished = false;
                continue;
            }
            for o in read.opened {
                found.push(Found::Message(Decrypted { conversation_id: g.conversation_id.clone(), seq: o.seq, epoch: o.epoch, sender_server_user_id: o.sender_id, sender_device_id: o.sender_device_id, plaintext: o.plaintext, created_at: o.created_at }));
            }
            found.push(Found::Settled(g.conversation_id.clone()));
        }
    };
    let timed_out = tokio::time::timeout(WITHIN, work).await.is_err();
    (found, finished && !timed_out)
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

    async fn recover_any(wire: &Wire, people: &PinnedPeople, groups: Vec<OldGroup>) -> (Vec<Decrypted>, Vec<String>, bool) {
        let (found, finished) = recover_as(wire, people, &AnyChat(people), groups).await;
        let (mut messages, mut settled) = (Vec::new(), Vec::new());
        for f in found {
            match f {
                Found::Message(m) => messages.push(m),
                Found::Settled(c) => settled.push(c),
            }
        }
        (messages, settled, finished)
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
                *counted.lock().unwrap() += 1;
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
        let (messages, settled, _) = recover_any(&wire, &people(f), stashed(store, &SEED, SCOPE)).await;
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
        assert_eq!(recovered(&f, &store, Serve::Refuse("not_found")).await, (vec![], vec!["dm_a".into(), "dm_b".into()]));
        assert_eq!(recovered(&f, &store, Serve::OtherGroup).await, (vec![], vec!["dm_a".into(), "dm_b".into()]));
    }

    #[tokio::test]
    async fn a_friend_nobody_is_pinned_to_keeps_the_group_for_next_time() {
        let f = fixture();
        let store = imported(&f);
        let (wire, calls) = server(&f, &store, Serve::Log);
        let people = people(&f);
        people.pins.lock().unwrap().clear();
        assert_eq!(recover_any(&wire, &people, stashed(&store, &SEED, SCOPE)).await, (vec![], vec![], false));
        assert_eq!(*calls.lock().unwrap(), 0);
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
        assert_eq!(recover_any(&wire, &people, stashed(&store, &SEED, SCOPE)).await, (vec![], vec![], false), "not even your own desktop's message");
    }

    #[tokio::test]
    async fn a_conversation_without_exactly_one_other_member_is_left_for_later() {
        let f = fixture();
        let store = imported(&f);
        let (wire, calls) = server(&f, &store, Serve::Log);
        let people = people(&f);
        people.members.lock().unwrap().insert("dm_a".into(), vec!["u1".into(), "u2".into(), "u3".into()]);
        people.members.lock().unwrap().remove("dm_b");
        assert_eq!(recover_any(&wire, &people, stashed(&store, &SEED, SCOPE)).await, (vec![], vec![], false));
        assert_eq!(*calls.lock().unwrap(), 0);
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
        let (got, finished) = recover(&Wire::new(tx), &people, groups).await;
        assert!(finished);
        let [Found::Message(m), Found::Settled(c)] = &got[..] else { panic!("one message, then settled") };
        assert_eq!((m.seq, m.sender_server_user_id.as_str(), c.as_str()), (303, peer, conversation));
        let Read::Content(Content::Message { text, .. }) = read(&m.plaintext) else { panic!("a message") };
        assert_eq!(text, f["expected"]["text"].as_str().unwrap());
        assert_eq!(m.created_at, f["mls_log"][10]["created_at"].as_str().unwrap());
    }
}
