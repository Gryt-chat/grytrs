use std::collections::HashMap;

use gryt_core::mls_driver::MlsPins;
use gryt_core::old_mls::{decode_stash, encode_stash, open_mls_group, read_pending, Entry, OldGroup, Opened, Who};
use serde_json::Value;
use sha2::{Digest, Sha256};

// Written by scripts/tsmls-pending-fixture.mjs against ts-mls 1.6.4-gryt.1, as the released phone app left its rows.
fn fixture() -> Value {
    serde_json::from_str(include_str!("tsmls_pending_fixture.json")).unwrap()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn key(f: &Value) -> [u8; 32] {
    unhex(f["archiveKey"].as_str().unwrap()).try_into().unwrap()
}

fn row(f: &Value, i: usize) -> [String; 4] {
    serde_json::from_value(f["groups"][i].clone()).unwrap()
}

fn group(f: &Value, i: usize) -> OldGroup {
    open_mls_group(&key(f), &row(f, i)).unwrap()
}

fn entries(f: &Value, conversation: &str) -> Vec<Entry> {
    f["logs"][conversation]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| Entry {
            seq: e["seq"].as_u64().unwrap(),
            kind: e["kind"].as_str().unwrap().into(),
            epoch: e["epoch"].as_u64().unwrap(),
            sender_server_user_id: e["senderServerUserId"].as_str().unwrap().into(),
            sender_device_id: e["senderDeviceId"].as_str().unwrap().into(),
            data: unhex(e["data"].as_str().unwrap()),
            created_at: e["createdAt"].as_str().unwrap().into(),
        })
        .collect()
}

fn my_person_key(f: &Value) -> [u8; 32] {
    gryt_core::person_key::derive(&unhex(f["mySeed"].as_str().unwrap()), f["scope"].as_str().unwrap()).unwrap().public_key
}

struct Pinned(HashMap<[u8; 32], String>);

impl MlsPins for Pinned {
    fn person_of(&self, _: &str, key: &[u8; 32]) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn seen_on_mls(&self, _: &str) -> bool {
        false
    }

    fn mark_seen_on_mls(&self, _: &str) {}
}

fn pins(f: &Value) -> Pinned {
    let friend = gryt_core::person_key::derive(&Sha256::digest(b"gryt-tsmls-pending-friend"), f["scope"].as_str().unwrap()).unwrap().public_key;
    Pinned(HashMap::from([(my_person_key(f), "u1".to_string()), (friend, "u2".to_string())]))
}

fn read(f: &Value, i: usize, log: &[Entry]) -> Vec<Opened> {
    read_with(f, &group(f, i), log)
}

fn expected(f: &Value, conversation: &str) -> Vec<(u64, String, String, String)> {
    f["expected"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["conversationId"] == conversation)
        .map(|e| (e["seq"].as_u64().unwrap(), e["senderId"].as_str().unwrap().into(), e["senderDeviceId"].as_str().unwrap().into(), e["plaintext"].as_str().unwrap().into()))
        .collect()
}

fn got(opened: &[Opened]) -> Vec<(u64, String, String, String)> {
    opened.iter().map(|o| (o.seq, o.sender_id.clone(), o.sender_device_id.clone(), String::from_utf8(o.plaintext.clone()).unwrap())).collect()
}

#[test]
fn the_messages_after_the_cursor_open_with_the_right_sender_and_the_commit_stops_nothing_in_its_epoch() {
    let f = fixture();
    let log = entries(&f, "dm_a");
    let opened = read(&f, 0, &log);
    assert_eq!(got(&opened), expected(&f, "dm_a"));
    assert_eq!(opened[1].sender_id, "u1", "the desktop's message is yours");
    assert_eq!(opened[0].created_at, f["logs"]["dm_a"][2]["createdAt"].as_str().unwrap());
    let after_commit = f["afterCommitSeq"].as_u64().unwrap();
    assert!(opened.iter().all(|o| o.seq != after_commit), "a message in the epoch after a commit can't be read");
}

#[test]
fn a_commit_the_phone_sent_and_never_heard_back_about_opens_its_epoch() {
    let f = fixture();
    let log = entries(&f, "dm_b");
    assert_eq!(got(&read(&f, 1, &log)), expected(&f, "dm_b"));
    let without_the_commit: Vec<Entry> = entries(&f, "dm_b").into_iter().filter(|e| e.kind != "commit").collect();
    assert!(read(&f, 1, &without_the_commit).is_empty());
}

