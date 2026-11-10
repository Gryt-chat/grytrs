//! `preview_retry_fixtures.jsonl` is what the client's own `linkPreviewRetry.ts`
//! gives for 400 failed link previews, run in Gryt's dev Electron through a
//! dynamic import over CDP, with the clock and the jitter's draw pinned.
//! `Retry-After` there is seconds, an IMF date, an ISO date or junk.

use gryt_core::preview_retry::{next_preview_step, retry_after_hint, Failure, Step};
use serde_json::Value;

fn failure(v: &Value) -> Failure {
    if v["kind"] == "network" {
        return Failure::Network;
    }
    Failure::Status {
        status: v["status"].as_u64().unwrap() as u16,
        retry_after: v.get("retryAfter").and_then(Value::as_str).map(str::to_string),
        // A string body figure is not a number to `typeof`, so it never counts.
        retry_after_ms: v.get("retryAfterMs").and_then(Value::as_f64),
    }
}

fn step(v: &Value) -> Step {
    match v["action"].as_str().unwrap() {
        "refuse" => Step::Refuse,
        "give-up" => Step::GiveUp,
        _ => Step::Retry { delay_ms: v["delayMs"].as_f64().unwrap() },
    }
}

#[test]
fn preview_retries_match_gryt() {
    let mut n = 0;
    for line in include_str!("preview_retry_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let fail = failure(&f["failure"]);
        let (attempt, draw, now) = (f["attempt"].as_u64().unwrap() as u32, f["draw"].as_f64().unwrap(), f["now"].as_f64().unwrap());
        assert_eq!(next_preview_step(&fail, attempt, draw, now), step(&f["step"]), "step for {line}");
        if let Failure::Status { retry_after, retry_after_ms, .. } = &fail {
            assert_eq!(retry_after_hint(retry_after.as_deref(), *retry_after_ms, now), f["hint"].as_f64(), "hint for {line}");
        }
        n += 1;
    }
    assert_eq!(n, 400);
}
