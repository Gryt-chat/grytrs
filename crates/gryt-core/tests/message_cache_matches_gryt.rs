//! `message_cache_fixtures.jsonl` is what the client's own `shouldFetchHistory`
//! answers across ids, connections, cached or not, and fetch and backoff times,
//! including zero and NaN, with `Date.now` pinned.

use gryt_core::message_cache::{should_fetch_history, Meta};
use serde_json::Value;

fn time(v: &Value) -> Option<f64> {
    match v {
        Value::Null => None,
        Value::String(s) if s == "NaN" => Some(f64::NAN),
        v => v.as_f64(),
    }
}

#[test]
fn should_fetch_matches_gryt() {
    let mut checked = 0;
    for line in include_str!("message_cache_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let meta = f["meta"].as_object().map(|m| Meta { last_fetched_at_ms: time(&m["f"]), rate_limited_until_ms: time(&m["l"]) });
        let got = should_fetch_history(
            f["id"].as_str().unwrap(),
            f["connected"].as_bool().unwrap(),
            f["has"].as_bool().unwrap(),
            meta.as_ref(),
            f["now"].as_f64().unwrap(),
        );
        assert_eq!(got, f["out"].as_bool().unwrap(), "{line}");
        checked += 1;
    }
    assert_eq!(checked, 464);
}
