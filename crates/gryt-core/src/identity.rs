//! Identity: a P-256 key, a self-signed certificate, and an assertion bound to
//! one server's challenge. Mirrors `@gryt/bot`'s `identity.ts` and what
//! `server/src/auth/identity.ts` accepts.

use std::time::{SystemTime, UNIX_EPOCH};

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use rand_core::OsRng;
use sha2::{Digest, Sha256};

/// A person's self-signed identity. `gryt:bot` and `gryt:delegated` are the
/// other two tiers the server dispatches on.
pub const SELF_ISSUER: &str = "gryt:self";
pub const BOT_ISSUER: &str = "gryt:bot";

/// Every self-signed subject is prefixed, and a bare thumbprint is not one.
/// `server/src/auth/identity.ts` reads the tier off the prefix alone: `key:` is
/// `local`, `BOT_` is `bot`, and no prefix means `account`, which is the CA's
/// namespace. Getting this wrong puts a self-signed id where bans, roles and
/// ownership key on a CA id, and it would inherit whatever was left there.
pub const LOCAL_SUB_PREFIX: &str = "key:";
pub const BOT_SUB_PREFIX: &str = "BOT_";

const CERT_TTL_SECS: u64 = 3600;
const ASSERTION_TTL_SECS: u64 = 300;

#[derive(Debug)]
pub enum Error {
    Time,
    Json(serde_json::Error),
    Key(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Time => write!(f, "system clock is before the unix epoch"),
            Self::Json(e) => write!(f, "json: {e}"),
            Self::Key(m) => write!(f, "key: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

pub fn b64url(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn b64url_decode(s: &str) -> Result<Vec<u8>, Error> {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|e| Error::Key(e.to_string()))
}

fn now() -> Result<u64, Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| Error::Time)
}

/// The public half, as the certificate carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicJwk {
    pub crv: String,
    pub kty: String,
    pub x: String,
    pub y: String,
}

impl PublicJwk {
    /// RFC 7638: SHA-256 over the required members, lexicographic, no
    /// whitespace. Written by hand rather than serialised, because a serialiser
    /// that reorders or pretty-prints changes every id the server ever filed.
    pub fn thumbprint(&self) -> String {
        let canonical = format!(
            r#"{{"crv":"{}","kty":"{}","x":"{}","y":"{}"}}"#,
            self.crv, self.kty, self.x, self.y
        );
        b64url(&Sha256::digest(canonical.as_bytes()))
    }

    pub(crate) fn to_json(&self) -> String {
        format!(
            r#"{{"crv":"{}","kty":"{}","x":"{}","y":"{}"}}"#,
            self.crv, self.kty, self.x, self.y
        )
    }
}

pub struct Identity {
    key: SigningKey,
    public: PublicJwk,
    subject: String,
    issuer: &'static str,
}

impl Identity {
    pub fn generate() -> Self {
        Self::from_signing_key(SigningKey::random(&mut OsRng), SELF_ISSUER)
    }

    pub fn generate_bot() -> Self {
        Self::from_signing_key(SigningKey::random(&mut OsRng), BOT_ISSUER)
    }

    /// The 32-byte private scalar, as stored. Restores the same identity.
    pub fn from_secret(secret: &[u8], issuer: &'static str) -> Result<Self, Error> {
        let key = SigningKey::from_slice(secret).map_err(|e| Error::Key(e.to_string()))?;
        Ok(Self::from_signing_key(key, issuer))
    }

    fn from_signing_key(key: SigningKey, issuer: &'static str) -> Self {
        let point = key.verifying_key().as_affine().to_encoded_point(false);
        let x = point.x().expect("P-256 point has an x");
        let y = point.y().expect("uncompressed P-256 point has a y");
        let public = PublicJwk {
            crv: "P-256".into(),
            kty: "EC".into(),
            x: b64url(x),
            y: b64url(y),
        };
        let prefix = if issuer == BOT_ISSUER {
            BOT_SUB_PREFIX
        } else {
            LOCAL_SUB_PREFIX
        };
        let subject = format!("{prefix}{}", public.thumbprint());
        Self { key, public, subject, issuer }
    }

