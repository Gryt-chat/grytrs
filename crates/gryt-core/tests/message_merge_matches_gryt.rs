//! `message_merge_fixtures.jsonl` is what the client's own `mergeMessages`
//! gives for 60 seeded pairs of held and incoming messages, with repeated ids,
//! edits, pending messages, deleted ids and timestamps that don't read.

use gryt_core::message_merge::merge_messages;
use gryt_core::protocol::Message;
use serde_json::Value;
use std::collections::HashSet;

#[test]
fn merge_matches_gryt() {
    let mut checked = 0;
    for line in include_str!("message_merge_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        // The port has no pending flag on a message, so it's kept beside them, keyed by text.
        let mut pending: HashSet<String> = HashSet::new();
        let list = |v: &Value, pending: &mut HashSet<String>| -> Vec<Message> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|m| {
                    if m["pending"] == true {
                        pending.insert(m["text"].as_str().unwrap().to_string());
                    }
                    serde_json::from_value(m.clone()).unwrap()
                })
                .collect()
        };
        let held = list(&f["held"], &mut pending);
        let incoming = list(&f["incoming"], &mut pending);
        let deleted: HashSet<String> = f["deleted"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let got = merge_messages(&held, &incoming, &deleted, &|m| m.text.as_deref().is_some_and(|t| pending.contains(t)));
        let got: Vec<(String, String)> = got.into_iter().map(|m| (m.message_id, m.text.unwrap_or_default())).collect();
        let want: Vec<(String, String)> =
            f["out"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_str().unwrap().to_string())).collect();
        assert_eq!(got, want, "{line}");
        checked += 1;
    }
    assert_eq!(checked, 60);
}
