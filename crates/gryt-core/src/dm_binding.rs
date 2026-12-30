use crate::lang::tr;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use rand_core::{OsRng, RngCore};
use serde_json::Value;

use crate::binding_pop;
use crate::identity::{b64url, Identity, PublicJwk};
use crate::seed::DmKeyPair;

pub const ISSUER: &str = "gryt:dm-key";

#[derive(Debug, Clone, PartialEq)]
pub struct Verified {
    pub dm_public_key: [u8; 32],
    pub identity_thumbprint: String,
    pub scope: String,
    pub signed_at: f64,
    pub proven: bool,
    pub prev: Option<String>,
}

pub fn sign(identity: &Identity, dm_public_key: &[u8; 32], scope: &str, now: i64) -> String {
    signed(identity, dm_public_key, scope, now, "")
}

pub fn sign_proven(identity: &Identity, dm: &DmKeyPair, scope: &str, sub: &str, prev: Option<&str>, now: i64) -> Result<String, String> {
    let message = binding_pop::message(binding_pop::DM_POP_CONTEXT, scope, sub, &identity.public_jwk().thumbprint(), now as f64, prev)?;
    let mut random = [0u8; 64];
    OsRng.fill_bytes(&mut random);
    let pop = binding_pop::xeddsa_sign(&dm.private_key, &message, &random);
    Ok(signed(identity, &dm.public_key, scope, now, &binding_pop::proof_json(sub, prev, &pop)))
}

fn signed(identity: &Identity, dm_public_key: &[u8; 32], scope: &str, now: i64, proof: &str) -> String {
    let header = format!(r#"{{"alg":"ES256","typ":"JWT","jwk":{}}}"#, identity.public_jwk().to_json());
    let payload = format!(r#"{{"iss":"{ISSUER}","scope":{},"dm":"{}","iat":{now}{proof}}}"#, serde_json::Value::from(scope), b64url(dm_public_key));
    let input = format!("{}.{}", b64url(header.as_bytes()), b64url(payload.as_bytes()));
    format!("{input}.{}", b64url(&identity.sign_es256(input.as_bytes())))
}

use crate::server_pins::base64url_decode as unb64;

pub fn es256_valid(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    VerifyingKey::from_sec1_bytes(public_key).ok().zip(Signature::from_slice(signature).ok()).is_some_and(|(key, sig)| key.verify(message, &sig).is_ok())
}

pub fn verify(binding: &str, expected_scope: &str, member: Option<&str>) -> Result<Verified, String> {
    let parts: Vec<&str> = binding.split('.').collect();
    if parts.len() != 3 {
        return Err(tr("A DM key binding is a compact JWT with three parts.").into());
    }
    let json = |p: &str| unb64(p).and_then(|b| serde_json::from_str::<Value>(&crate::js::text_decode(&b)).ok());
    let (Some(header), Some(payload)) = (json(parts[0]), json(parts[1])) else {
        return Err(tr("That DM key binding is not readable.").into());
    };
    if header.get("alg").and_then(Value::as_str) != Some("ES256") || header.get("typ").and_then(Value::as_str) != Some("JWT") {
        return Err(tr("A DM key binding is ES256, and this one says otherwise.").into());
    }
    let jwk = match header.get("jwk") {
        Some(j @ (Value::Object(_) | Value::Array(_))) => j,
        _ => return Err(tr("That DM key binding carries no key to check it with.").into()),
    };
    if jwk.as_object().is_some_and(|o| o.contains_key("d")) {
        return Err(tr("That DM key binding carries private key material.").into());
    }
    if payload.get("iss").and_then(Value::as_str) != Some(ISSUER) {
        return Err(format!("A DM key binding is issued by {ISSUER}."));
    }
    if payload.get("scope").and_then(Value::as_str) != Some(expected_scope) {
        return Err(tr("That DM key binding was signed for a different server.").into());
    }
    let (Some(dm), Some(signed_at)) = (payload.get("dm").and_then(Value::as_str), payload.get("iat").and_then(Value::as_f64)) else {
        return Err(tr("That DM key binding is missing a key or a time.").into());
    };
    let text = |k: &str| jwk.get(k).and_then(Value::as_str);
    if text("kty") != Some("EC") || text("crv") != Some("P-256") {
        return Err(tr("A DM key binding is signed with a P-256 key.").into());
    }
    let (Some(x), Some(y)) = (text("x"), text("y")) else {
        return Err(tr("That DM key binding's key has no coordinates.").into());
    };
    let not_b64 = || "Not base64url".to_string();
    let (xb, yb) = (unb64(x).ok_or_else(not_b64)?, unb64(y).ok_or_else(not_b64)?);
    if xb.len() != 32 || yb.len() != 32 {
        return Err(tr("A P-256 coordinate is 32 bytes.").into());
    }
    let signature = unb64(parts[2]).ok_or_else(not_b64)?;
    if signature.len() != 64 {
        return Err(tr("A DM key binding's signature is 64 bytes.").into());
    }
    let point: Vec<u8> = [&[0x04u8][..], &xb, &yb].concat();
    if !es256_valid(&point, format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature) {
        return Err(tr("That DM key binding's signature does not check out.").into());
    }
    let dm = unb64(dm).ok_or_else(not_b64)?;
    let dm_public_key: [u8; 32] =
        dm.as_slice().try_into().map_err(|_| format!("A DM public key is 32 bytes, and this one is {}.", dm.len()))?;
    let thumbprint = PublicJwk { crv: "P-256".into(), kty: "EC".into(), x: x.into(), y: y.into() }.thumbprint();
    let proven = binding_pop::check(&payload, binding_pop::DM_POP_CONTEXT, &thumbprint, member, |m, s| binding_pop::xeddsa_verify(&dm_public_key, m, s))?;
    let prev = binding_pop::proven_prev(&payload, proven);
    Ok(Verified { dm_public_key, identity_thumbprint: thumbprint, scope: expected_scope.into(), signed_at, proven, prev })
}
