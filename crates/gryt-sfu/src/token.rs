//! `internal/auth/clienttoken.go`: the join token the Gryt server mints and this SFU checks
//! against the secret that server registered with.

use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub const CAP_SPEAK: &str = "speak";
pub const CAP_SHARE_VIDEO: &str = "share_video";
pub const CAP_SHARE_SCREEN: &str = "share_screen";
pub const CAP_VIDEO_CHECKED: &str = "video_checked";

#[derive(Debug, PartialEq)]
pub enum TokenError {
    Malformed,
    Signature,
    Expired,
    Mismatch,
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TokenError::Malformed => "client token is malformed",
            TokenError::Signature => "client token signature does not verify",
            TokenError::Expired => "client token has expired",
            TokenError::Mismatch => "client token is for a different user or room",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Claims {
    pub capabilities: Vec<String>,
}

impl Claims {
    pub fn can(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|c| c == capability)
    }

    /// Without `video_checked` the token predates video capabilities, so sharing is allowed.
    pub fn may_share(&self, capability: &str) -> bool {
        !self.can(CAP_VIDEO_CHECKED) || self.can(capability)
    }
}

/// Go's `RawURLEncoding`, which doesn't insist on zero trailing bits.
fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::GeneralPurpose::new(&base64::alphabet::URL_SAFE, base64::engine::GeneralPurposeConfig::new().with_encode_padding(false).with_decode_allow_trailing_bits(true).with_decode_padding_mode(base64::engine::DecodePaddingMode::RequireNone))
}

fn mac(secret: &str, payload: &[u8]) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    m.update(payload);
    m
}

/// `auth.Verify`. A v1 token only ever granted speaking.
pub fn verify(secret: &str, token: &str, room_id: &str, user_id: &str, now_ms: i64) -> Result<Claims, TokenError> {
    let parts: Vec<&str> = token.split('.').collect();
    let [version, payload, sig] = parts[..] else { return Err(TokenError::Malformed) };
    if version != "v1" && version != "v2" {
        return Err(TokenError::Malformed);
    }
    let payload = b64().decode(payload).map_err(|_| TokenError::Malformed)?;
    let sig = b64().decode(sig).map_err(|_| TokenError::Malformed)?;
    mac(secret, &payload).verify_slice(&sig).map_err(|_| TokenError::Signature)?;
    let text = String::from_utf8_lossy(&payload);
    let fields: Vec<&str> = text.split('|').collect();
    if fields.len() != if version == "v2" { 5 } else { 4 } {
        return Err(TokenError::Malformed);
    }
    let expiry: i64 = go_atoi(fields[2]).ok_or(TokenError::Malformed)?;
    if now_ms > expiry {
        return Err(TokenError::Expired);
    }
    if fields[0] != user_id || fields[1] != room_id {
        return Err(TokenError::Mismatch);
    }
    if version == "v1" {
        return Ok(Claims { capabilities: vec![CAP_SPEAK.into()] });
    }
    Ok(Claims { capabilities: if fields[4].is_empty() { Vec::new() } else { fields[4].split(',').map(String::from).collect() } })
}

/// `strconv.ParseInt(s, 10, 64)` / `Atoi`: an optional sign, then digits only.
pub fn go_atoi(s: &str) -> Option<i64> {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

#[cfg(test)]
pub fn sign_v2(secret: &str, user: &str, room: &str, nonce: &str, expires_ms: i64, caps: &[&str]) -> String {
    let payload = format!("{user}|{room}|{expires_ms}|{nonce}|{}", caps.join(","));
    format!("v2.{}.{}", b64().encode(&payload), b64().encode(mac(secret, payload.as_bytes()).finalize().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "shared-server-secret";

    #[test]
    fn checks_tokens_as_the_go_sfu_does() {
        // The vectors gryt-server's minting is pinned to.
        let speak = "v2.dXNlci1hYmN8cm9vbS14eXp8MTc4ODAwMDAwMDAwMHxub25jZS0xfHNwZWFr.Sl_XerGqvdjvr6PFkUIBTtaf_zBFWetug06e8elPPzk";
        assert_eq!(sign_v2(SECRET, "user-abc", "room-xyz", "nonce-1", 1_788_000_000_000, &["speak"]), speak);
        let now = 1_787_999_999_000;
        assert_eq!(verify(SECRET, speak, "room-xyz", "user-abc", now), Ok(Claims { capabilities: vec!["speak".into()] }));
        assert_eq!(verify("other", speak, "room-xyz", "user-abc", now), Err(TokenError::Signature));
        assert_eq!(verify(SECRET, speak, "room-other", "user-abc", now), Err(TokenError::Mismatch));
        assert_eq!(verify(SECRET, speak, "room-xyz", "user-abc", 1_788_000_000_001), Err(TokenError::Expired));
        let none = "v2.dXNlci1hYmN8cm9vbS14eXp8MTc4ODAwMDAwMDAwMHxub25jZS0xfA.caTW8CLQDzyjZJbUzMtPb_OAsKzfH6lPOO2G9kBEeWE";
        assert_eq!(verify(SECRET, none, "room-xyz", "user-abc", now), Ok(Claims::default()));
        for bad in ["", ".", "..", "v1", "v1.", "v1.a", "v1.a.b.c", "v1.!!!not-base64!!!.also-not", "v3.a.b"] {
            assert!(verify(SECRET, bad, "room-xyz", "user-abc", now).is_err(), "{bad}");
        }
        let checked = Claims { capabilities: vec!["speak".into(), "video_checked".into(), "share_video".into()] };
        assert!(checked.may_share("share_video") && !checked.may_share("share_screen") && Claims::default().may_share("share_screen"));
    }
}
