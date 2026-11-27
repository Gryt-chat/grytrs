use serde_json::{Value, json};

use super::identity::*;
use super::tokens::*;

/// Made by `scripts/server-parity/identity-corpus.cjs` from the TS server's own verifier.
fn corpus() -> Value {
    serde_json::from_str(include_str!("identity_corpus.json")).unwrap()
}

/// Cases where Rust refuses what TS accepts. A padded coordinate is the same key
/// under a second id there (GRYT-2291).
const STRICTER: &[&str] = &["padded_coordinate"];

fn obj(v: &Value) -> super::jws::Claims {
    v.as_object().unwrap().clone()
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn err_json(e: IdentityError) -> Value {
    let mut v = json!({ "reason": e.reason.as_str() });
    if let Some(s) = e.skew_ms {
        v["skewMs"] = s.into();
    }
    v
}

#[test]
fn certificates_assertions_and_links_get_the_ts_verdict() {
    let d = corpus();
    let now_ms = d["nowMs"].as_i64().unwrap();
    let k = &d["caKey"];
    let mut ca_keys = bundled_ca_keys();
    ca_keys.push(CaKey { issuer: str_of(&k["issuer"]).into(), kid: str_of(&k["kid"]).into(), x: str_of(&k["x"]).into(), y: str_of(&k["y"]).into() });
    for c in d["cases"].as_array().unwrap() {
        let name = format!("{} {}", str_of(&c["kind"]), str_of(&c["name"]));
        let got: Result<Value, Value> = match str_of(&c["kind"]) {
            "cert" => {
                let trusted = c["trusted"].as_array().unwrap().iter().map(|t| str_of(t).to_string()).collect();
                let v = Verifier { trusted_issuers: trusted, ca_keys: ca_keys.clone(), remote: None };
                v.verify_certificate(str_of(&c["cert"]), now_ms / 1000)
                    .map(|v| {
                        json!({
                            "sub": v.sub, "grytUserId": v.gryt_user_id, "preferredUsername": v.preferred_username,
                            "tier": v.tier.as_str(), "issuer": v.issuer, "accountKey": v.account_key, "jwk": v.jwk,
                        })
                    })
                    .map_err(err_json)
            }
            "assertion" => verify_assertion(str_of(&c["assertion"]), &obj(&c["jwk"]), str_of(&c["aud"]), str_of(&c["nonce"]), now_ms)
                .map(|s| json!({ "sub": s }))
                .map_err(err_json),
            "link" => verify_identity_link(str_of(&c["link"]), str_of(&c["aud"]), str_of(&c["nonce"]), str_of(&c["target"]), now_ms / 1000)
                .map(|p| json!({ "priorSub": p }))
                .map_err(err_json),
            k => panic!("unknown kind {k}"),
        };
        if STRICTER.contains(&str_of(&c["name"])) {
            assert!(c.get("ok").is_some(), "{name}: TS refuses it now, so drop it from STRICTER");
            assert_eq!(got, Err(json!({ "reason": "certificate_rejected" })), "{name}");
            continue;
        }
        let want = match c.get("ok") {
            Some(ok) => Ok(ok.clone()),
            None => Err(c["err"].clone()),
        };
        assert_eq!(got, want, "{name}");
    }
}

fn payload(v: &Value) -> TokenPayload {
    TokenPayload {
        gryt_user_id: str_of(&v["grytUserId"]).into(),
        server_user_id: str_of(&v["serverUserId"]).into(),
        nickname: str_of(&v["nickname"]).into(),
        server_host: str_of(&v["serverHost"]).into(),
        token_version: v["tokenVersion"].as_i64().unwrap(),
        user_token_version: v["userTokenVersion"].as_i64(),
    }
}

#[test]
fn tokens_are_byte_for_byte_what_jsonwebtoken_signs() {
    let d = corpus();
    let (t, secret, now) = (&d["tokens"], str_of(&d["secret"]), d["nowMs"].as_i64().unwrap() / 1000);
    assert_eq!(access_token(&payload(&t["payload"]), secret, now), str_of(&t["access"]));
    assert_eq!(access_token(&payload(&t["older"]), secret, now), str_of(&t["olderAccess"]));
    assert_eq!(file_token(&payload(&t["payload"]), secret, now), str_of(&t["file"]));
    for (i, v) in t["verify"].as_array().unwrap().iter().enumerate() {
        let token = str_of(&v["token"]);
        let want = |k: &str| (!v[k].is_null()).then(|| payload(&v[k]));
        assert_eq!(verify_access_token(token, secret, now, false), want("access"), "{i} access");
        assert_eq!(verify_access_token(token, secret, now, true), want("accessIgnoringExpiry"), "{i} ignoring expiry");
        assert_eq!(verify_file_token(token, secret, now), want("file"), "{i} file");
    }
}

#[test]
fn only_hs256_and_only_the_right_secret() {
    let p = payload(&corpus()["tokens"]["payload"]);
    let token = access_token(&p, "s", 1000);
    assert_eq!(verify_access_token(&token, "s", 1000, false), Some(p.clone()));
    assert_eq!(verify_access_token(&token, "t", 1000, false), None);
    let (_, rest) = token.split_once('.').unwrap();
    let hs384 = format!("{}.{rest}", super::jws::b64url(br#"{"alg":"HS384","typ":"JWT"}"#));
    assert_eq!(verify_access_token(&hs384, "s", 1000, false), None);
    assert_eq!(verify_access_token(&token, "s", 1000 + 900, false), None);
}

#[test]
fn a_real_client_identity_joins() {
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let v = Verifier { trusted_issuers: vec!["https://id.gryt.chat".into()], ca_keys: bundled_ca_keys(), remote: None };
    for id in [gryt_core::identity::Identity::generate(), gryt_core::identity::Identity::generate_bot()] {
        let cert = v.verify_certificate(&id.certificate().unwrap(), now_ms / 1000).unwrap();
        assert_eq!(cert.sub, id.subject());
        assert_eq!(cert.tier, tier_of(id.subject()));
        let assertion = id.assertion("chat.test", "n").unwrap();
        assert_eq!(verify_assertion(&assertion, &cert.jwk, "chat.test", "n", now_ms).unwrap(), cert.sub);
    }
}

#[test]
fn a_challenge_is_used_once() {
    let c = Challenges::default();
    let nonce = c.create("sock", "chat.test", None, "Kari", None, None);
    assert_eq!(nonce.len(), 43);
    assert_ne!(c.create("other", "chat.test", None, "Kari", None, None), nonce);
    let got = c.consume("sock").unwrap();
    assert_eq!((got.nonce.as_str(), got.nickname.as_str()), (nonce.as_str(), "Kari"));
    assert!(c.consume("sock").is_none());
}

#[test]
fn bot_shaped_names_are_caught_loosely() {
    for n in ["bot", " BOT ", "[bot] Kari", "Bot: x", "bot_x", "bot—x", "[ bot ]-x", "bot ]x", "\u{feff}bot x"] {
        assert!(looks_like_a_bot_name(n), "{n}");
    }
    for n in ["botany", "robot x", "Kari", "[bot]x", "bots x", "b0t x"] {
        assert!(!looks_like_a_bot_name(n), "{n}");
    }
}

/// Made by `scripts/server-parity/server-key-corpus.cjs`: a TS key rotated once.
fn key_corpus() -> Value {
    serde_json::from_str(include_str!("server_key_corpus.json")).unwrap()
}

fn key_dir(name: &str, file: Option<&Value>) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("gryt-server-key-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(f) = file {
        std::fs::write(dir.join("server-identity-key.json"), serde_json::to_string_pretty(f).unwrap()).unwrap();
    }
    dir
}

#[test]
fn a_ts_key_file_signs_the_same_proof_and_chain() {
    use super::server_key::ServerKey;
    let d = key_corpus();
    let k = ServerKey::load(&key_dir("ts", Some(&d["file"]))).unwrap();
    assert_eq!(k.key_id, str_of(&d["keyId"]));
    assert_eq!(Value::Object(k.public_jwk.clone()), d["file"]["publicJwk"]);
    assert_eq!(Value::Array(k.vouches.clone()), d["file"]["vouches"]);

    let now_ms = d["nowMs"].as_i64().unwrap();
    let proof = k.proof("client-nonce", Some("chat.test"), now_ms / 1000);
    let signed = |t: &str| t.rsplit_once('.').unwrap().0.to_string();
    assert_eq!(signed(&proof), signed(str_of(&d["proof"])), "header and claims byte for byte");

    // A client pinned to the key before the rotation follows the vouch to this one.
    use gryt_core::server_pins::{Decision, Pins};
    let mut pins = Pins::default();
    let prev = &d["previous"];
    pins.apply("chat.test", &Decision::Pin { key_id: str_of(&prev["keyId"]).into(), jwk: prev["jwk"].clone() }, now_ms);
    let vouches: Vec<String> = k.vouches.iter().map(|v| str_of(v).to_string()).collect();
    match pins.evaluate("chat.test", Some(&proof), "client-nonce", &vouches, now_ms).unwrap() {
        Decision::Rotated { key_id, previous_key_id, .. } => assert_eq!((key_id, previous_key_id), (k.key_id.clone(), str_of(&prev["keyId"]).to_string())),
        d => panic!("{d:?}"),
    }
}

#[test]
fn a_new_key_is_written_once_in_the_ts_shape() {
    use super::server_key::ServerKey;
    let dir = key_dir("new", None);
    let first = ServerKey::load(&dir).unwrap();
    assert_eq!(ServerKey::load(&dir).unwrap().key_id, first.key_id);
    let path = dir.join("server-identity-key.json");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
    let stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&stored), ["publicJwk", "privateJwk"]);
    assert_eq!(keys(&stored["privateJwk"]), ["kty", "x", "y", "crv", "d"]);
    assert_eq!(keys(&Value::Object(first.public_jwk.clone())), ["kty", "x", "y", "crv", "use", "alg", "kid"]);

    use gryt_core::server_pins::{Decision, Pins};
    let now_ms = crate::time::now_ms();
    let proof = first.proof("n", None, now_ms / 1000);
    assert!(matches!(Pins::default().evaluate("h", Some(&proof), "n", &[], now_ms).unwrap(), Decision::Pin { key_id, .. } if key_id == first.key_id));
    assert!(matches!(Pins::default().evaluate("h", Some(&proof), "other", &[], now_ms).unwrap(), Decision::Block(_)));
}

