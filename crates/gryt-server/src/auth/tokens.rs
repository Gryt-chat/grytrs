//! The server's own tokens: `server/src/utils/jwt.ts`. Both servers sign with
//! `JWT_SECRET`, so a token from either verifies on the other.

use serde_json::Value;

use super::jws::{self, Claims};

const ACCESS_TOKEN_SECS: i64 = 15 * 60;
/// Long because an `<img>` can't notice a 401 and retry. `tokenVersion` still ends them all.
const FILE_TOKEN_SECS: i64 = 12 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenPayload {
    pub gryt_user_id: String,
    pub server_user_id: String,
    pub nickname: String,
    pub server_host: String,
    pub token_version: i64,
    /// Absent reads as 0, so the deploy that added it signed nobody out.
    pub user_token_version: Option<i64>,
}

impl TokenPayload {
    fn to_claims(&self) -> Claims {
        let mut c = Claims::new();
        c.insert("grytUserId".into(), self.gryt_user_id.clone().into());
        c.insert("serverUserId".into(), self.server_user_id.clone().into());
        c.insert("nickname".into(), self.nickname.clone().into());
        c.insert("serverHost".into(), self.server_host.clone().into());
        c.insert("tokenVersion".into(), self.token_version.into());
        if let Some(v) = self.user_token_version {
            c.insert("userTokenVersion".into(), v.into());
        }
        c
    }

    fn from_claims(c: &Claims) -> Option<Self> {
        let s = |k: &str| c.get(k).and_then(Value::as_str).map(String::from);
        // `?? 0` in the TS server, which reads these without checking their type.
        let n = |k: &str| c.get(k).and_then(Value::as_i64);
        Some(Self {
            gryt_user_id: s("grytUserId")?,
            server_user_id: s("serverUserId")?,
            nickname: s("nickname")?,
            server_host: s("serverHost")?,
            token_version: n("tokenVersion").unwrap_or(0),
            user_token_version: n("userTokenVersion"),
        })
    }
}

pub fn access_token(p: &TokenPayload, secret: &str, now: i64) -> String {
    jws::sign_hs256(&p.to_claims(), secret, now, ACCESS_TOKEN_SECS)
}

/// A file token shares the secret, so any `scope` is refused here, not only `file`.
pub fn verify_access_token(token: &str, secret: &str, now: i64, ignore_expiration: bool) -> Option<TokenPayload> {
    let c = jws::verify_hs256(token, secret, now, ignore_expiration)?;
    if crate::js::truthy(c.get("scope")) {
        return None;
    }
    TokenPayload::from_claims(&c)
}

/// Its own token because it rides in a URL, which ends up in logs and referrers.
pub fn file_token(p: &TokenPayload, secret: &str, now: i64) -> String {
    let mut c = p.to_claims();
    c.insert("scope".into(), "file".into());
    jws::sign_hs256(&c, secret, now, FILE_TOKEN_SECS)
}

pub fn verify_file_token(token: &str, secret: &str, now: i64) -> Option<TokenPayload> {
    let c = jws::verify_hs256(token, secret, now, false)?;
    (c.get("scope").and_then(Value::as_str) == Some("file")).then(|| TokenPayload::from_claims(&c))?
}

fn hmac(key: &[u8], msg: &str) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    let mut m = Hmac::<sha2::Sha256>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(msg.as_bytes());
    m.finalize().into_bytes().to_vec()
}

/// `deriveKey`: either version counter moving changes the key, which kills every URL signed with it.
fn url_key(secret: &str, host: &str, server_user_id: &str, token_version: i64, user_token_version: i64, until: i64) -> Vec<u8> {
    let root = hmac(secret.as_bytes(), "gryt-file-url-secret");
    hmac(&root, &["file-url-key", "v1", host, server_user_id, &token_version.to_string(), &user_token_version.to_string(), &until.to_string()].join("\n"))
}

/// Signs file URLs, so no token rides in one. Its own root, so it's never a JWT signature.
pub fn file_url_key(p: &TokenPayload, secret: &str, now_ms: i64) -> serde_json::Value {
    let until = now_ms.div_euclid(1000) + FILE_TOKEN_SECS;
    let key = jws::b64url(&url_key(secret, &p.server_host, &p.server_user_id, p.token_version, p.user_token_version.unwrap_or(0), until));
    serde_json::json!({ "key": key, "user": p.server_user_id, "until": until, "now": now_ms })
}

/// A file URL's signed parameters: who, the key's end, the URL's end and the signature.
pub struct SignedUrl {
    pub user: String,
    pub until: i64,
    pub expires: i64,
    pub sig: String,
}

/// `checkSignedFileUrl`: made with this member's current key, for this file, and not expired.
/// The URL may run ten minutes ahead, with a minute's slack for the client's clock.
pub fn check_signed_file_url(secret: &str, s: &SignedUrl, file_id: &str, thumb: bool, host: &str, token_version: i64, user_token_version: i64, now_ms: i64) -> bool {
    let now = now_ms.div_euclid(1000);
    if s.expires < now || s.until < now || s.expires > now + 600 + 60 {
        return false;
    }
    let key = url_key(secret, host, &s.user, token_version, user_token_version, s.until);
    let message = ["file-url", file_id, if thumb { "thumb" } else { "full" }, &s.expires.to_string()].join("\n");
    let expected = jws::b64url(&hmac(&key, &message));
    // Length first, then every byte, so the comparison takes the same time wherever it differs.
    expected.len() == s.sig.len() && expected.bytes().zip(s.sig.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}
