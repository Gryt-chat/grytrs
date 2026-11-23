//! Messages sealed here, one JSON line per recipient, for `scripts/crypto-fixtures.ts`
//! to open with `@gryt/crypto`:
//!   cargo run -q -p gryt-core --example sealed_messages > /tmp/rust.jsonl

use std::collections::BTreeMap;

use gryt_core::sealed_message::{self, Recipient};
use gryt_core::seed;
use sha2::{Digest, Sha256};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let people: Vec<_> = (0..3u8).map(|i| seed::dm_key_pair(&<[u8; 32]>::from(Sha256::digest([i, 42])), "srv:abc123").unwrap()).collect();
    let members = ["1001", "1002", "u-æøå"];
    let recipients: Vec<Recipient> = members.iter().zip(&people).map(|(m, k)| Recipient { member_id: (*m).into(), public_key: k.public_key }).collect();
    let file = serde_json::json!({ "id": "att-1", "key": "a2V5", "iv": "aXY", "name": "cat.png", "size": 7 });
    for (i, text) in ["hello from Rust", "", "æøå 🦉\nline two"].iter().enumerate() {
        let conversation = format!("dm-rust-{i}");
        let attachments: BTreeMap<String, serde_json::Value> = if i == 2 { [("att-1".to_string(), file.clone())].into() } else { BTreeMap::new() };
        let sealed = serde_json::to_string(&sealed_message::seal(text, &conversation, &people[0], &recipients, &attachments).unwrap()).unwrap();
        for (member, keys) in members.iter().zip(&people) {
            assert_eq!(sealed_message::open(&sealed, &conversation, member, keys).unwrap().unwrap().text, *text);
            let row = serde_json::json!({
                "sealed": sealed, "conversation": conversation, "member": member,
                "keys": { "private": hex(&keys.private_key), "public": hex(&keys.public_key) },
                "text": text, "attachments": attachments,
            });
            println!("{row}");
        }
    }
}
