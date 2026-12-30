use crate::lang::{Msg, msg, tr};
use crate::trf;
use std::collections::HashSet;

use base64::Engine as _;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::Value;

pub const MAX_PER_HOUR: usize = 3;
const HOUR_MS: i64 = 60 * 60 * 1000;

#[derive(Debug, Default)]
pub struct Shown {
    jtis: HashSet<String>,
    at: Vec<i64>,
}

pub fn jwks_url(identity_service: &str) -> String {
    format!("{}/.well-known/jwks.json", identity_service.trim_end_matches('/'))
}

pub fn keys_from(body: &[u8]) -> Vec<Value> {
    serde_json::from_slice::<Value>(body).ok().and_then(|v| v["keys"].as_array().cloned()).unwrap_or_default()
}

fn bytes(part: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok()
}

fn json(part: &str) -> Option<Value> {
    serde_json::from_slice(&bytes(part)?).ok()
}

pub fn check(ticket: &str, my_sub: &str, now_ms: i64, keys: &[Value], shown: &mut Shown) -> Option<String> {
    let [h, p, s] = ticket.split('.').collect::<Vec<_>>()[..] else { return None };
    let (header, payload) = (json(h)?, json(p)?);
    if header["typ"] != "gryt-approve+jwt" || header["alg"] != "ES256" || payload["purpose"] != "approve-ask" {
        return None;
    }
    if payload["sub"].as_str() != Some(my_sub) || payload["exp"].as_f64()? * 1000.0 < now_ms as f64 {
        return None;
    }
    let jti = payload["jti"].as_str().filter(|j| !j.is_empty() && !shown.jtis.contains(*j))?;
    let jwk = keys.iter().find(|k| k.get("kid") == header.get("kid"))?;
    let sec1 = [&[4u8][..], &bytes(jwk["x"].as_str()?)?, &bytes(jwk["y"].as_str()?)?].concat();
    let key = VerifyingKey::from_sec1_bytes(&sec1).ok()?;
    key.verify(format!("{h}.{p}").as_bytes(), &Signature::from_slice(&bytes(s)?).ok()?).ok()?;
    shown.at.retain(|t| now_ms - t < HOUR_MS);
    if shown.at.len() >= MAX_PER_HOUR {
        return None;
    }
    shown.jtis.insert(jti.to_string());
    shown.at.push(now_ms);
    Some(payload["deviceType"].as_str().filter(|d| !d.is_empty()).unwrap_or(tr("device")).to_string())
}

pub fn prompt_title(device_type: &str) -> String {
    if device_type.starts_with(|c: char| "aeiouAEIOU".contains(c)) {
        trf!("An {device} wants to be approved", device = device_type)
    } else {
        trf!("A {device} wants to be approved", device = device_type)
    }
}

// The prompt's icon: a phone for these, a monitor for the rest, as approvePromptToast.tsx.
pub fn is_phone(device_type: &str) -> bool {
    let t = device_type.to_lowercase();
    ["phone", "android", "ipad"].iter().any(|w| t.contains(w))
}

pub const PROMPT_BODY: Msg = msg("Signed in to your account just now. Only approve it if it\u{2019}s in front of you: you\u{2019}ll type the code it shows.");
pub const NOT_ME: Msg = msg("Not me");
pub const APPROVE: Msg = msg("Approve");

pub const NOT_ME_TITLE: Msg = msg("That wasn\u{2019}t you?");
pub const NOT_ME_BODY: Msg = msg("You said you don\u{2019}t know that device. Most likely someone else has your password. The device didn\u{2019}t get your key, so it can\u{2019}t read your messages. Change your password so it can\u{2019}t sign in again.");
pub const LATER: Msg = msg("Later");
pub const CHANGE_PASSWORD: Msg = msg("Change password");

