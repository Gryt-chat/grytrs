//! `reactions_fixtures.json` is what the client's own `recentReactions.ts` does
//! in Gryt's dev Electron, over CDP with `Date.now` pinned: 120 runs of records
//! and reads, starting from nothing, the older string list, or broken storage.

use gryt_core::recent_reactions::{frequent_reactions, record_reaction, recent_reactions, storage_key};
use serde_json::Value;

#[test]
fn reactions_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("reactions_fixtures.json")).unwrap();
    for (n, c) in f.as_array().unwrap().iter().enumerate() {
        let host = c["host"].as_str();
        assert!(storage_key(host).starts_with("gryt:recentReactions"));
        let mut raw: Option<String> = c["start"].as_str().map(str::to_string);
        for (i, s) in c["steps"].as_array().unwrap().iter().enumerate() {
            let now = s["now"].as_f64().unwrap();
            match s["op"].as_str().unwrap() {
                "record" => {
                    let stored = record_reaction(raw.as_deref(), s["src"].as_str().unwrap(), now);
                    assert_eq!(stored, s["stored"].as_str().unwrap(), "case {n} step {i}");
                    raw = Some(stored);
                }
                op => {
                    let count = s["count"].as_u64().unwrap() as usize;
                    let got = if op == "recent" { recent_reactions(raw.as_deref(), now, count) } else { frequent_reactions(raw.as_deref(), now, count) };
                    let want: Vec<String> = serde_json::from_value(s["out"].clone()).unwrap();
                    assert_eq!(got, want, "case {n} step {i} {op}");
                }
            }
        }
    }
    assert_eq!(storage_key(None), "gryt:recentReactions");
    assert_eq!(storage_key(Some("")), "gryt:recentReactions");
    assert_eq!(storage_key(Some("a.b")), "gryt:recentReactions:a.b");
}
