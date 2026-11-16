//! Gryt's own `massMentionHits` and `mentionsViewer`, run under node, against `mentions.rs`.

use gryt_core::mentions::{mass_mention_hits, mentions_viewer};
use serde_json::Value;

#[test]
fn rows_that_name_the_reader_are_found_as_gryts_are() {
    let rows: Vec<Value> = serde_json::from_str(include_str!("mentions_viewer_fixtures.json")).unwrap();
    assert_eq!(rows.len(), 600);
    for row in rows {
        let text = row["text"].as_str().unwrap();
        let mass = row["mass"].as_object().map(|m| {
            let roles: Vec<String> = m["roleIds"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()).collect();
            (m["suppressEveryone"].as_bool().unwrap(), roles)
        });
        if let (Some((suppress, roles)), Some(hits)) = (&mass, row["hits"].as_bool()) {
            assert_eq!(mass_mention_hits(text, *suppress, roles), hits, "massMentionHits {row}");
        }
        let got = mentions_viewer(
            text,
            row["fallback"].as_bool().unwrap(),
            row["sender"].as_str(),
            row["viewer"].as_str(),
            mass.as_ref().map(|(s, r)| (*s, r.as_slice())),
        );
        assert_eq!(got, row["out"].as_bool().unwrap(), "mentionsViewer {row}");
    }
}
