use serde_json::Value;

use crate::binding_pop;
use crate::identity::{b64url, Identity, PublicJwk};
use crate::seed::{assert_usable_seed, hkdf_sha256};
use crate::server_pins::base64url_decode;

const DERIVATION_SALT: &str = "gryt-mls-person-v1";
pub const ISSUER: &str = "gryt:mls-person-key";

pub struct PersonKeyPair {
    pub private_key: [u8; 32],
    pub public_key: [u8; 32],
}

pub fn derive(seed: &[u8], scope: &str) -> Result<PersonKeyPair, String> {
    assert_usable_seed(seed)?;
    let mut private_key = [0u8; 32];
    private_key.copy_from_slice(&hkdf_sha256(seed, DERIVATION_SALT.as_bytes(), scope.as_bytes(), 32));
    let public_key = ed25519_dalek::SigningKey::from_bytes(&private_key).verifying_key().to_bytes();
    Ok(PersonKeyPair { private_key, public_key })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verified {
    pub person_public_key: [u8; 32],
    pub identity_thumbprint: String,
    pub scope: String,
    pub signed_at: f64,
    pub proven: bool,
    pub prev: Option<String>,
}

pub fn sign_binding(identity: &Identity, person_public_key: &[u8; 32], scope: &str, now: i64) -> String {
    signed(identity, person_public_key, scope, now, "")
}

pub fn sign_proven_binding(identity: &Identity, person: &PersonKeyPair, scope: &str, sub: &str, prev: Option<&str>, now: i64) -> Result<String, String> {
    let message = binding_pop::message(binding_pop::PERSON_POP_CONTEXT, scope, sub, &identity.public_jwk().thumbprint(), now as f64, prev)?;
    let pop = ed25519_dalek::Signer::sign(&ed25519_dalek::SigningKey::from_bytes(&person.private_key), &message).to_bytes();
    Ok(signed(identity, &person.public_key, scope, now, &binding_pop::proof_json(sub, prev, &pop)))
}

fn signed(identity: &Identity, person_public_key: &[u8; 32], scope: &str, now: i64, proof: &str) -> String {
    let header = format!(r#"{{"alg":"ES256","typ":"JWT","jwk":{}}}"#, identity.public_jwk().to_json());
    let payload = format!(r#"{{"iss":"{ISSUER}","scope":{},"person":"{}","iat":{now}{proof}}}"#, serde_json::Value::from(scope), b64url(person_public_key));
    let input = format!("{}.{}", b64url(header.as_bytes()), b64url(payload.as_bytes()));
    format!("{input}.{}", b64url(&identity.sign_es256(input.as_bytes())))
}

fn decode(s: &str) -> Result<Vec<u8>, String> {
    base64url_decode(s).ok_or_else(|| "Not base64url".to_string())
}

pub fn verify_binding(binding: &str, expected_scope: &str, member: Option<&str>) -> Result<Verified, String> {
    let parts: Vec<&str> = binding.split('.').collect();
    if parts.len() != 3 {
        return Err("A person key binding is a compact JWT with three parts.".into());
    }
    let json = |p: &str| base64url_decode(p).and_then(|b| serde_json::from_str::<Value>(&crate::js::text_decode(&b)).ok());
    let (Some(header), Some(payload)) = (json(parts[0]), json(parts[1])) else {
        return Err("That person key binding is not readable.".into());
    };
    if header.get("alg").and_then(Value::as_str) != Some("ES256") || header.get("typ").and_then(Value::as_str) != Some("JWT") {
        return Err("A person key binding is ES256, and this one says otherwise.".into());
    }
    let jwk = match header.get("jwk") {
        Some(j @ (Value::Object(_) | Value::Array(_))) => j,
        _ => return Err("That person key binding carries no key.".into()),
    };
    if jwk.as_object().is_some_and(|o| o.contains_key("d")) {
        return Err("That person key binding carries private key material.".into());
    }
    let text = |k: &str| jwk.get(k).and_then(Value::as_str);
    let (Some("EC"), Some("P-256"), Some(x), Some(y)) = (text("kty"), text("crv"), text("x"), text("y")) else {
        return Err("A person key binding is signed with a P-256 key.".into());
    };
    if payload.get("iss").and_then(Value::as_str) != Some(ISSUER) {
        return Err(format!("A person key binding is issued by {ISSUER}."));
    }
    if payload.get("scope").and_then(Value::as_str) != Some(expected_scope) {
        return Err("That person key binding was signed for a different server.".into());
    }
    let (Some(person), Some(signed_at)) = (payload.get("person").and_then(Value::as_str), payload.get("iat").and_then(Value::as_f64)) else {
        return Err("That person key binding is missing a key or a time.".into());
    };
    let (xb, yb, sig) = (decode(x)?, decode(y)?, decode(parts[2])?);
    if xb.len() != 32 || yb.len() != 32 || sig.len() != 64 {
        return Err("That person key binding's key or signature is the wrong length.".into());
    }
    let point: Vec<u8> = [&[0x04u8][..], &xb, &yb].concat();
    if !crate::dm_binding::es256_valid(&point, format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig) {
        return Err("That person key binding's signature does not check out.".into());
    }
    let person_public_key: [u8; 32] = decode(person)?.try_into().map_err(|_| "A person key is 32 bytes.".to_string())?;
    let thumbprint = PublicJwk { crv: "P-256".into(), kty: "EC".into(), x: x.into(), y: y.into() }.thumbprint();
    let proven = binding_pop::check(&payload, binding_pop::PERSON_POP_CONTEXT, &thumbprint, member, |m, s| binding_pop::ed25519_verify(&person_public_key, m, s))?;
    let prev = binding_pop::proven_prev(&payload, proven);
    Ok(Verified { person_public_key, identity_thumbprint: thumbprint, scope: expected_scope.into(), signed_at, proven, prev })
}
