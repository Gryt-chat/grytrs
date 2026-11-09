//! `challenge_host_fixtures.jsonl` is what the client's own `challengeHost.ts`
//! gives for 36 hosts, normalised alone and matched in every pair.

use gryt_core::challenge_host::{challenge_host_matches, normalize_host_for_comparison};
use serde_json::Value;

#[test]
fn challenge_host_matches_gryt() {
    let mut counts = [0; 2];
    for line in include_str!("challenge_host_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let s = |k: &str| f[k].as_str().unwrap().to_string();
        match f["kind"].as_str().unwrap() {
            "normalize" => {
                assert_eq!(normalize_host_for_comparison(&s("h")), s("out"), "{line}");
                counts[0] += 1;
            }
            "match" => {
                assert_eq!(challenge_host_matches(&s("a"), &s("b")), f["out"].as_bool().unwrap(), "{line}");
                counts[1] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [36, 1296]);
}