#[test]
fn a_broken_key_file_is_an_error_not_a_new_key() {
    let dir = key_dir("broken", Some(&json!({ "publicJwk": { "kty": "EC" } })));
    assert!(super::server_key::ServerKey::load(&dir).is_err());
}

#[test]
fn a_rotated_ts_key_is_followed_by_clients_pinned_to_either_older_key() {
    use super::server_key::{ServerKey, rotate};
    use gryt_core::server_pins::{Decision, Pins};
    let d = key_corpus();
    let dir = key_dir("rotate", Some(&d["file"]));
    let now_ms = crate::time::now_ms();
    let (from, to) = rotate(&dir, now_ms / 1000).unwrap();
    assert_eq!(from, str_of(&d["keyId"]));
    let k = ServerKey::load(&dir).unwrap();
    assert_eq!(k.key_id, to);
    assert_eq!(k.vouches.len(), 2);
    assert_eq!(k.vouches[0], d["file"]["vouches"][0]);

    let stored: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("server-identity-key.json")).unwrap()).unwrap();
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    let parts = |t: &Value| -> Vec<Value> { str_of(t).split('.').take(2).map(|p| serde_json::from_slice(&super::jws::b64url_decode(p).unwrap()).unwrap()).collect() };
    assert_eq!(keys(&stored), ["publicJwk", "privateJwk", "vouches"]);
    assert_eq!(keys(&stored["publicJwk"]), ["kty", "x", "y", "crv", "use", "alg", "kid"]);
    assert_eq!(keys(&stored["privateJwk"]), ["kty", "x", "y", "crv", "d"]);
    let (ts, ours) = (parts(&d["file"]["vouches"][0]), parts(&k.vouches[1]));
    for i in 0..2 {
        assert_eq!(keys(&ours[i]), keys(&ts[i]));
        assert_eq!(keys(&ours[i]["jwk"]), keys(&ts[i]["jwk"]));
    }
    assert_eq!(ours[0]["jwk"], d["file"]["publicJwk"]);
    assert_eq!(ours[1]["exp"].as_i64().unwrap() - ours[1]["iat"].as_i64().unwrap(), 180 * 86_400);

    let proof = k.proof("n", None, now_ms / 1000);
    let vouches: Vec<String> = k.vouches.iter().map(|v| str_of(v).to_string()).collect();
    for pinned in [&d["file"]["publicJwk"], &d["previous"]["jwk"]] {
        let mut pins = Pins::default();
        pins.apply("h", &Decision::Pin { key_id: str_of(&pinned["kid"]).into(), jwk: pinned.clone() }, now_ms);
        match pins.evaluate("h", Some(&proof), "n", &vouches, now_ms).unwrap() {
            Decision::Rotated { key_id, .. } => assert_eq!(key_id, to),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn rotation_keeps_the_last_sixteen_vouches() {
    let d = key_corpus();
    let mut file = d["file"].clone();
    file["vouches"] = (0..16).map(|i| Value::from(format!("v{i}"))).collect();
    let dir = key_dir("cap", Some(&file));
    super::server_key::rotate(&dir, 0).unwrap();
    let k = super::server_key::ServerKey::load(&dir).unwrap();
    assert_eq!(k.vouches.len(), 16);
    assert_eq!(k.vouches[0], "v1");
}