#[test]
fn the_group_row_opens_only_with_its_own_key_scope_and_id() {
    let f = fixture();
    let g = group(&f, 0);
    assert_eq!((g.conversation_id.as_str(), g.cursor), ("dm_a", 2));
    let mut moved = row(&f, 0);
    moved[1] = "dm_b".into();
    assert!(open_mls_group(&key(&f), &moved).is_none());
    let mut other_host = row(&f, 0);
    other_host[0] = "b.example".into();
    assert!(open_mls_group(&key(&f), &other_host).is_none());
    assert!(open_mls_group(&[9; 32], &row(&f, 0)).is_none());
    let (at, again) = decode_stash(&encode_stash(5, &[g, group(&f, 1)])).unwrap();
    assert_eq!((at, again.len()), (5, 2));
    assert_eq!(got(&read_with(&f, &again[0], &entries(&f, "dm_a"))), expected(&f, "dm_a"));
    assert_eq!(got(&read_with(&f, &again[1], &entries(&f, "dm_b"))), expected(&f, "dm_b"));
}

fn read_with(f: &Value, g: &OldGroup, log: &[Entry]) -> Vec<Opened> {
    let pins = pins(f);
    let who = Who { scope: f["scope"].as_str().unwrap(), my_person_key: my_person_key(f), pins: &pins };
    read_pending(g, &who, log).opened
}

#[test]
fn a_changed_byte_anywhere_in_a_message_skips_only_that_message() {
    let f = fixture();
    let clean = entries(&f, "dm_a");
    let want = expected(&f, "dm_a");
    let target = clean.iter().position(|e| e.seq == want[0].0).unwrap();
    let len = clean[target].data.len();
    for at in [6, 20, len / 2, len - 40, len - 1] {
        let mut log = entries(&f, "dm_a");
        log[target].data[at] ^= 0x01;
        let opened = got(&read(&f, 0, &log));
        assert!(opened.iter().all(|o| o.0 != want[0].0), "byte {at}");
        assert_eq!(opened.len(), want.len() - 1, "byte {at}");
    }
}

#[test]
fn a_message_the_server_puts_under_another_sender_device_or_epoch_is_skipped() {
    let f = fixture();
    let want = expected(&f, "dm_a");
    let first = want[0].0;
    let changed = |edit: &dyn Fn(&mut Entry)| {
        let mut log = entries(&f, "dm_a");
        log.iter_mut().filter(|e| e.seq == first).for_each(edit);
        got(&read(&f, 0, &log)).into_iter().map(|o| o.0).collect::<Vec<_>>()
    };
    assert!(!changed(&|e| e.sender_server_user_id = "u1".into()).contains(&first));
    assert!(!changed(&|e| e.sender_server_user_id = "u3".into()).contains(&first));
    let desktop = f["devices"]["desktop"].as_str().unwrap().to_string();
    assert!(!changed(&|e| e.sender_device_id = desktop.clone()).contains(&first));
    assert!(!changed(&|e| e.epoch += 1).contains(&first));
    assert_eq!(changed(&|e| e.kind = "commit".into()).len(), want.len() - 1);
}

#[test]
fn a_replay_or_an_entry_at_or_before_the_cursor_gives_nothing_new() {
    let f = fixture();
    let mut log = entries(&f, "dm_a");
    let first = log.iter().find(|e| e.seq == expected(&f, "dm_a")[0].0).unwrap();
    let replay = Entry { seq: 99, ..first.clone() };
    log.push(replay);
    assert_eq!(got(&read(&f, 0, &log)), expected(&f, "dm_a"));
    let early: Vec<Entry> = entries(&f, "dm_a").into_iter().filter(|e| e.seq <= 2).collect();
    assert!(read(&f, 0, &early).is_empty());
}

#[test]
fn someone_elses_seed_reads_the_senders_the_other_way_round_and_gets_refused() {
    let f = fixture();
    let pins = pins(&f);
    let who = Who { scope: f["scope"].as_str().unwrap(), my_person_key: [7; 32], pins: &pins };
    assert!(read_pending(&group(&f, 0), &who, &entries(&f, "dm_a")).opened.is_empty(), "two other people in a DM tree");
    let who = Who { scope: "srv:elsewhere", my_person_key: my_person_key(&f), pins: &pins };
    assert!(read_pending(&group(&f, 0), &who, &entries(&f, "dm_a")).opened.is_empty());
}
