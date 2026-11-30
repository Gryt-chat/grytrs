use std::collections::HashSet;

use gryt_core::key_book::{book_url, foreign_key_day, key_book_id, look, read_book, KeyBookEntry};
use serde_json::{json, Value};

fn fixtures() -> Value {
    serde_json::from_str(include_str!("key_book_fixtures.json")).unwrap()
}

fn book(v: &Value) -> Vec<KeyBookEntry> {
    serde_json::from_value(v.clone()).unwrap()
}

#[test]
fn foreign_key_day_matches() {
    for c in fixtures()["foreign"].as_array().unwrap() {
        let b = book(&c["book"]);
        let ids: Vec<String> = b.iter().map(key_book_id).collect();
        assert_eq!(json!(ids), c["ids"]);
        let seen: Option<HashSet<String>> = c["seen"].as_array().map(|s| s.iter().map(|x| x.as_str().unwrap().to_string()).collect());
        assert_eq!(json!(foreign_key_day(&b, c["mine"].as_str().unwrap(), seen.as_ref())), c["day"], "{c}");
    }
}

#[test]
fn look_reads_and_writes_the_seen_store_like_gryt() {
    for c in fixtures()["looks"].as_array().unwrap() {
        let got = look(&book(&c["book"]), c["mine"].as_str().unwrap(), c["stored"].as_str());
        let got = got.map_or(Value::Null, |l| json!({ "store": l.store, "day": l.day }));
        assert_eq!(got, c["out"], "{c}");
    }
}

#[test]
fn book_urls_and_bodies_match() {
    let f = fixtures();
    for c in f["urls"].as_array().unwrap() {
        assert_eq!(book_url(c["base"].as_str().unwrap(), c["sub"].as_str().unwrap()), c["url"]);
    }
    for c in f["bodies"].as_array().unwrap() {
        assert_eq!(json!(read_book(c["text"].as_str().unwrap().as_bytes())), c["book"], "{c}");
    }
}
