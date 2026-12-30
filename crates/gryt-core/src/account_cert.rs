use crate::lang::tr;
use serde_json::{json, Value};

use crate::identity::{Identity, PublicJwk};

pub const PROOF_SCOPE: &str = "gryt:account-cert";
const RENEW_BEFORE_SECS: i64 = 24 * 3600;

pub fn certificate_url(identity_service: &str) -> String {
    format!("{}/api/v1/certificate", identity_service.trim_end_matches('/'))
}

fn jwk_json(jwk: &PublicJwk) -> Value {
    json!({ "kty": jwk.kty, "crv": jwk.crv, "x": jwk.x, "y": jwk.y })
}

pub fn proof(seed_key: &Identity, sub: &str, account_jwk: &PublicJwk, iat: i64) -> String {
    let header = json!({ "jwk": jwk_json(seed_key.public_jwk()), "alg": "ES256", "typ": "JWT" });
    let claims = json!({ "sub": sub, "cnf": account_jwk.thumbprint(), "iat": iat });
    seed_key.sign_jws_with_header(&header.to_string(), &claims.to_string())
}

pub fn account_key_proof(account_key: &Identity, binding: &str, iat: i64) -> String {
    let header = json!({ "alg": "ES256", "typ": "JWT", "jwk": jwk_json(account_key.public_jwk()) });
    account_key.sign_jws_with_header(&header.to_string(), &json!({ "binding": binding, "iat": iat }).to_string())
}

pub fn request_body(account_jwk: &PublicJwk, proof: &str, device: &str, device_type: &str) -> Value {
    json!({ "jwk": jwk_json(account_jwk), "proof": proof, "device": device, "deviceType": device_type })
}

pub fn account_key_url(identity_service: &str, path: &str) -> String {
    format!("{}/api/v1/account-key/{path}", identity_service.trim_end_matches('/'))
}

