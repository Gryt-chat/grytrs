//! `caps.ts`: the random capability a phone gets, and what's kept of it.

use base64::Engine;
use sha2::{Digest, Sha256};

/// 32 random bytes. Whoever holds one can make one phone ring, and nothing else.
pub fn new_capability() -> Option<String> {
    let mut bytes = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).ok()?;
    Some(format!("p_{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
}

/// `/^p_[A-Za-z0-9_-]{43}$/`
pub fn is_capability(s: &str) -> bool {
    s.strip_prefix("p_").is_some_and(|r| r.len() == 43 && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

pub fn hash_capability(cap: &str) -> String {
    Sha256::digest(cap.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// What a notification carries so the phone can tell which server sent it.
pub fn capability_tag(cap: &str) -> String {
    hash_capability(cap)[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_have_the_shape_they_are_checked_for() {
        let cap = new_capability().unwrap();
        assert!(is_capability(&cap) && !is_capability(&cap[..44]) && !is_capability(&format!("{cap}=")));
        assert_eq!(capability_tag("abc"), "ba7816bf8f01cfea");
    }
}
