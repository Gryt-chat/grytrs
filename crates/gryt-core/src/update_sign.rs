use base64::Engine as _;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

// A key is retired by shipping its successor here first, then dropping it once no supported build trusts only it.
pub const KEYS: &[[u8; 32]] = &[KEY_2026_12];
const KEY_2026_12: [u8; 32] = [
    0x6e, 0x68, 0x89, 0xfb, 0xfd, 0x35, 0x4b, 0xed, 0x5f, 0x25, 0x90, 0xda, 0x6b, 0x2d, 0xd6, 0x1f, 0x4b, 0x5e, 0xc0, 0x5c, 0x6b, 0xaf, 0xe2, 0x3f, 0x4b, 0x88, 0x7c, 0xdb, 0x27, 0x10, 0x11, 0x78,
];
const CONTEXT: &[u8] = b"gryt-rs update manifest v1\n";

pub fn sig_name(manifest: &str) -> String {
    format!("{manifest}.sig")
}

pub fn sign(manifest: &[u8], secret: &[u8; 32]) -> String {
    sign_as(CONTEXT, manifest, secret)
}

// Each kind of file has its own first line, so one signed list can't stand in for another.
pub(crate) fn sign_as(context: &[u8], manifest: &[u8], secret: &[u8; 32]) -> String {
    let signature = SigningKey::from_bytes(secret).sign(&[context, manifest].concat());
    base64::engine::general_purpose::STANDARD.encode(signature.to_bytes())
}

pub fn public_key(secret: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

pub fn verify(manifest: &[u8], sig: &[u8]) -> bool {
    verify_with(manifest, sig, KEYS)
}

fn verify_with(manifest: &[u8], sig: &[u8], keys: &[[u8; 32]]) -> bool {
    signed(&[CONTEXT, manifest].concat(), sig, keys)
}

pub(crate) fn signed(message: &[u8], sig: &[u8], keys: &[[u8; 32]]) -> bool {
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(String::from_utf8_lossy(sig).trim()) else { return false };
    let Ok(signature) = Signature::from_slice(&raw) else { return false };
    keys.iter().filter_map(|k| VerifyingKey::from_bytes(k).ok()).any(|k| k.verify_strict(message, &signature).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: [u8; 32] = [7; 32];
    const OTHER: [u8; 32] = [9; 32];

    #[test]
    fn a_signed_manifest_checks_out_only_unchanged_and_under_a_trusted_key() {
        let yml = b"version: 1.2.0\nfiles:\n  - url: GrytRS-1.2.0-win-x64.zip\n";
        let sig = sign(yml, &SECRET);
        let keys = [public_key(&OTHER), public_key(&SECRET)];
        assert!(verify_with(yml, sig.as_bytes(), &keys));
        assert!(verify_with(yml, format!("{sig}\n").as_bytes(), &keys), "a trailing newline is fine");
        assert!(!verify_with(b"version: 1.2.1\nfiles:\n  - url: GrytRS-1.2.0-win-x64.zip\n", sig.as_bytes(), &keys));
        assert!(!verify_with(yml, sig.as_bytes(), &[public_key(&OTHER)]));
        assert!(!verify_with(yml, sig.as_bytes(), &[]));
        assert!(!verify_with(yml, b"", &keys));
        assert!(!verify_with(yml, b"not base64!", &keys));
    }

    #[test]
    fn a_signature_over_the_bare_manifest_is_refused() {
        let yml = b"version: 1.2.0\n";
        let bare = base64::engine::general_purpose::STANDARD.encode(SigningKey::from_bytes(&SECRET).sign(yml).to_bytes());
        assert!(!verify_with(yml, bare.as_bytes(), &[public_key(&SECRET)]));
    }

    #[test]
    fn every_shipped_key_is_a_real_point() {
        assert!(!KEYS.is_empty());
        for k in KEYS {
            assert!(VerifyingKey::from_bytes(k).is_ok_and(|k| !k.is_weak()));
        }
    }
}
