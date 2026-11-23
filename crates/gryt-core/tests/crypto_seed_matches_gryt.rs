//! The words, the guest key and the DM key against `@gryt/crypto` and the client's
//! `identity-seed.ts`, run by `scripts/crypto-fixtures.ts`.

use gryt_core::seed;
use serde_json::Value;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn rows(kind: &str) -> Vec<Value> {
    let rows: Vec<Value> = include_str!("crypto_seed_fixtures.jsonl")
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .filter(|r: &Value| r["kind"] == kind)
        .collect();
    assert!(!rows.is_empty(), "no {kind} rows");
    rows
}

#[test]
fn words_match() {
    for r in rows("words") {
        let seed = unhex(r["seed"].as_str().unwrap());
        assert_eq!(seed::seed_to_words(&seed).unwrap(), r["words"]);
        assert_eq!(seed::words_to_seed(r["words"].as_str().unwrap()).unwrap().to_vec(), seed);
    }
}

#[test]
fn parsing_matches_including_the_errors() {
    for r in rows("parse") {
        let got = seed::words_to_seed(r["input"].as_str().unwrap()).map(|s| hex(&s));
        match r.get("ok") {
            Some(ok) => assert_eq!(got.as_deref(), Ok(ok.as_str().unwrap())),
            None => assert_eq!(got.unwrap_err(), r["error"].as_str().unwrap()),
        }
    }
    for r in rows("usable") {
        let err = seed::seed_to_words(&unhex(r["seed"].as_str().unwrap())).unwrap_err();
        assert_eq!(err, r["error"].as_str().unwrap());
    }
}

#[test]
fn guest_keys_match() {
    for r in rows("local") {
        let id = seed::local_identity(&unhex(r["seed"].as_str().unwrap()), r["scope"].as_str().unwrap()).unwrap();
        let jwk = id.public_jwk();
        assert_eq!(gryt_core::identity::b64url(&id.secret_bytes()), r["d"], "{}", r["scope"]);
        assert_eq!(jwk.x, r["x"]);
        assert_eq!(jwk.y, r["y"]);
        assert_eq!(jwk.thumbprint(), r["thumbprint"]);
    }
}

#[test]
fn dm_keys_match() {
    for r in rows("dm") {
        let pair = seed::dm_key_pair(&unhex(r["seed"].as_str().unwrap()), r["scope"].as_str().unwrap()).unwrap();
        assert_eq!(hex(&pair.private_key), r["private"]);
        assert_eq!(hex(&pair.public_key), r["public"]);
    }
    for r in rows("shared") {
        let key = |f: &str| <[u8; 32]>::try_from(unhex(r[f].as_str().unwrap())).unwrap();
        let shared = seed::dm_shared_secret(&key("private"), &key("their_public"), r["conversation"].as_str().unwrap());
        assert_eq!(hex(&shared), r["shared"]);
        assert_eq!(r["shared"], r["other_side"]);
    }
}
