//! `session_recovery_fixtures.jsonl` is what the client's own `sessionRecovery.ts`
//! gives for 60 runs of `token:revoked`, each from idle or a seeded state.

use gryt_core::session_recovery::{is_deliberate_revocation, plan_recovery, RecoveryPlan, RecoveryState, Stop};
use serde_json::{json, Value};

fn state(v: &Value) -> RecoveryState {
    RecoveryState { retries: v["retries"].as_u64().unwrap() as u32, last_retry_at: v["lastRetryAt"].as_i64().unwrap() }
}

fn plan(p: RecoveryPlan) -> Value {
    match p {
        RecoveryPlan::Retry { delay_ms, retry } => json!({ "act": "retry", "delayMs": delay_ms, "retry": retry }),
        RecoveryPlan::Stop(Stop::Deliberate) => json!({ "act": "stop", "because": "deliberate" }),
        RecoveryPlan::Stop(Stop::OutOfRetries) => json!({ "act": "stop", "because": "out_of_retries" }),
    }
}

#[test]
fn session_recovery_matches_gryt() {
    let (mut reasons, mut steps) = (0, 0);
    for line in include_str!("session_recovery_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "deliberate" => {
                assert_eq!(is_deliberate_revocation(f["reason"].as_str()), f["out"].as_bool().unwrap(), "{line}");
                reasons += 1;
            }
            "run" => {
                let mut s = state(&f["start"]);
                for step in f["steps"].as_array().unwrap() {
                    let (p, next) = plan_recovery(s, step["reason"].as_str(), step["now"].as_i64().unwrap());
                    assert_eq!(plan(p), step["plan"], "{step}");
                    assert_eq!(next, state(&step["state"]), "{step}");
                    s = next;
                    steps += 1;
                }
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(reasons, 9);
    assert_eq!(steps, 353);
}
