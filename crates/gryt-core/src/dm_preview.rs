use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::identity::b64url;
use crate::push_rules::{preview_from_plain, Preview};
use crate::server_pins::base64url_decode;

const VERSION: u8 = 2;
const INFO: &str = "gryt-dm-preview-1";
const KEY_STATEMENT: &str = "gryt-dm-preview-key-1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DmPreview {
    pub t: String,
    pub b: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub o: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub m: Option<String>,
}

impl From<DmPreview> for Preview {
    fn from(p: DmPreview) -> Self {
        Preview { t: p.t, b: p.b, o: p.o, m: p.m, s: None, dm: false }
    }
}

pub struct DmPreviewKeyPair {
    pub private_key: [u8; 32],
    pub public_key: [u8; 32],
}

pub fn public_key(private_key: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*private_key)).to_bytes()
}

pub fn generate_key_pair(rng: &mut impl RngCore) -> DmPreviewKeyPair {
    let mut private_key = [0u8; 32];
    rng.fill_bytes(&mut private_key);
    DmPreviewKeyPair { private_key, public_key: public_key(&private_key) }
}

fn seal_key(shared: &[u8; 32], ephemeral: &[u8; 32], recipient: &[u8; 32]) -> [u8; 32] {
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&[&ephemeral[..], &recipient[..]].concat()), shared).expand(INFO.as_bytes(), &mut key).expect("32 bytes");
    key
}

fn aad(device_id: &str) -> Vec<u8> {
    format!("{INFO}|{device_id}").into_bytes()
}

pub fn seal_with(recipient_public_key: &[u8; 32], device_id: &str, preview: &DmPreview, ephemeral_private: [u8; 32], nonce: [u8; 12]) -> Option<String> {
    let secret = StaticSecret::from(ephemeral_private);
    let ephemeral = PublicKey::from(&secret).to_bytes();
    let shared = secret.diffie_hellman(&PublicKey::from(*recipient_public_key));
    if !shared.was_contributory() {
        return None;
    }
    let key = seal_key(shared.as_bytes(), &ephemeral, recipient_public_key);
    let plain = serde_json::to_vec(preview).expect("a preview serializes");
    let sealed = Aes256Gcm::new(&key.into()).encrypt(&nonce.into(), Payload { msg: &plain, aad: &aad(device_id) }).expect("AES-GCM seal");
    Some(b64url(&[&[VERSION][..], &ephemeral, &nonce, &sealed].concat()))
}

pub fn seal(recipient_public_key: &[u8; 32], device_id: &str, preview: &DmPreview) -> Option<String> {
    let (mut ephemeral, mut nonce) = ([0u8; 32], [0u8; 12]);
    OsRng.fill_bytes(&mut ephemeral);
    OsRng.fill_bytes(&mut nonce);
    seal_with(recipient_public_key, device_id, preview, ephemeral, nonce)
}

pub fn open(private_key: &[u8; 32], device_id: &str, blob: &str) -> Option<DmPreview> {
    let raw = base64url_decode(blob)?;
    if raw.len() < 1 + 32 + 12 + 16 || raw[0] != VERSION {
        return None;
    }
    let ephemeral: [u8; 32] = raw[1..33].try_into().ok()?;
    let shared = StaticSecret::from(*private_key).diffie_hellman(&PublicKey::from(ephemeral));
    if !shared.was_contributory() {
        return None;
    }
    let key = seal_key(shared.as_bytes(), &ephemeral, &public_key(private_key));
    let plain = Aes256Gcm::new(&key.into()).decrypt(raw[33..45].into(), Payload { msg: &raw[45..], aad: &aad(device_id) }).ok()?;
    preview_from_plain(crate::js::text_decode(&plain).as_bytes()).map(|p| DmPreview { t: p.t, b: p.b, o: p.o, m: p.m })
}

fn key_statement(device_id: &str, preview_public_key: &[u8]) -> Vec<u8> {
    [format!("{KEY_STATEMENT}|{device_id}|").as_bytes(), preview_public_key].concat()
}

pub fn sign_key(device_sign_key: &[u8; 32], device_id: &str, preview_public_key: &[u8; 32]) -> String {
    b64url(&SigningKey::from_bytes(device_sign_key).sign(&key_statement(device_id, preview_public_key)).to_bytes())
}

pub fn verify_key(device_signature_public_key: &[u8; 32], device_id: &str, preview_public_key: &[u8], signature: &str) -> bool {
    let Some(sig) = base64url_decode(signature).and_then(|s| <[u8; 64]>::try_from(s).ok()) else { return false };
    VerifyingKey::from_bytes(device_signature_public_key)
        .is_ok_and(|k| k.verify_strict(&key_statement(device_id, preview_public_key), &ed25519_dalek::Signature::from_bytes(&sig)).is_ok())
}
