//! `@gryt/crypto`'s `mls-device-certificate.ts` and `mls-authentication.ts`: the person
//! key's signature over one device's MLS leaf key. It's the identity bytes of that leaf's
//! `basic` credential, and a leaf whose certificate doesn't hold up is refused.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};

use crate::identity::b64url;
use crate::server_pins::base64url_decode;

const SIGNATURE_CONTEXT: &str = "gryt-mls-device-certificate-v1";
const FORMAT_VERSION: u8 = 1;
const DEVICE_ID_BYTES: usize = 16;
pub const MAX_DEVICE_NAME_BYTES: usize = 64;
const MAX_SCOPE_BYTES: usize = 1024;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceCertificate {
    pub scope: String,
    pub person_public_key: [u8; 32],
    pub leaf_signature_key: [u8; 32],
    pub device_id: String,
    pub device_name: String,
    pub signed_at: u64,
}

fn encode_body(c: &DeviceCertificate) -> Result<Vec<u8>, String> {
    let (scope, name) = (c.scope.as_bytes(), c.device_name.as_bytes());
    if scope.is_empty() || scope.len() > MAX_SCOPE_BYTES {
        return Err("That scope is empty or too long.".into());
    }
    if name.is_empty() || name.len() > MAX_DEVICE_NAME_BYTES {
        return Err(format!("A device name is 1 to {MAX_DEVICE_NAME_BYTES} bytes of UTF-8."));
    }
    let device_id = base64url_decode(&c.device_id).ok_or("Not base64url")?;
    if device_id.len() != DEVICE_ID_BYTES || b64url(&device_id) != c.device_id {
        return Err(format!("A device id is {DEVICE_ID_BYTES} bytes, as unpadded base64url."));
    }
    if c.signed_at > MAX_SAFE_INTEGER {
        return Err("A certificate time is a whole number of seconds.".into());
    }
    let mut out = vec![FORMAT_VERSION];
    out.extend_from_slice(&(scope.len() as u16).to_be_bytes());
    out.extend_from_slice(scope);
    out.extend_from_slice(&c.person_public_key);
    out.extend_from_slice(&c.leaf_signature_key);
    out.extend_from_slice(&device_id);
    out.push(name.len() as u8);
    out.extend_from_slice(name);
    out.extend_from_slice(&c.signed_at.to_be_bytes());
    Ok(out)
}

pub fn sign(person_private_key: &[u8; 32], scope: &str, leaf_signature_key: &[u8; 32], device_id: &str, device_name: &str, now: u64) -> Result<Vec<u8>, String> {
    let key = SigningKey::from_bytes(person_private_key);
    let body = encode_body(&DeviceCertificate {
        scope: scope.into(),
        person_public_key: key.verifying_key().to_bytes(),
        leaf_signature_key: *leaf_signature_key,
        device_id: device_id.into(),
        device_name: device_name.into(),
        signed_at: now,
    })?;
    let signature = key.sign(&[SIGNATURE_CONTEXT.as_bytes(), &body].concat());
    Ok([body, signature.to_bytes().to_vec()].concat())
}

pub fn read(bytes: &[u8], expected_scope: &str) -> Result<DeviceCertificate, String> {
    let at = std::cell::Cell::new(0usize);
    let take = |n: usize| -> Result<&[u8], String> {
        let out = bytes.get(at.get()..at.get() + n).ok_or("That device certificate is cut short.")?;
        at.set(at.get() + n);
        Ok(out)
    };
    if take(1)?[0] != FORMAT_VERSION {
        return Err("That device certificate is a format this version can't read.".into());
    }
    let scope_len = u16::from_be_bytes(take(2)?.try_into().unwrap()) as usize;
    if scope_len == 0 || scope_len > MAX_SCOPE_BYTES {
        return Err("That device certificate's scope is empty or too long.".into());
    }
    let utf8 = |b: &[u8]| String::from_utf8(b.to_vec()).map_err(|_| "The encoded data was not valid for encoding utf-8".to_string());
    let scope = utf8(take(scope_len)?)?;
    let person_public_key: [u8; 32] = take(32)?.try_into().unwrap();
    let leaf_signature_key: [u8; 32] = take(32)?.try_into().unwrap();
    let device_id = b64url(take(DEVICE_ID_BYTES)?);
    let name_len = take(1)?[0] as usize;
    if name_len == 0 || name_len > MAX_DEVICE_NAME_BYTES {
        return Err("That device certificate's name is empty or too long.".into());
    }
    let device_name = utf8(take(name_len)?)?;
    let signed_at = u64::from_be_bytes(take(8)?.try_into().unwrap());
    let body_len = at.get();
    let signature: [u8; 64] = take(64)?.try_into().unwrap();
    if at.get() != bytes.len() {
        return Err("That device certificate has bytes after the signature.".into());
    }
    if scope != expected_scope {
        return Err("That device certificate was signed for a different server.".into());
    }
    let signed = [SIGNATURE_CONTEXT.as_bytes(), &bytes[..body_len]].concat();
    let ok = VerifyingKey::from_bytes(&person_public_key)
        .is_ok_and(|key| key.verify_strict(&signed, &ed25519_dalek::Signature::from_bytes(&signature)).is_ok());
    if !ok {
        return Err("That device certificate's signature does not check out.".into());
    }
    if signed_at > MAX_SAFE_INTEGER {
        return Err("That device certificate's time is out of range.".into());
    }
    Ok(DeviceCertificate { scope, person_public_key, leaf_signature_key, device_id, device_name, signed_at })
}

/// `createMlsAuthenticationService`'s check: a `basic` credential whose identity is a
/// certificate for this server, for this leaf's signature key, from a person key we trust.
pub fn credential_trusted(identity: &[u8], signature_public_key: &[u8], scope: &str, trust: impl Fn(&DeviceCertificate) -> bool) -> bool {
    read(identity, scope).is_ok_and(|c| c.leaf_signature_key.as_slice() == signature_public_key && trust(&c))
}
