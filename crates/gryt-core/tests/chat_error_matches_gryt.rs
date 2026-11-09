//! `chat_error_fixtures.jsonl` is what the client's own `handleChatErrorEvent`
//! does under node for 60 seeded runs of `chat:error`, with fake timers, so the
//! two-second toast debounce runs on the same clock. Toasts are a stub's record.

use gryt_core::chat_error::{handle_chat_error, RecentToasts};
use serde_json::{json, Value};

#[test]
fn chat_error_matches_gryt() {
    let mut steps = 0;
    // Module-wide there, and the fake clock runs on from one run to the next.
    let mut recent = RecentToasts::default();
    for line in include_str!("chat_error_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        for step in f["steps"].as_array().unwrap() {
            let now = step["now"].as_f64().unwrap();
            let active = !step["active"].as_str().unwrap().is_empty();
            let out = handle_chat_error(&step["error"], active, &mut recent, now);

            let toasts: Vec<Value> = out.toast.iter().map(|t| json!({ "kind": "error", "text": t.text, "id": t.id })).collect();
            assert_eq!(Value::Array(toasts), step["toasts"], "toasts: {step}");
            let muted: Vec<Value> = out.muted.iter().map(|m| json!(m)).collect();
            assert_eq!(Value::Array(muted), step["muted"], "muted: {step}");
            let limited = step["limited"].as_array().unwrap();
            assert_eq!(out.countdown.is_some(), limited == &vec![json!(true)], "limited: {step}");
            let countdown: Vec<f64> = step["countdown"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            assert_eq!(out.countdown.into_iter().collect::<Vec<_>>(), countdown, "countdown: {step}");
            let until: Vec<Option<f64>> = step["until"].as_array().unwrap().iter().map(Value::as_f64).collect();
            let want: Vec<Option<f64>> = if step["until"].as_array().unwrap().is_empty() { vec![] } else { vec![out.rate_limited_until] };
            assert_eq!(want, until, "until: {step}");
            steps += 1;
        }
    }
    assert_eq!(steps, 199);
}
