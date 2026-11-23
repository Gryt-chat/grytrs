//! Person keys, their bindings and device certificates against `@gryt/crypto`'s
//! `mls-person-key.ts` and `mls-device-certificate.ts`, from `scripts/crypto-fixtures.ts`.

use gryt_core::identity::b64url;
use gryt_core::{device_certificate, person_key};
use serde_json::Value;

fn rows(kind: &str) -> Vec<Value> {
    let rows: Vec<Value> = include_str!("crypto_mls_identity_fixtures.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|r| r["kind"] == kind)
        .collect();
    assert!(!rows.is_empty(), "no {kind} rows");
    rows
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn person_keys_match() {
    for r in rows("person") {
        let pk = person_key::derive(&unhex(r["seed"].as_str().unwrap()), r["scope"].as_str().unwrap()).unwrap();
        assert_eq!(hex(&pk.private_key), r["private"]);
        assert_eq!(hex(&pk.public_key), r["public"]);
    }
}

#[test]
fn person_key_bindings_verify_or_fail_with_gryts_reason() {
    for r in rows("person_binding") {
        let got = person_key::verify_binding(r["binding"].as_str().unwrap(), r["scope"].as_str().unwrap());
        match r.get("ok") {
            Some(ok) => {
                let v = got.unwrap();
                assert_eq!(b64url(&v.person_public_key), ok["person"]);
                assert_eq!(v.identity_thumbprint, ok["thumbprint"]);
                assert_eq!(v.signed_at, ok["iat"].as_f64().unwrap());
            }
            None => assert_eq!(got.unwrap_err(), r["error"].as_str().unwrap(), "{}", r["binding"]),
        }
    }
}

#[test]
fn device_certificates_are_the_same_bytes_and_fail_the_same_way() {
    for r in rows("cert_sign") {
        let Some(now) = r["now"].as_u64() else { continue }; // -1 and 1.5 can't be a u64 here.
        let got = device_certificate::sign(
            &unhex(r["person_private"].as_str().unwrap()).try_into().unwrap(),
            r["scope"].as_str().unwrap(),
            &unhex(r["leaf"].as_str().unwrap()).try_into().unwrap(),
            r["deviceId"].as_str().unwrap(),
            r["name"].as_str().unwrap(),
            now,
        );
        match r.get("cert") {
            Some(cert) => assert_eq!(hex(&got.unwrap()), *cert),
            None => assert_eq!(got.unwrap_err(), r["error"].as_str().unwrap()),
        }
    }
    for r in rows("cert_read") {
        let got = device_certificate::read(&unhex(r["cert"].as_str().unwrap()), r["scope"].as_str().unwrap());
        match r.get("ok") {
            Some(ok) => {
                let c = got.unwrap();
                assert_eq!(hex(&c.person_public_key), ok["person"]);
                assert_eq!(hex(&c.leaf_signature_key), ok["leaf"]);
                assert_eq!(c.device_id, ok["deviceId"]);
                assert_eq!(c.device_name, ok["deviceName"]);
                assert_eq!(c.signed_at, ok["signedAt"].as_u64().unwrap());
                assert!(device_certificate::credential_trusted(&unhex(r["cert"].as_str().unwrap()), &c.leaf_signature_key, &c.scope, |_| true));
                assert!(!device_certificate::credential_trusted(&unhex(r["cert"].as_str().unwrap()), &[0; 32], &c.scope, |_| true));
                assert!(!device_certificate::credential_trusted(&unhex(r["cert"].as_str().unwrap()), &c.leaf_signature_key, &c.scope, |_| false));
            }
            None => assert_eq!(got.unwrap_err(), r["error"].as_str().unwrap(), "{}", r["cert"]),
        }
    }
}
