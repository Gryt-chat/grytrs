//! The 24 words and the keys a guest works out from them, as `@gryt/crypto`'s
//! `seed-words.ts` and `dm-keys.ts` and the client's `identity-seed.ts` do it.
//! `tests/crypto_seed_fixtures.jsonl` is their output, from `scripts/crypto-fixtures.ts`.

use hmac::{Hmac, Mac};
use p256::elliptic_curve::bigint::{Encoding, NonZero, U384};
use sha2::{Digest, Sha256};

use crate::identity::{Identity, SELF_ISSUER};

pub const SEED_BYTES: usize = 32;
pub const BACKUP_WORDS: usize = 24;

const IDENTITY_SALT: &str = "gryt-identity-v1";
const DM_SALT: &str = "gryt-dm-v1";

static WORDS: std::sync::LazyLock<Vec<&'static str>> =
    std::sync::LazyLock::new(|| include_str!("bip39_english.txt").lines().collect());

/// A fresh seed, as the client's `generateSeed`.
pub fn generate_seed() -> [u8; SEED_BYTES] {
    use rand_core::RngCore as _;
    let mut seed = [0u8; SEED_BYTES];
    rand_core::OsRng.fill_bytes(&mut seed);
    assert_usable_seed(&seed).expect("the OS random source is broken");
    seed
}

/// Gryt's own messages, word for word, since the words dialog shows them.
pub fn assert_usable_seed(seed: &[u8]) -> Result<(), String> {
    if seed.len() != SEED_BYTES {
        return Err(format!("An identity seed is {SEED_BYTES} bytes, not {}.", seed.len()));
    }
    if seed.iter().all(|b| *b == seed[0]) {
        return Err("Identity seed is a single repeated byte — the generator is broken.".into());
    }
    Ok(())
}

pub fn seed_to_words(seed: &[u8]) -> Result<String, String> {
    assert_usable_seed(seed)?;
    let check = Sha256::digest(seed)[0];
    let bits = seed.iter().chain(std::iter::once(&check));
    let mut acc: u32 = 0;
    let mut held = 0;
    let mut out = Vec::with_capacity(BACKUP_WORDS);
    for byte in bits {
        acc = (acc << 8) | u32::from(*byte);
        held += 8;
        while held >= 11 {
            held -= 11;
            out.push(WORDS[((acc >> held) & 0x7ff) as usize]);
        }
    }
    Ok(out.join(" "))
}

pub fn words_to_seed(phrase: &str) -> Result<[u8; SEED_BYTES], String> {
    let lower = phrase.trim().to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.is_empty() {
        return Err("Enter your identity words.".into());
    }
    if words.len() != BACKUP_WORDS {
        return Err(format!("That is {} words — an identity backup is {BACKUP_WORDS}.", words.len()));
    }
    let invalid = || "Those words aren't a valid identity backup. Check for a mistyped or swapped word.".to_string();
    let mut bits = [0u8; SEED_BYTES + 1];
    for (i, w) in words.iter().enumerate() {
        let index = WORDS.binary_search(w).map_err(|_| invalid())? as u32;
        for b in 0..11 {
            if index & (1 << (10 - b)) != 0 {
                let at = i * 11 + b;
                bits[at / 8] |= 0x80 >> (at % 8);
            }
        }
    }
    let mut seed = [0u8; SEED_BYTES];
    seed.copy_from_slice(&bits[..SEED_BYTES]);
    if Sha256::digest(seed)[0] != bits[SEED_BYTES] {
        return Err(invalid());
    }
    assert_usable_seed(&seed)?;
    Ok(seed)
}

/// RFC 5869 HKDF with SHA-256. `hmac` and `sha2` are already in the tree.
pub fn hkdf_sha256(ikm: &[u8], salt: &[u8], info: &[u8], len: usize) -> Vec<u8> {
    let mac = |key: &[u8], parts: &[&[u8]]| {
        let mut m = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
        parts.iter().for_each(|p| m.update(p));
        m.finalize().into_bytes()
    };
    let prk = mac(salt, &[ikm]);
    let mut out = Vec::with_capacity(len);
    let mut block = Vec::new();
    let mut counter = 1u8;
    while out.len() < len {
        block = mac(&prk, &[&block, info, &[counter]]).to_vec();
        out.extend_from_slice(&block);
        counter += 1;
    }
    out.truncate(len);
    out
}

/// A guest's P-256 key for one server. noble's `mapHashToField`: 48 bytes of HKDF
/// taken mod (n - 1), plus one, so the scalar is never zero.
pub fn local_identity(seed: &[u8], scope: &str) -> Result<Identity, String> {
    assert_usable_seed(seed)?;
    let okm = hkdf_sha256(seed, IDENTITY_SALT.as_bytes(), scope.as_bytes(), 48);
    let n = U384::from_be_hex(
        "00000000000000000000000000000000ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
    );
    let n_minus_1 = NonZero::new(n.wrapping_sub(&U384::ONE)).unwrap();
    let scalar = U384::from_be_slice(&okm).rem(&n_minus_1).wrapping_add(&U384::ONE);
    let bytes = scalar.to_be_bytes();
    Identity::from_secret(&bytes[16..], SELF_ISSUER).map_err(|e| e.to_string())
}

/// `identityScopeFor`: the server's lineage id once it's pinned, its address before that.
pub fn identity_scope_for(host: &str, origin_key_id: Option<&str>) -> String {
    match origin_key_id {
        Some(origin) if !origin.is_empty() => format!("srv:{origin}"),
        _ => host.to_string(),
    }
}

pub struct DmKeyPair {
    pub private_key: [u8; 32],
    pub public_key: [u8; 32],
}

pub fn dm_key_pair(seed: &[u8], scope: &str) -> Result<DmKeyPair, String> {
    if seed.len() != SEED_BYTES {
        return Err(format!("A seed is {SEED_BYTES} bytes, not {}.", seed.len()));
    }
    if seed.iter().all(|b| *b == seed[0]) {
        return Err("That seed is a single repeated byte, which is not a seed.".into());
    }
    let mut private_key = [0u8; 32];
    private_key.copy_from_slice(&hkdf_sha256(seed, DM_SALT.as_bytes(), scope.as_bytes(), 32));
    let public_key = x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from(private_key)).to_bytes();
    Ok(DmKeyPair { private_key, public_key })
}

/// The key two people's DM is sealed under, one per conversation.
pub fn dm_shared_secret(private_key: &[u8; 32], their_public: &[u8; 32], conversation_id: &str) -> [u8; 32] {
    let shared = x25519_dalek::StaticSecret::from(*private_key).diffie_hellman(&x25519_dalek::PublicKey::from(*their_public));
    let mut out = [0u8; 32];
    out.copy_from_slice(&hkdf_sha256(shared.as_bytes(), b"gryt-dm-v1-shared", conversation_id.as_bytes(), 32));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_is_the_lineage_once_pinned_and_the_address_before() {
        assert_eq!(identity_scope_for("chat.example.com", Some("abc")), "srv:abc");
        assert_eq!(identity_scope_for("chat.example.com", None), "chat.example.com");
        assert_eq!(identity_scope_for("chat.example.com", Some("")), "chat.example.com");
    }
}