    /// The same key under another id: an account key is known by its certificate's `sub`.
    pub fn with_subject(mut self, subject: String) -> Self {
        self.subject = subject;
        self
    }

    pub fn secret_bytes(&self) -> [u8; 32] {
        self.key.to_bytes().into()
    }

    /// The id this identity is known by on every server.
    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn public_jwk(&self) -> &PublicJwk {
        &self.public
    }

    /// A certificate that vouches for itself, carrying the public JWK.
    pub fn certificate(&self) -> Result<String, Error> {
        let iat = now()?;
        let claims = format!(
            r#"{{"jwk":{},"iss":"{}","sub":"{}","iat":{},"exp":{}}}"#,
            self.public.to_json(),
            self.issuer,
            self.subject,
            iat,
            iat + CERT_TTL_SECS
        );
        self.sign_jws(&claims)
    }

    /// Proof that this identity holds the key, bound to one server's challenge
    /// so it cannot be replayed at another.
    pub fn assertion(&self, audience: &str, nonce: &str) -> Result<String, Error> {
        self.bound_assertion(audience, nonce, None)
    }

    /// `assertion` that also names the server key this connection proved, as `server_key`.
    pub fn bound_assertion(&self, audience: &str, nonce: &str, server_key: Option<&str>) -> Result<String, Error> {
        let iat = now()?;
        let bound = match server_key {
            Some(k) => format!(r#""server_key":{},"#, serde_json::to_string(k)?),
            None => String::new(),
        };
        let claims = format!(
            r#"{{{bound}"nonce":{},"iss":"{}","sub":"{}","aud":{},"iat":{},"exp":{}}}"#,
            serde_json::to_string(nonce)?,
            self.subject,
            self.subject,
            serde_json::to_string(audience)?,
            iat,
            iat + ASSERTION_TTL_SECS
        );
        self.sign_jws(&claims)
    }

    /// `signIdentityLink`: this guest key vouching that `account_sub` is the same person.
    pub fn identity_link(&self, audience: &str, nonce: &str, account_sub: &str) -> Result<String, Error> {
        let iat = now()?;
        let claims = format!(
            r#"{{"iss":"gryt:link","aud":{},"jwk":{},"nonce":{},"link_to":{},"iat":{},"exp":{}}}"#,
            serde_json::to_string(audience)?,
            self.public.to_json(),
            serde_json::to_string(nonce)?,
            serde_json::to_string(account_sub)?,
            iat,
            iat + 60
        );
        self.sign_jws(&claims)
    }

    /// ES256 over any signing input, as the 64-byte r||s a JWS carries.
    pub fn sign_es256(&self, input: &[u8]) -> [u8; 64] {
        let sig: Signature = self.key.sign(input);
        sig.to_bytes().into()
    }

    /// ES256 over `header.payload`. The signature is the fixed 64-byte r||s
    /// form JWS wants, not DER.
    fn sign_jws(&self, claims: &str) -> Result<String, Error> {
        Ok(self.sign_jws_with_header(r#"{"alg":"ES256","typ":"JWT"}"#, claims))
    }

    /// ES256 over `header.payload` with a header of the caller's, such as one carrying our JWK.
    pub fn sign_jws_with_header(&self, header: &str, claims: &str) -> String {
        let signing_input = format!("{}.{}", b64url(header.as_bytes()), b64url(claims.as_bytes()));
        let sig: Signature = self.key.sign(signing_input.as_bytes());
        format!("{signing_input}.{}", b64url(&sig.to_bytes()))
    }
}

/// The three parts of a JWS, for tests and for reading what we produced.
pub fn jws_parts(token: &str) -> Result<(String, String, Vec<u8>), Error> {
    let mut it = token.split('.');
    let (h, p, s) = (
        it.next().ok_or_else(|| Error::Key("no header".into()))?,
        it.next().ok_or_else(|| Error::Key("no payload".into()))?,
        it.next().ok_or_else(|| Error::Key("no signature".into()))?,
    );
    Ok((
        String::from_utf8_lossy(&b64url_decode(h)?).into_owned(),
        String::from_utf8_lossy(&b64url_decode(p)?).into_owned(),
        b64url_decode(s)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Verifier;

    /// RFC 7638's own worked example is RSA, so this pins the EC shape instead:
    /// the canonical form must be exactly these four members in this order.
    #[test]
    fn thumbprint_is_over_the_canonical_four_members() {
        let jwk = PublicJwk {
            crv: "P-256".into(),
            kty: "EC".into(),
            x: "aaa".into(),
            y: "bbb".into(),
        };
        let expected = b64url(&Sha256::digest(
            br#"{"crv":"P-256","kty":"EC","x":"aaa","y":"bbb"}"#,
        ));
        assert_eq!(jwk.thumbprint(), expected);
    }

    /// A bare thumbprint is the CA's namespace, which is tier `account`. A
    /// self-signed id must never land there, so both tiers are prefixed.
    #[test]
    fn every_self_signed_subject_is_prefixed() {
        let person = Identity::generate();
        let bot = Identity::generate_bot();
        assert_eq!(
            person.subject(),
            format!("{LOCAL_SUB_PREFIX}{}", person.public_jwk().thumbprint())
        );
        assert_eq!(
            bot.subject(),
            format!("{BOT_SUB_PREFIX}{}", bot.public_jwk().thumbprint())
        );
        for id in [&person, &bot] {
            assert_ne!(
                id.subject(),
                id.public_jwk().thumbprint(),
                "a bare thumbprint would be read as a CA identity"
            );
        }
    }

    #[test]
    fn the_same_secret_restores_the_same_identity() {
        let a = Identity::generate();
        let b = Identity::from_secret(&a.secret_bytes(), SELF_ISSUER).unwrap();
        assert_eq!(a.subject(), b.subject());
        assert_eq!(a.public_jwk(), b.public_jwk());
    }

    #[test]
    fn the_certificate_carries_the_public_half_and_nothing_else() {
        let id = Identity::generate();
        let (header, payload, sig) = jws_parts(&id.certificate().unwrap()).unwrap();
        assert!(header.contains(r#""alg":"ES256""#));
        assert!(payload.contains(r#""iss":"gryt:self""#));
        assert!(payload.contains(&format!(r#""sub":"{}""#, id.subject())));
        assert!(payload.contains(r#""kty":"EC""#));
        // `d` would hand the server this identity's signing material.
        assert!(!payload.contains(r#""d""#));
        assert_eq!(sig.len(), 64, "JWS wants fixed r||s, not DER");
    }

    #[test]
    fn the_assertion_is_bound_to_the_challenge_and_the_server() {
        let id = Identity::generate();
        let token = id.assertion("chat.example.com", "nonce-123").unwrap();
        let (_, payload, _) = jws_parts(&token).unwrap();
        assert!(payload.contains(r#""aud":"chat.example.com""#));
        assert!(payload.contains(r#""nonce":"nonce-123""#));
        assert!(payload.contains(&format!(r#""iss":"{}""#, id.subject())));
    }

    #[test]
    fn a_nonce_with_a_quote_in_it_does_not_break_the_claims() {
        let id = Identity::generate();
        let token = id.assertion("a\"b", "n\"x").unwrap();
        let (_, payload, _) = jws_parts(&token).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(parsed["nonce"], "n\"x");
        assert_eq!(parsed["aud"], "a\"b");
    }

    #[test]
    fn the_signature_verifies_against_the_public_key() {
        let id = Identity::generate();
        let token = id.certificate().unwrap();
        let (_, _, sig) = jws_parts(&token).unwrap();
        let signing_input = token.rsplit_once('.').unwrap().0;
        let sig = Signature::from_slice(&sig).unwrap();
        id.key
            .verifying_key()
            .verify(signing_input.as_bytes(), &sig)
            .expect("our own signature verifies");
    }

    #[test]
    fn claims_are_valid_json() {
        let id = Identity::generate();
        for token in [id.certificate().unwrap(), id.assertion("h", "n").unwrap()] {
            let (_, payload, _) = jws_parts(&token).unwrap();
            serde_json::from_str::<serde_json::Value>(&payload).expect("claims parse");
        }
    }
}
