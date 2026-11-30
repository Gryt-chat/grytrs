use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use hkdf::Hkdf;
use rand_core::{OsRng, RngCore};
use sha2::Sha256;

const AAD: &[u8] = b"gryt device name v1";
const MAX_BYTES: usize = 64;

fn fit(name: &str) -> &str {
    let name = crate::js::trim(name);
    let mut cut = name.len().min(MAX_BYTES);
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    &name[..cut]
}

fn name_key(seed: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(AAD), seed).expand(&[], &mut key).expect("32 bytes");
    key
}

pub fn seal_with_nonce(seed: &[u8], name: &str, nonce: [u8; 12]) -> String {
    let sealed = Aes256Gcm::new(&name_key(seed).into()).encrypt(&nonce.into(), Payload { msg: fit(name).as_bytes(), aad: AAD }).expect("AES-GCM seal");
    crate::identity::b64url(&[&nonce[..], &sealed].concat())
}

pub fn seal(seed: &[u8], name: &str) -> String {
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    seal_with_nonce(seed, name, nonce)
}

pub fn open(seed: &[u8], sealed: &str) -> Option<String> {
    let bytes = crate::server_pins::base64url_decode(sealed)?;
    if bytes.len() < 12 + 16 {
        return None;
    }
    let plain = Aes256Gcm::new(&name_key(seed).into()).decrypt(bytes[..12].into(), Payload { msg: &bytes[12..], aad: AAD }).ok()?;
    crate::js::text_decode_fatal(&plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_the_same_bytes_as_gryt_crypto() {
        let seed: Vec<u8> = (0..32).collect();
        let nonce: [u8; 12] = std::array::from_fn(|i| 100 + i as u8);
        assert_eq!(seal_with_nonce(&seed, "Kari's MacBook Pro", nonce), "ZGVmZ2hpamtsbW5v4chh56Ia2LrWD3EvdpGLGgsqHcyLMLEL0hGqWHGkt2Uo1A");
        assert_eq!(seal_with_nonce(&seed, "  Mac  ", nonce), "ZGVmZ2hpamtsbW5v58hweMWWsUK5NPE3HjwsyJkAmQ");
        assert_eq!(
            seal_with_nonce(&seed, &"ø".repeat(40), nonce),
            "ZGVmZ2hpamtsbW5vaRHQNkbRO0901PD42kJo8rr9Qt0j_nm56tOHL3KZhC4NmnV6NpUkiNulFSU6Bh1z9iWUHsRbgM-tTr2GaL4k4fPiaNIIYCNKJ_4JSTxPtS4"
        );
        assert_ne!(seal(&seed, "Mac"), seal(&seed, "Mac"));
        assert_eq!(open(&seed, &seal(&seed, " Mac\u{feff}")).as_deref(), Some("Mac"));
        assert_eq!(open(&[1; 32], &seal(&seed, "Mac")), None);
    }
}
