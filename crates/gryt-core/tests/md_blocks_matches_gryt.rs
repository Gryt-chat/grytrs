//! `md_blocks_fixtures.jsonl` is what `MarkdownRenderer`'s own plugins,
//! `remark-gfm` and `remark-breaks`, make of 59 messages with tables, rules and
//! setext headings, read off the HTML: one entry per line of a paragraph or
//! heading, and each table row as its cells come out.

use gryt_core::md_blocks::{split, LineKind, Piece};
use serde_json::{json, Value};

fn summary(src: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for piece in split(src) {
        let entry = match piece {
            Piece::Line(LineKind::Body, text) => json!(["p", text]),
            Piece::Line(LineKind::Heading(n), text) => json!([format!("h{n}"), text]),
            Piece::Line(LineKind::Bullet, _) => json!(["ul"]),
            Piece::Line(LineKind::Quote, _) => json!(["blockquote"]),
            Piece::Code(_) => json!(["pre"]),
            Piece::Rule => json!(["hr"]),
            Piece::Blank => continue,
            Piece::Table(rows) => json!(["table", rows]),
        };
        // A list or quote is one element there however many lines it has.
        if out.last() == Some(&entry) && entry.as_array().is_some_and(|a| a.len() == 1 && a[0] != "hr") {
            continue;
        }
        out.push(entry);
    }
    out
}

#[test]
fn blocks_match_gryt() {
    let mut checked = 0;
    for line in include_str!("md_blocks_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let src = f["src"].as_str().unwrap();
        assert_eq!(Value::Array(summary(src)), f["out"], "{src:?}");
        checked += 1;
    }
    assert_eq!(checked, 59);
}
