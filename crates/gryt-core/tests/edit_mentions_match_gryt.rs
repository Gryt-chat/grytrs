//! `edit_mentions_fixtures.jsonl` is what the client's own `chatEditorMentions.ts`
//! gives for 300 random messages, run in Gryt's dev Electron through a dynamic
//! import over CDP: every mention kind, broken links, code spans and fences.
//! The channel namer there names an id starting with `c` and no other.

use gryt_core::edit_mentions::{parse_edit_segments, reserialize_edit_segments, EditorPill, Segment};
use serde_json::Value;

fn segment(v: &Value) -> Segment {
    if let Some(t) = v.get("text").and_then(Value::as_str) {
        return Segment::Text(t.to_string());
    }
    let p = &v["pill"];
    Segment::Pill(EditorPill {
        dataset: p["dataset"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect(),
        text: p["text"].as_str().unwrap().to_string(),
    })
}

#[test]
fn edit_segments_match_gryt() {
    let name = |id: &str| id.starts_with('c').then(|| format!("name-{id}"));
    let mut n = 0;
    for line in include_str!("edit_mentions_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let text = f["text"].as_str().unwrap();
        let want: Vec<Segment> = f["segments"].as_array().unwrap().iter().map(segment).collect();
        let got = parse_edit_segments(text, &name);
        assert_eq!(got, want, "segments of {text:?}");
        assert_eq!(reserialize_edit_segments(&got), f["back"].as_str().unwrap(), "back from {text:?}");
        n += 1;
    }
    assert_eq!(n, 300);
}
