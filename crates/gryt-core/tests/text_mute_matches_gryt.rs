//! `text_mute_fixtures.jsonl` is what the client's own `textMute.ts` gives under
//! node, which is V8 as in Electron, with `TZ=UTC` and `Date.now` pinned per step.
//! `expiry` rows are `parseMuteExpiry`; `run` rows are 40 seeded op sequences.

use gryt_core::text_mute::{parse_mute_expiry, TextMute, TextMutes};
use serde_json::Value;

const HOSTS: [&str; 3] = ["a.com", "b.com:5000", ""];

#[test]
fn text_mute_matches_gryt() {
    let (mut expiries, mut steps) = (0, 0);
    for line in include_str!("text_mute_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "expiry" => {
                assert_eq!(parse_mute_expiry(&f["value"]), f["out"].as_f64(), "{line}");
                expiries += 1;
            }
            "run" => {
                let mut mutes = TextMutes::default();
                for step in f["steps"].as_array().unwrap() {
                    let host = step["host"].as_str().unwrap_or("");
                    match step["op"].as_str().unwrap() {
                        "set" => {
                            let mute = step["mute"].as_object().map(|m| TextMute { until: m["until"].as_f64() });
                            mutes.set(host, mute);
                        }
                        "note" => mutes.note_server_mute(host, step["muted"].as_bool().unwrap()),
                        "wait" => {}
                        other => panic!("unknown op {other}"),
                    }
                    let now = step["now"].as_f64().unwrap();
                    let seen: Vec<Option<Option<f64>>> = HOSTS.iter().map(|h| mutes.mute_for(h, now).map(|m| m.until)).collect();
                    let want: Vec<Option<Option<f64>>> = step["seen"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| match v {
                            Value::Bool(false) => None,
                            other => Some(other.as_f64()),
                        })
                        .collect();
                    assert_eq!(seen, want, "{step}");
                    steps += 1;
                }
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(expiries, 46);
    assert_eq!(steps, 323);
}
