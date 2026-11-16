//! `sender_merge_fixtures.jsonl` is what the client's own `mergeSenders` and
//! `useChat`'s `chat:purge_user` handler give for 40 seeded message lists.
//! The purge half is the handler's body as written, wrapped to run on its own.

use gryt_core::protocol::Message;
use gryt_core::sender_merge::{merge_senders, purge_user};
use serde_json::{json, Value};

fn shape(m: &Message) -> Value {
    json!([
        m.message_id,
        m.sender_id,
        m.reactions.as_ref().map(|rs| rs.iter().map(|r| json!([r.src, r.amount, r.users])).collect::<Vec<_>>())
    ])
}

#[test]
fn sender_merge_matches_gryt() {
    let mut checked = 0;
    for line in include_str!("sender_merge_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let list: Vec<Message> = serde_json::from_value(f["list"].clone()).unwrap();
        let (from, to) = (f["from"].as_str().unwrap(), f["to"].as_str().unwrap());

        let mut merged = list.clone();
        merge_senders(&mut merged, from, to);
        assert_eq!(Value::Array(merged.iter().map(shape).collect()), f["merged"], "merge {from} into {to}: {line}");

        let mut purged = list;
        purge_user(&mut purged, from);
        assert_eq!(Value::Array(purged.iter().map(shape).collect()), f["purged"], "purge {from}: {line}");
        checked += 1;
    }
    assert_eq!(checked, 40);
}
