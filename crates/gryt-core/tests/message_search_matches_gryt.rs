//! `message_search_fixtures.jsonl` is what the client's own `messageSearch.ts`
//! gives for 400 snippets and search boxes, run in Gryt's dev Electron through a
//! dynamic import over CDP: marks unclosed, reversed and empty, and filters typed
//! in odd case, after unusual spaces and with colons in the value. The token's
//! start is checked as the text from there, since Gryt counts UTF-16 units.

use gryt_core::message_search::{active_filter_token, snippet_parts};
use serde_json::Value;

#[test]
fn message_search_matches_gryt() {
    let mut n = 0;
    for line in include_str!("message_search_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let snippet = f["snippet"].as_str().unwrap();
        let want: Vec<(String, bool)> = f["parts"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_bool().unwrap())).collect();
        assert_eq!(snippet_parts(snippet), want, "snippetParts {snippet:?}");

        let text = f["text"].as_str().unwrap();
        let got = active_filter_token(text).map(|(key, partial, start)| (key, partial, &text[start..]));
        let want = f["token"].as_object().map(|t| (t["key"].as_str().unwrap(), t["partial"].as_str().unwrap(), t["from"].as_str().unwrap()));
        assert_eq!(got, want, "activeFilterToken {text:?}");
        n += 1;
    }
    assert_eq!(n, 400);
}