pub const DENIED_TITLE: Msg = msg("Your other device said no");
pub const DENIED_BODY: Msg = msg("One of your devices answered \u{201c}Not me\u{201d}, so this one wasn\u{2019}t approved. Your DMs stay locked here. Servers and calls still work.");
pub const DENIED_MISTAKE: Msg = msg("Pressed it by mistake? Ask again.");
pub const USE_WORDS: Msg = msg("Use your 24 words instead");
pub const CLOSE: Msg = msg("Close");
pub const ASK_AGAIN: Msg = msg("Ask again");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{b64url, Identity};
    use serde_json::json;

    fn ticket(key: &Identity, header: Value, payload: Value) -> String {
        key.sign_jws_with_header(&header.to_string(), &payload.to_string())
    }

    #[test]
    fn a_ticket_is_shown_once_when_real_mine_and_fresh() {
        let service = Identity::generate();
        let jwk = service.public_jwk();
        let keys = vec![json!({ "kid": "k1", "kty": "EC", "crv": "P-256", "x": jwk.x, "y": jwk.y })];
        let header = json!({ "typ": "gryt-approve+jwt", "alg": "ES256", "kid": "k1" });
        let payload = |jti: &str, sub: &str, exp: i64| json!({ "purpose": "approve-ask", "sub": sub, "exp": exp, "jti": jti, "deviceType": "iPhone" });
        let now = 1_000_000_000;
        let mut shown = Shown::default();

        let good = ticket(&service, header.clone(), payload("a", "u1", 1_000_100));
        assert_eq!(check(&good, "u1", now, &keys, &mut shown).as_deref(), Some("iPhone"));
        assert_eq!(check(&good, "u1", now, &keys, &mut shown), None, "seen before");
        assert_eq!(check(&ticket(&service, header.clone(), payload("b", "u2", 1_000_100)), "u1", now, &keys, &mut shown), None, "another account");
        assert_eq!(check(&ticket(&service, header.clone(), payload("c", "u1", 999_999)), "u1", now, &keys, &mut shown), None, "expired");
        assert_eq!(check(&ticket(&Identity::generate(), header.clone(), payload("d", "u1", 1_000_100)), "u1", now, &keys, &mut shown), None, "not the service's key");
        assert_eq!(check(&ticket(&service, json!({ "typ": "JWT", "alg": "ES256", "kid": "k1" }), payload("e", "u1", 1_000_100)), "u1", now, &keys, &mut shown), None);
        let forged = format!("{}.{}.{}", b64url(header.to_string().as_bytes()), b64url(payload("f", "u1", 1_000_100).to_string().as_bytes()), good.rsplit('.').next().unwrap());
        assert_eq!(check(&forged, "u1", now, &keys, &mut shown), None, "signature from another ticket");

        let no_type = ticket(&service, header.clone(), json!({ "purpose": "approve-ask", "sub": "u1", "exp": 1_000_100, "jti": "g" }));
        assert_eq!(check(&no_type, "u1", now, &keys, &mut shown).as_deref(), Some("device"));
        assert_eq!(check(&ticket(&service, header.clone(), payload("h", "u1", 1_000_100)), "u1", now, &keys, &mut shown).as_deref(), Some("iPhone"));
        assert_eq!(check(&ticket(&service, header.clone(), payload("i", "u1", 1_000_100)), "u1", now, &keys, &mut shown), None, "three an hour");
        assert!(check(&ticket(&service, header, payload("i", "u1", 9_000_000)), "u1", now + HOUR_MS, &keys, &mut shown).is_some());
    }

    #[test]
    fn the_prompt_reads_like_gryts() {
        assert_eq!(prompt_title("iPhone"), "An iPhone wants to be approved");
        assert_eq!(prompt_title("Mac"), "A Mac wants to be approved");
        assert!(is_phone("iPhone") && is_phone("Android phone") && is_phone("iPad"));
        assert!(!is_phone("Mac") && !is_phone("Windows PC"));
        assert_eq!(keys_from(br#"{"keys":[{"kid":"a"}]}"#).len(), 1);
        assert!(keys_from(b"nope").is_empty());
        assert_eq!(jwks_url("https://id.example/"), "https://id.example/.well-known/jwks.json");
    }
}
