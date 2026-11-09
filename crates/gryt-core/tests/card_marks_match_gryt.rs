//! `card_marks_fixtures.jsonl` is what `@gryt/owl`'s `decodeWorn` and
//! `owlAvatarSvg`, and `@gryt/ui`'s `owlMark` and `unicodeEmojiMark`, give,
//! written by running them under bun. SVGs are compared by SHA-256.

use gryt_core::card_marks::{owl_mark, unicode_emoji_mark, DEFAULT_EMOJI};
use gryt_core::owl::{self, Options};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The decoded look as `decodeWorn` returns it.
fn look(o: &Options) -> Value {
    let wearing: Map<String, Value> = o.wearing.iter().map(|(s, n)| (s.to_string(), json!(n))).collect();
    let mut v = json!({ "wearing": wearing });
    for (k, f) in [("palette", &o.palette), ("scheme", &o.scheme), ("ears", &o.ears)] {
        if let Some(f) = f {
            v[k] = json!(f);
        }
    }
    if !o.tint.is_empty() {
        v["tint"] = Value::Object(o.tint.iter().map(|(s, n)| (s.to_string(), json!(n))).collect());
    }
    v
}

#[test]
fn marks_match_gryt() {
    let mut counts = [0; 3];
    for line in include_str!("card_marks_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "worn" => {
                let name = f["name"].as_str().unwrap();
                let code = f["code"].as_str();
                let case = format!("{name:?} {code:?}");
                let decoded = owl::decode_worn(code);
                assert_eq!(decoded.as_ref().map(look).unwrap_or(Value::Null), f["look"], "look {case}");
                let mark = owl_mark(name, code);
                match owl::avatar_seed(name) {
                    Some(seed) => {
                        let options = decoded.unwrap_or_default();
                        assert_eq!(sha(&owl::svg_with(&seed, 256, &options)), f["svg"].as_str().unwrap(), "svg {case}");
                        let bare = Options { background: false, ..options };
                        assert_eq!(sha(&owl::svg_with(&seed, 256, &bare)), f["bare"].as_str().unwrap(), "bare {case}");
                        let (m, want) = (mark.expect("a mark"), &f["mark"]);
                        assert_eq!(m.view_box, want["viewBox"].as_str().unwrap());
                        assert_eq!(m.clip.as_deref(), want["clip"].as_str());
                        assert_eq!(m.mono, want["mono"].as_bool().unwrap());
                        assert_eq!(sha(&m.body), want["body"].as_str().unwrap(), "mark {case}");
                    }
                    None => assert!(mark.is_none() && f["mark"].is_null(), "{case}"),
                }
                counts[0] += 1;
            }
            "emoji" => {
                let m = unicode_emoji_mark(f["emoji"].as_str().unwrap());
                let want = &f["mark"];
                assert_eq!(m.view_box, want["viewBox"].as_str().unwrap());
                assert_eq!(m.body, want["body"].as_str().unwrap());
                assert_eq!((m.clip, m.mono, m.tint), (None, false, false));
                counts[1] += 1;
            }
            "default" => {
                assert_eq!(DEFAULT_EMOJI, f["emoji"].as_str().unwrap());
                counts[2] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [72, 5, 1]);
}
