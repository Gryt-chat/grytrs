use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use ed25519_dalek::{Signer, SigningKey};
use hkdf::Hkdf;
use rand_core::RngCore;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::identity::b64url;
use crate::push_rules::{preview_from_plain, Preview};
use crate::server_pins::base64url_decode;

const VERSION: u8 = 2;
const INFO: &str = "gryt-dm-preview-1";
const KEY_STATEMENT: &str = "gryt-dm-preview-key-1";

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

pub fn sign_key(device_sign_key: &[u8; 32], device_id: &str, preview_public_key: &[u8; 32]) -> String {
    let mut statement = format!("{KEY_STATEMENT}|{device_id}|").into_bytes();
    statement.extend_from_slice(preview_public_key);
    b64url(&SigningKey::from_bytes(device_sign_key).sign(&statement).to_bytes())
}

pub fn open(private_key: &[u8; 32], device_id: &str, blob: &str) -> Option<Preview> {
    let raw = base64url_decode(blob)?;
    if raw.len() < 1 + 32 + 12 + 16 || raw[0] != VERSION {
        return None;
    }
    let ephemeral: [u8; 32] = raw[1..33].try_into().ok()?;
    let shared = StaticSecret::from(*private_key).diffie_hellman(&PublicKey::from(ephemeral));
    if !shared.was_contributory() {
        return None;
    }
    let mut salt = ephemeral.to_vec();
    salt.extend_from_slice(&public_key(private_key));
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes()).expand(INFO.as_bytes(), &mut key).ok()?;
    let nonce: [u8; 12] = raw[33..45].try_into().ok()?;
    let aad = format!("{INFO}|{device_id}");
    let plain = Aes256Gcm::new(&key.into()).decrypt(&nonce.into(), Payload { msg: &raw[45..], aad: aad.as_bytes() }).ok()?;
    preview_from_plain(&plain).map(|p| Preview { s: None, dm: false, ..p })
}
