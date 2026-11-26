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

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

pub fn access_token(p: &TokenPayload, secret: &str, now: i64) -> String {
    jws::sign_hs256(&p.to_claims(), secret, now, ACCESS_TOKEN_SECS)
}

/// A file token shares the secret, so any `scope` is refused here, not only `file`.
pub fn verify_access_token(token: &str, secret: &str, now: i64, ignore_expiration: bool) -> Option<TokenPayload> {
    let c = jws::verify_hs256(token, secret, now, ignore_expiration)?;
    if truthy(c.get("scope")) {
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
