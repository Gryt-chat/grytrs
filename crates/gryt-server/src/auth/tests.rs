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
                let v = Verifier { trusted_issuers: trusted, ca_keys: ca_keys.clone() };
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
    let v = Verifier { trusted_issuers: vec!["https://id.gryt.chat".into()], ca_keys: bundled_ca_keys() };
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
    let nonce = c.create("sock", "chat.test", "Kari", None, None);
    assert_eq!(nonce.len(), 43);
    assert_ne!(c.create("other", "chat.test", "Kari", None, None), nonce);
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