pub fn account_key_body(account_jwk: &PublicJwk, proof: &str, device: &str) -> Value {
    json!({ "jwk": jwk_json(account_jwk), "proof": proof, "device": device })
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Certificate {
    pub token: String,
    pub sub: String,
    pub exp: i64,
    pub x: String,
    pub y: String,
}

impl Certificate {
    pub fn from_response(body: &Value) -> Result<Certificate, String> {
        let token = body.get("certificate").and_then(Value::as_str).ok_or(tr("The identity service gave no certificate."))?;
        let claims = crate::oidc::claims(token).ok_or(tr("The identity service's certificate couldn't be read."))?;
        let s = |v: &Value| v.as_str().map(str::to_string);
        Ok(Certificate {
            token: token.to_string(),
            sub: s(&claims["sub"]).ok_or(tr("The certificate names no account."))?,
            exp: claims["exp"].as_i64().ok_or(tr("The certificate has no expiry."))?,
            x: s(&claims["jwk"]["x"]).ok_or(tr("The certificate carries no key."))?,
            y: s(&claims["jwk"]["y"]).ok_or(tr("The certificate carries no key."))?,
        })
    }

    pub fn usable(&self, signed_in_sub: &str, held: &PublicJwk, now_secs: i64) -> bool {
        self.sub == signed_in_sub && self.x == held.x && self.y == held.y && self.exp - now_secs > RENEW_BEFORE_SECS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_key_calls_go_to_their_path_with_the_jwk_and_proof() {
        assert_eq!(account_key_url("https://id.gryt.chat/", "reset/cancel"), "https://id.gryt.chat/api/v1/account-key/reset/cancel");
        let key = Identity::generate();
        let body = account_key_body(key.public_jwk(), "p", "sealed");
        assert_eq!(body["proof"], "p");
        assert_eq!(body["device"], "sealed");
        assert_eq!(body["jwk"]["x"], json!(key.public_jwk().x));
        assert!(body["jwk"].get("d").is_none());
    }
    use crate::identity::{b64url, jws_parts};
    use p256::ecdsa::signature::Verifier;

    #[test]
    fn a_dm_key_proof_is_the_binding_signed_by_the_same_account_key_the_app_derives() {
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8 + 1);
        let key = crate::seed::local_identity(&seed, PROOF_SCOPE).unwrap();
        assert_eq!(key.public_jwk().x, "lD38tRUhOFSCPzJima4c-MMrG7X4VfAWAN-hkWLltso");
        let token = account_key_proof(&key, "b.i.nd", 1_700_000_000);
        let (header, payload, _) = jws_parts(&token).unwrap();
        let header: Value = serde_json::from_str(&header).unwrap();
        assert_eq!((header["alg"].clone(), header["jwk"]["y"].clone()), (json!("ES256"), json!("xYwjmUlE4kMRNlSRM5j4F-tC7dfA5tK7n1ywxV8ThiE")));
        assert_eq!(serde_json::from_str::<Value>(&payload).unwrap(), json!({ "binding": "b.i.nd", "iat": 1_700_000_000 }));
    }

    #[test]
    fn the_proof_binds_the_account_key_to_the_seed_key() {
        let seed = crate::seed::generate_seed();
        let seed_key = crate::seed::local_identity(&seed, PROOF_SCOPE).unwrap();
        let account = Identity::generate();
        let token = proof(&seed_key, "user-1", account.public_jwk(), 1_700_000_000);
        let (header, payload, sig) = jws_parts(&token).unwrap();
        let header: Value = serde_json::from_str(&header).unwrap();
        let payload: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(header["alg"], "ES256");
        assert_eq!(header["jwk"]["x"], seed_key.public_jwk().x);
        assert!(header["jwk"].get("d").is_none());
        assert_eq!(payload, json!({ "sub": "user-1", "cnf": account.public_jwk().thumbprint(), "iat": 1_700_000_000 }));
        let signing_input = token.rsplit_once('.').unwrap().0;
        let sec1 = [vec![4u8], b64url_bytes(&seed_key.public_jwk().x), b64url_bytes(&seed_key.public_jwk().y)].concat();
        let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(&sec1).unwrap();
        let sig = p256::ecdsa::Signature::from_slice(&sig).unwrap();
        assert!(key.verify(signing_input.as_bytes(), &sig).is_ok());
        let body = request_body(account.public_jwk(), &token, "sealed", "Mac");
        assert!(body["jwk"].get("d").is_none() && body["deviceType"] == "Mac" && body["device"] == "sealed");
    }

    fn b64url_bytes(s: &str) -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s).unwrap()
    }

    #[test]
    fn a_certificate_fits_its_account_its_key_and_its_time() {
        let account = Identity::generate();
        let jwk = account.public_jwk().clone();
        let claims = json!({ "iss": "https://id.gryt.chat", "sub": "user-1", "exp": 2_000_000, "jwk": { "kty": "EC", "crv": "P-256", "x": jwk.x, "y": jwk.y } });
        let token = format!("h.{}.s", b64url(claims.to_string().as_bytes()));
        let cert = Certificate::from_response(&json!({ "certificate": token })).unwrap();
        assert_eq!(cert.sub, "user-1");
        assert!(cert.usable("user-1", &jwk, 1_000_000));
        assert!(!cert.usable("user-2", &jwk, 1_000_000));
        assert!(!cert.usable("user-1", Identity::generate().public_jwk(), 1_000_000));
        assert!(!cert.usable("user-1", &jwk, 2_000_000 - 3600));
        assert!(Certificate::from_response(&json!({})).is_err());
    }

    #[test]
    fn an_account_assertion_speaks_for_the_certificates_sub() {
        let account = Identity::generate().with_subject("user-1".into());
        let (_, payload, _) = jws_parts(&account.assertion("chat.example", "n1").unwrap()).unwrap();
        let payload: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!((payload["iss"].as_str(), payload["sub"].as_str()), (Some("user-1"), Some("user-1")));
    }
}
