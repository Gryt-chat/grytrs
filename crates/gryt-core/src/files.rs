//! Upload URLs. A current server hands over a signing key with `server:joined`
//! and the client signs each URL itself, so a leaked link reads one file for a
//! few minutes and carries no token. An older server sends a bare file token
//! instead, which goes on the URL as `?t=`.
//!
//! The signed message is kept byte for byte with the server's
//! `src/utils/fileUrl.ts`. Changing the order of those four lines changes every
//! signature, and the only symptom is a 401 with nothing saying why.

use base64::Engine as _;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;

/// URLs expire at the end of the next five-minute step, so a URL holds still
/// between steps and the same avatar is not refetched on every frame.
const STEP_S: i64 = 300;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Key {
    /// base64url, at least 32 bytes.
    pub key: String,
    /// Our own server user id, which the server checks the signature against.
    pub user: String,
    pub until: i64,
    /// The server's clock in milliseconds, so ours can be corrected.
    pub now: i64,
}

/// What a server gave us for reading uploads: a signing key on a current one, a
/// token on an older one, nothing before the socket says.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Access {
    #[default]
    None,
    Token(String),
    Signing {
        bytes: Vec<u8>,
        user: String,
        until: i64,
        /// The server's clock minus ours, from the `now` it sent.
        skew_ms: i64,
    },
}

impl Access {
    /// A key wins over a token and replaces it, so a server that signs never
    /// sees `?t=` again.
    pub fn from_grant(key: Option<&serde_json::Value>, token: Option<&str>, now_ms: i64) -> Self {
        if let Some(k) = key.and_then(|v| serde_json::from_value::<Key>(v.clone()).ok()) {
            if let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&k.key) {
                if bytes.len() >= 32 && !k.user.is_empty() {
                    return Access::Signing {
                        bytes,
                        user: k.user,
                        until: k.until,
                        skew_ms: k.now - now_ms,
                    };
                }
            }
        }
        match token {
            Some(t) if !t.is_empty() => Access::Token(t.to_string()),
            _ => Access::None,
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Access::None)
    }

    /// The query string that lets `file_id` through, without the leading `?`.
    /// Empty before the socket has given us anything.
    pub fn params(&self, file_id: &str, thumb: bool, now_ms: i64) -> String {
        match self {
            Access::None => String::new(),
            Access::Token(t) => format!("t={}", escape(t)),
            Access::Signing { bytes, user, until, skew_ms } => {
                let now = (now_ms + skew_ms) / 1000;
                let expires = ((now / STEP_S) + 2) * STEP_S;
                let expires = expires.min(*until);
                let sig = sign(bytes, file_id, thumb, expires);
                format!("u={}&k={until}&e={expires}&s={sig}", escape(user))
            }
        }
    }

    /// The whole URL for a file on `host`. `host` is what the client was
    /// pointed at, so a port rides along with it.
    pub fn url(&self, host: &str, secure: bool, file_id: &str, thumb: bool, now_ms: i64) -> String {
        let scheme = if secure { "https" } else { "http" };
        let mut query = self.params(file_id, thumb, now_ms);
        if thumb {
            if !query.is_empty() {
                query.push('&');
            }
            query.push_str("thumb=1");
        }
        let sep = if query.is_empty() { "" } else { "?" };
        format!("{scheme}://{host}/api/uploads/files/{}{sep}{query}", escape(file_id))
    }

    /// `getPreviewImageUrl`: a link card's picture, which the server keeps a
    /// copy of under its own id. The same access parameters, a different
    /// route — these are not uploads.
    pub fn preview_image_url(
        &self,
        host: &str,
        secure: bool,
        id: &str,
        now_ms: i64,
    ) -> String {
        let scheme = if secure { "https" } else { "http" };
        let query = self.params(id, false, now_ms);
        let sep = if query.is_empty() { "" } else { "?" };
        format!("{scheme}://{host}/api/link-preview/image/{}{sep}{query}", escape(id))
    }
}

/// Percent-encoding for the characters a file id or a user id could carry. Not
/// a general encoder: these are ids, so anything outside the unreserved set is
/// already a surprise.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `"file-url\n<file id>\n<full|thumb>\n<expires>"`, HMAC-SHA256, base64url.
pub fn message(file_id: &str, thumb: bool, expires: i64) -> String {
    format!(
        "file-url\n{file_id}\n{}\n{expires}",
        if thumb { "thumb" } else { "full" }
    )
}

pub fn sign(key: &[u8], file_id: &str, thumb: bool, expires: i64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("hmac takes any key length");
    mac.update(message(file_id, thumb, expires).as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_signed_message_matches_the_servers() {
        assert_eq!(message("abc", false, 1700), "file-url\nabc\nfull\n1700");
        assert_eq!(message("abc", true, 1700), "file-url\nabc\nthumb\n1700");
    }

    #[test]
    fn a_signature_is_43_characters_of_base64url() {
        let sig = sign(&[7u8; 32], "abc", false, 1700);
        assert_eq!(sig.len(), 43);
        assert!(sig.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn a_key_wins_over_a_token() {
        let key = json!({
            "key": base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([3u8; 32]),
            "user": "u1",
            "until": 99_000,
            "now": 1_000_000,
        });
        let a = Access::from_grant(Some(&key), Some("tok"), 1_000_000);
        assert!(matches!(a, Access::Signing { .. }));
        let params = a.params("f1", false, 1_000_000);
        assert!(params.starts_with("u=u1&k=99000&e="), "{params}");
    }

    #[test]
    fn a_short_key_falls_back_to_the_token() {
        let key = json!({ "key": "AAAA", "user": "u1", "until": 1, "now": 1 });
        assert_eq!(
            Access::from_grant(Some(&key), Some("tok"), 0),
            Access::Token("tok".into())
        );
        assert_eq!(Access::from_grant(None, None, 0), Access::None);
    }

    #[test]
    fn a_url_without_access_still_points_at_the_file() {
        let url = Access::None.url("127.0.0.1:5099", false, "f1", false, 0);
        assert_eq!(url, "http://127.0.0.1:5099/api/uploads/files/f1");
    }

    #[test]
    fn a_thumbnail_asks_for_one() {
        let url = Access::Token("t0".into()).url("h", true, "f1", true, 0);
        assert_eq!(url, "https://h/api/uploads/files/f1?t=t0&thumb=1");
    }

    #[test]
    fn urls_hold_still_within_a_five_minute_step() {
        let key = json!({
            "key": base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([3u8; 32]),
            "user": "u1",
            "until": 9_999_999_999i64,
            "now": 0,
        });
        let a = Access::from_grant(Some(&key), None, 0);
        // Two moments 10 seconds apart inside the same step sign the same URL,
        // so the image is not refetched on every frame.
        assert_eq!(a.params("f1", false, 1_000), a.params("f1", false, 11_000));
    }
}
