//! `md_image_fixtures.jsonl` is `MarkdownRenderer`'s own `imageIsLocal` and
//! `isGrytEmojiUrl`, and its custom-emoji test on alt text, run under node, so
//! `new URL` reads each address the way the browser's does. 62 addresses against
//! 7 server bases, the same 62 as emoji URLs with their `host`, and 13 alts.

use gryt_core::md_image::{is_emoji_alt, is_gryt_emoji_url, is_local, parse};
use serde_json::Value;

#[test]
fn images_match_gryt() {
    let mut checked = 0;
    for line in include_str!("md_image_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let out = f["out"].as_bool().unwrap();
        match f["kind"].as_str().unwrap() {
            "local" => {
                let (src, base) = (f["src"].as_str().unwrap(), f["base"].as_str().unwrap());
                assert_eq!(is_local(src, base), out, "{src:?} on {base:?}");
            }
            "emoji_url" => {
                let src = f["src"].as_str().unwrap();
                assert_eq!(is_gryt_emoji_url(src), out, "{src:?}");
                assert_eq!(parse(src).map(|p| p.host), f["host"].as_str().map(String::from), "host of {src:?}");
            }
            _ => {
                let alt = f["alt"].as_str().unwrap();
                assert_eq!(is_emoji_alt(alt), out, "{alt:?}");
            }
        }
        checked += 1;
    }
    assert_eq!(checked, 501);
}
