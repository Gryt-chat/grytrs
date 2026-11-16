//! Gryt's own `server-pins.ts` and `serverAuth.ts` messages, run under node by a scenario
//! script, against `server_pins.rs`: every decision, refusal message and stored pin.

use gryt_core::server_pins::{describe_gap, help_url, refusal_message, BlockedServer, Decision, Failure, Pins};
use serde_json::Value;

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_else(|| panic!("{k} in {v}")).to_string()
}

fn same_decision(ours: &Decision, theirs: &Value, pins: &Pins, at: &str) {
    let mine = ours.to_json();
    if theirs["action"] != "block" {
        assert_eq!(&mine, theirs, "{at}");
        return;
    }
    let Decision::Block(failure) = ours else { panic!("{at}: we decided {mine}, Gryt blocked: {theirs}") };
    let (a, b) = (&mine["failure"], &theirs["failure"]);
    assert_eq!(a["reason"], b["reason"], "{at}");
    let detail = s(b, "detail");
    if detail.starts_with("Undecodable JWT: SyntaxError") {
        assert!(s(a, "detail").starts_with("Undecodable JWT: SyntaxError"), "{at}: {a}");
    } else {
        assert_eq!(s(a, "detail"), detail, "{at}");
    }
    for k in ["expectedKeyId", "presentedKeyId", "keyId"] {
        assert_eq!(a[k], b[k], "{at}: {k}");
    }
    assert_eq!(a["skewMs"].as_f64(), b["skewMs"].as_f64(), "{at}: skewMs");
    assert_eq!(refusal_message(failure, pins), s(theirs, "message"), "{at}");
    assert_eq!(help_url(failure).map(Value::from).unwrap_or(Value::Null), theirs["helpUrl"], "{at}");
}

#[test]
fn server_pins_match_gryt() {
    let text = include_str!("server_pins_fixtures.jsonl");
    let mut steps_run = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let scenario: Value = serde_json::from_str(line).unwrap();
        let name = s(&scenario, "name");
        let mut pins = Pins::default();
        for (i, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("{name} #{i} {}", step["op"]);
            let now = step["now"].as_i64().unwrap();
            let result = &step["result"];
            let vouches = |step: &Value| -> Vec<String> {
                step["vouches"].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap().to_string()).collect()).unwrap_or_default()
            };
            match step["op"].as_str().unwrap() {
                op @ ("connect" | "evaluate") => {
                    let host = s(step, "host");
                    let got = pins.evaluate(&host, step["proof"].as_str(), &s(step, "nonce"), &vouches(step), now);
                    match got {
                        Err(thrown) => assert!(result.get("threw").is_some(), "{at}: we threw {thrown:?}, Gryt gave {result}"),
                        Ok(d) => {
                            assert!(result.get("threw").is_none(), "{at}: Gryt threw {result}, we gave {:?}", d.to_json());
                            if op == "connect" {
                                pins.apply(&host, &d, now);
                            }
                            same_decision(&d, result, &pins, &at);
                        }
                    }
                }
                "origin" => assert_eq!(pins.origin_key_id(&s(step, "host")).map(Value::from).unwrap_or(Value::Null), *result, "{at}"),
                "blockedMessage" if step.get("keyId").is_some() => {
                    let failure = Failure::Blocked { key_id: s(step, "keyId") };
                    assert_eq!(refusal_message(&failure, &pins), result.as_str().unwrap(), "{at}");
                }
                "blockedMessage" => assert_eq!(serde_json::to_value(&pins.blocked).unwrap(), *result, "{at}"),
                "unblock" => {
                    let entry = pins.blocked[step["entry"].as_u64().unwrap() as usize].clone();
                    pins.unblock(&entry.host, entry.key_id.as_deref());
                }
                "clearWithdrawn" => assert_eq!(pins.clear_withdrawn_blocks_once() as u64, result.as_u64().unwrap(), "{at}"),
                "forgetHost" => pins.forget_host(&s(step, "host")),
                "forgetPin" => pins.forget_pin(&s(step, "keyId")),
                "expectLineage" => pins.expect_lineage(&s(step, "host"), &s(step, "origin")),
                "block k3" => {
                    let entry: BlockedServer = serde_json::from_value(step["store"]["serverIdentityBlocklist"].as_array().unwrap().last().unwrap().clone()).unwrap();
                    pins.block(entry);
                }
                "describeGap" => assert_eq!(describe_gap(step["ms"].as_f64().unwrap()), result.as_str().unwrap(), "{at}"),
                "expiredMessage" => {
                    let failure = Failure::Expired { skew_ms: step["skewMs"].as_f64() };
                    assert_eq!(refusal_message(&failure, &pins), result.as_str().unwrap(), "{at}");
                }
                other => panic!("unknown op {other}"),
            }
            let theirs: Pins = serde_json::from_value(step["store"].clone()).unwrap();
            assert_eq!(pins, theirs, "{at}: store");
            steps_run += 1;
        }
    }
    assert_eq!(steps_run, 131);
}
