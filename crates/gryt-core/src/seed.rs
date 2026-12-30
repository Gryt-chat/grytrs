use crate::lang::tr;
use crate::trn;
use hmac::{Hmac, Mac};
use p256::elliptic_curve::bigint::{Encoding, NonZero, U384};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

use crate::identity::{Identity, SELF_ISSUER};

pub const SEED_BYTES: usize = 32;
pub const BACKUP_WORDS: usize = 24;

const IDENTITY_SALT: &str = "gryt-identity-v1";
const DM_SALT: &str = "gryt-dm-v1";

static WORDS: std::sync::LazyLock<Vec<&'static str>> =
    std::sync::LazyLock::new(|| include_str!("bip39_english.txt").lines().collect());

pub fn generate_seed() -> [u8; SEED_BYTES] {
    use rand_core::RngCore as _;
    let mut seed = [0u8; SEED_BYTES];
    rand_core::OsRng.fill_bytes(&mut seed);
    assert_usable_seed(&seed).expect("the OS random source is broken");
    seed
}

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
    let lower = Zeroizing::new(crate::js::trim(phrase).to_lowercase());
    let words: Vec<&str> = lower.split(crate::js::is_space).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Err(tr("Enter your identity words.").into());
    }
    if words.len() != BACKUP_WORDS {
        return Err(trn!(words.len(), "That is {count} word — an identity backup is {total}.", "That is {count} words — an identity backup is {total}.", total = BACKUP_WORDS));
    }
    let invalid = || tr("Those words aren't a valid identity backup. Check for a mistyped or swapped word.").to_string();
    let mut bits = Zeroizing::new([0u8; SEED_BYTES + 1]);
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

pub fn hkdf_sha256(ikm: &[u8], salt: &[u8], info: &[u8], len: usize) -> Vec<u8> {
    let mac = |key: &[u8], parts: &[&[u8]]| {
        let mut m = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
        parts.iter().for_each(|p| m.update(p));
        m.finalize().into_bytes()
    };
    let mut prk = mac(salt, &[ikm]);
    let mut out = Vec::with_capacity(len);
    let mut block = Vec::new();
    let mut counter = 1u8;
    while out.len() < len {
        block = mac(&prk, &[&block, info, &[counter]]).to_vec();
        out.extend_from_slice(&block);
        counter += 1;
    }
    prk[..].zeroize();
    block.zeroize();
    out.truncate(len);
    out
}

pub fn local_identity(seed: &[u8], scope: &str) -> Result<Identity, String> {
    assert_usable_seed(seed)?;
    let okm = Zeroizing::new(hkdf_sha256(seed, IDENTITY_SALT.as_bytes(), scope.as_bytes(), 48));
    let n = U384::from_be_hex(
        "00000000000000000000000000000000ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
    );
    let n_minus_1 = NonZero::new(n.wrapping_sub(&U384::ONE)).unwrap();
    let scalar = U384::from_be_slice(&okm).rem(&n_minus_1).wrapping_add(&U384::ONE);
    let bytes = Zeroizing::new(scalar.to_be_bytes());
    Identity::from_secret(&bytes[16..], SELF_ISSUER).map_err(|e| e.to_string())
}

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
    private_key.copy_from_slice(&Zeroizing::new(hkdf_sha256(seed, DM_SALT.as_bytes(), scope.as_bytes(), 32)));
    let public_key = x25519_dalek::PublicKey::from(&x25519_dalek::StaticSecret::from(private_key)).to_bytes();
    Ok(DmKeyPair { private_key, public_key })
}

pub fn dm_shared_secret(private_key: &[u8; 32], their_public: &[u8; 32], conversation_id: &str) -> Result<[u8; 32], String> {
    let shared = x25519_dalek::StaticSecret::from(*private_key).diffie_hellman(&x25519_dalek::PublicKey::from(*their_public));
    if !shared.was_contributory() {
        return Err("invalid private or public key received".into());
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&Zeroizing::new(hkdf_sha256(shared.as_bytes(), b"gryt-dm-v1-shared", conversation_id.as_bytes(), 32)));
    Ok(out)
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

    #[test]
    fn a_low_order_key_gives_no_shared_secret() {
        let mine = dm_key_pair(&[7; 31].iter().chain(&[8]).copied().collect::<Vec<_>>(), "srv:a").unwrap();
        assert!(dm_shared_secret(&mine.private_key, &[0; 32], "dm").is_err());
        assert!(dm_shared_secret(&mine.private_key, &mine.public_key, "dm").is_ok());
        let preview = crate::dm_preview::DmPreview { t: "a".into(), b: "b".into(), o: None, m: None };
        assert_eq!(crate::dm_preview::seal(&[0; 32], "dev", &preview), None);
    }
}
