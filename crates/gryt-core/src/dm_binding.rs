//! `@gryt/crypto`'s `dm-key-binding.ts`: a JWT, signed by the identity a member joined
//! with, saying "this DM key is mine on this server". Checks run in the TS order, so a
//! bad binding gives the same reason.

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::Value;

use crate::identity::{b64url, Identity, PublicJwk};

pub const ISSUER: &str = "gryt:dm-key";

#[derive(Debug, Clone, PartialEq)]
pub struct Verified {
    pub dm_public_key: [u8; 32],
    pub identity_thumbprint: String,
    pub scope: String,
    pub signed_at: f64,
}

pub fn sign(identity: &Identity, dm_public_key: &[u8; 32], scope: &str, now: i64) -> String {
    let header = format!(r#"{{"alg":"ES256","typ":"JWT","jwk":{}}}"#, identity.public_jwk().to_json());
    let payload = serde_json::json!({ "iss": ISSUER, "scope": scope, "dm": b64url(dm_public_key), "iat": now });
    let input = format!("{}.{}", b64url(header.as_bytes()), b64url(payload.to_string().as_bytes()));
    format!("{input}.{}", b64url(&identity.sign_es256(input.as_bytes())))
}

fn unb64(s: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

pub fn verify(binding: &str, expected_scope: &str) -> Result<Verified, String> {
    let parts: Vec<&str> = binding.split('.').collect();
    if parts.len() != 3 {
        return Err("A DM key binding is a compact JWT with three parts.".into());
    }
    let json = |p: &str| unb64(p).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let (Some(header), Some(payload)) = (json(parts[0]), json(parts[1])) else {
        return Err("That DM key binding is not readable.".into());
    };
    if header.get("alg").and_then(Value::as_str) != Some("ES256") || header.get("typ").and_then(Value::as_str) != Some("JWT") {
        return Err("A DM key binding is ES256, and this one says otherwise.".into());
    }
    let jwk = match header.get("jwk") {
        Some(j @ (Value::Object(_) | Value::Array(_))) => j,
        _ => return Err("That DM key binding carries no key to check it with.".into()),
    };
    if jwk.as_object().is_some_and(|o| o.contains_key("d")) {
        return Err("That DM key binding carries private key material.".into());
    }
    if payload.get("iss").and_then(Value::as_str) != Some(ISSUER) {
        return Err(format!("A DM key binding is issued by {ISSUER}."));
    }
    if payload.get("scope").and_then(Value::as_str) != Some(expected_scope) {
        return Err("That DM key binding was signed for a different server.".into());
    }
    let (Some(dm), Some(signed_at)) = (payload.get("dm").and_then(Value::as_str), payload.get("iat").and_then(Value::as_f64)) else {
        return Err("That DM key binding is missing a key or a time.".into());
    };
    let text = |k: &str| jwk.get(k).and_then(Value::as_str);
    if text("kty") != Some("EC") || text("crv") != Some("P-256") {
        return Err("A DM key binding is signed with a P-256 key.".into());
    }
    let (Some(x), Some(y)) = (text("x"), text("y")) else {
        return Err("That DM key binding's key has no coordinates.".into());
    };
    let (xb, yb) = (unb64(x).unwrap_or_default(), unb64(y).unwrap_or_default());
    if xb.len() != 32 || yb.len() != 32 {
        return Err("A P-256 coordinate is 32 bytes.".into());
    }
    let signature = unb64(parts[2]).unwrap_or_default();
    if signature.len() != 64 {
        return Err("A DM key binding's signature is 64 bytes.".into());
    }
    let point: Vec<u8> = [&[0x04u8][..], &xb, &yb].concat();
    let checks = VerifyingKey::from_sec1_bytes(&point).ok().zip(Signature::from_slice(&signature).ok()).is_some_and(|(key, sig)| {
        key.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig).is_ok()
    });
    if !checks {
        return Err("That DM key binding's signature does not check out.".into());
    }
    let dm = unb64(dm).unwrap_or_default();
    let dm_public_key: [u8; 32] =
        dm.as_slice().try_into().map_err(|_| format!("A DM public key is 32 bytes, and this one is {}.", dm.len()))?;
    let thumbprint = PublicJwk { crv: "P-256".into(), kty: "EC".into(), x: x.into(), y: y.into() }.thumbprint();
    Ok(Verified { dm_public_key, identity_thumbprint: thumbprint, scope: expected_scope.into(), signed_at })
}
