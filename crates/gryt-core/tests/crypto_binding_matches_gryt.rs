use gryt_core::comparison_code::{comparison_code, Side};
use gryt_core::identity::b64url;
use gryt_core::server_pins::base64url_decode;
use gryt_core::{device_certificate, dm_binding, peer_pins, person_key};
use serde_json::{json, Value};

fn rows(kind: &str) -> Vec<Value> {
    include_str!("crypto_binding_fixtures.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["kind"] == kind)
        .collect()
}

#[test]
fn bindings_verify_or_fail_with_gryts_reason() {
    let rows = rows("verify");
    assert!(rows.len() > 20);
    for r in rows {
        let got = dm_binding::verify(r["binding"].as_str().unwrap(), r["scope"].as_str().unwrap(), None);
        match r.get("ok") {
            Some(ok) => {
                let v = got.unwrap();
                assert_eq!(b64url(&v.dm_public_key), ok["dm"]);
                assert_eq!(v.identity_thumbprint, ok["thumbprint"]);
                assert_eq!(v.scope, ok["scope"]);
                assert_eq!(v.signed_at, ok["iat"].as_f64().unwrap());
            }
            None => assert_eq!(got.unwrap_err(), r["error"].as_str().unwrap(), "{}", r["binding"]),
        }
    }
}

#[test]
fn comparison_codes_match_from_either_side() {
    for r in rows("comparison") {
        let side = |s: &Value| Side {
            thumbprint: s["thumbprint"].as_str().unwrap().to_string().leak(),
            dm_public_key: s["dmPublicKey"].as_str().unwrap().to_string().leak(),
            person_public_key: s["personPublicKey"].as_str().map(|p| &*p.to_string().leak()),
        };
        let (a, b) = (side(&r["a"]), side(&r["b"]));
        assert_eq!(comparison_code(&a, &b), r["code"]);
        assert_eq!(comparison_code(&b, &a), r["code"]);
        assert_eq!(r["code"], r["swapped"]);
    }
}

#[test]
fn pins_follow_the_same_run_of_operations() {
    let mut pins = peer_pins::Pins::new();
    let ops = rows("pins");
    assert!(ops.len() > 10);
    for r in ops {
        let scope = r["scope"].as_str().unwrap();
        let args = r["args"].as_array().unwrap();
        let member = args.first().and_then(Value::as_str).unwrap_or_default();
        let result = match r["op"].as_str().unwrap() {
            "evaluate" => match peer_pins::evaluate(&pins, scope, member, args[1].as_str(), i64::MAX) {
                peer_pins::Decision::None => json!({ "kind": "none" }),
                peer_pins::Decision::Unusable(reason) => json!({ "kind": "unusable", "reason": reason }),
                peer_pins::Decision::Claimed { .. } => json!({ "kind": "unusable" }),
                peer_pins::Decision::Conflict { .. } => json!({ "kind": "conflict" }),
                peer_pins::Decision::First(_) => json!({ "kind": "first" }),
                peer_pins::Decision::Known { .. } => json!({ "kind": "known" }),
                peer_pins::Decision::Changed { changed_identity, changed_key, .. } => {
                    json!({ "kind": "changed", "changedIdentity": changed_identity, "changedKey": changed_key })
                }
            },
            "pin" => {
                let v = dm_binding::verify(args[1].as_str().unwrap(), scope, Some(member)).unwrap();
                serde_json::to_value(peer_pins::pin_peer_key(&mut pins, scope, member, &v, args[2].as_i64().unwrap())).unwrap()
            }
            "compare" => {
                let (thumbprint, dm) = (args[1].as_str().unwrap(), args[2].as_str().unwrap());
                json!(peer_pins::mark_compared(&mut pins, scope, member, thumbprint, dm, None, args[3].as_i64().unwrap()))
            }
            "person_evaluate" => match peer_pins::evaluate_person(&pins, scope, member, args[1].as_str(), i64::MAX) {
                peer_pins::PersonDecision::None => json!({ "kind": "none" }),
                peer_pins::PersonDecision::Unusable(reason) => json!({ "kind": "unusable", "reason": reason }),
                peer_pins::PersonDecision::Claimed { .. } => json!({ "kind": "unusable" }),
                peer_pins::PersonDecision::Conflict { .. } => json!({ "kind": "conflict" }),
                peer_pins::PersonDecision::Unpinned(_) => json!({ "kind": "unpinned" }),
                peer_pins::PersonDecision::First { .. } => json!({ "kind": "first" }),
                peer_pins::PersonDecision::Known { .. } => json!({ "kind": "known" }),
                peer_pins::PersonDecision::Changed { changed_identity, changed_key, .. } => {
                    json!({ "kind": "changed", "changedIdentity": changed_identity, "changedKey": changed_key })
                }
            },
            "person_pin" => {
                let v = person_key::verify_binding(args[1].as_str().unwrap(), scope, Some(member)).unwrap();
                serde_json::to_value(peer_pins::pin_person_key(&mut pins, scope, member, &v, args[2].as_i64().unwrap())).unwrap()
            }
            "trust" => {
                let key = |i: usize| -> [u8; 32] { base64url_decode(args[i].as_str().unwrap()).unwrap().try_into().unwrap() };
                let cert = device_certificate::DeviceCertificate {
                    scope: scope.into(),
                    person_public_key: key(1),
                    leaf_signature_key: [0; 32],
                    device_id: String::new(),
                    device_name: String::new(),
                    signed_at: 0,
                };
                json!(peer_pins::trusts_person_key(&pins, scope, &[member.to_string()], &key(2), &cert, false))
            }
            "forget" => {
                peer_pins::forget(&mut pins, scope, member);
                Value::Null
            }
            _ => {
                peer_pins::forget_scope(&mut pins, scope);
                Value::Null
            }
        };
        let mut expected = r["result"].clone();
        if let Some(o) = expected.as_object_mut() {
            o.retain(|_, v| !v.is_null());
        }
        assert_eq!(result, expected, "{} {:?}", r["op"], args);
        assert_eq!(serde_json::to_value(&pins).unwrap(), r["store"], "store after {}", r["op"]);
    }
}
