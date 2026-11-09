//! `signed_out_fixtures.jsonl` is what the client's own `signedOut.ts` writes and
//! answers over a `localStorage` stand-in, for 21 stored values and 19 hosts,
//! with `toISOString` pinned. The `iso` rows are the real `toISOString`.

use gryt_core::js::iso_string;
use gryt_core::signed_out::{clear_signed_out, is_signed_out, mark_signed_out};
use serde_json::Value;

const NOW: &str = "2026-11-09T22:30:00.000Z";

#[test]
fn signed_out_matches_gryt() {
    let mut counts = [0; 4];
    for line in include_str!("signed_out_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let (stored, host) = (f["stored"].as_str(), f["host"].as_str().unwrap_or(""));
        match f["kind"].as_str().unwrap() {
            "iso" => {
                assert_eq!(iso_string(f["ms"].as_i64().unwrap()), f["out"].as_str().unwrap(), "{line}");
                counts[0] += 1;
            }
            "mark" => {
                assert_eq!(mark_signed_out(stored, host, NOW).as_deref(), f["out"].as_str(), "{line}");
                counts[1] += 1;
            }
            "is" => {
                assert_eq!(is_signed_out(stored, host), f["out"].as_bool().unwrap(), "{line}");
                counts[2] += 1;
            }
            "clear" => {
                assert_eq!(clear_signed_out(stored, host).as_deref(), f["out"].as_str(), "{line}");
                counts[3] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [16, 399, 399, 399]);
}
