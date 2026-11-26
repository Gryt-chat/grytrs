//! Compact JWS the way jose's `jwtVerify` checks it, for ES256 only, and the
//! server's own HS256 tokens the way jsonwebtoken writes and reads them.

use base64::Engine as _;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, URL_SAFE_NO_PAD};
use base64::engine::DecodePaddingMode;
use hmac::{Hmac, Mac};
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::{Map, Value};
use sha2::Sha256;

pub type Claims = Map<String, Value>;

/// jose decodes with `Uint8Array.fromBase64`, which takes padding and stray low bits.
const LOOSE: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true),
);

pub fn b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Lenient, as jose's decoder is.
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    LOOSE.decode(s).ok()
}

fn object(part: &str) -> Option<Claims> {
    match serde_json::from_slice(&LOOSE.decode(part).ok()?).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

/// jose's `decodeJwt`: the claims, unverified.
pub fn decode(token: &str) -> Result<Claims, String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || parts[1].is_empty() {
        return Err("Invalid JWT".into());
    }
    object(parts[1]).ok_or_else(|| "Invalid JWT Claims Set".into())
}

/// `importJWK(jwk, "ES256")`. Coordinates must be canonical base64url, since the
/// thumbprint is over the text: a padded spelling would be a second id for one key.
pub fn import_p256(jwk: &Claims) -> Result<VerifyingKey, String> {
    let coord = |k: &str| {
        jwk.get(k).and_then(Value::as_str).and_then(|s| URL_SAFE_NO_PAD.decode(s).ok()).filter(|b| b.len() == 32)
    };
    let (Some(x), Some(y)) = (coord("x"), coord("y")) else {
        return Err("Invalid EC JWK coordinates".into());
    };
    let point = p256::EncodedPoint::from_affine_coordinates(x.as_slice().into(), y.as_slice().into(), false);
    VerifyingKey::from_encoded_point(&point).map_err(|_| "Invalid EC JWK: not a point on P-256".into())
}

#[derive(Default)]
pub struct Checks<'a> {
    pub issuer: Option<&'a str>,
    pub audience: Option<&'a str>,
    pub tolerance: i64,
}

#[derive(Debug, PartialEq)]
pub enum VerifyError {
    /// Separate so the caller can work out how far the signer's clock is off.
    Expired,
    Other(String),
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Expired => f.write_str("\"exp\" claim timestamp check failed"),
            Self::Other(m) => f.write_str(m),
        }
    }
}

fn other<T>(m: &str) -> Result<T, VerifyError> {
    Err(VerifyError::Other(m.into()))
}

/// The protected header, once it's passed the checks jose makes before choosing a key.
pub fn es256_header(token: &str) -> Result<Claims, VerifyError> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return other("Invalid Compact JWS");
    }
    let Some(header) = object(parts[0]) else { return other("JWS Protected Header is invalid") };
    // jose would accept `crit: ["b64"]`; no client sends `crit`, so any is refused.
    if header.contains_key("crit") {
        return other("JWS \"crit\" Header Parameter is not supported");
    }
    match header.get("alg").and_then(Value::as_str) {
        Some("ES256") => Ok(header),
        Some(a) if !a.is_empty() => other("\"alg\" (Algorithm) Header Parameter value not allowed"),
        _ => other("JWS \"alg\" (Algorithm) Header Parameter missing or invalid"),
    }
}

/// `jwtVerify(token, key, { algorithms: ["ES256"], ...checks })`. `now` is unix seconds.
pub fn verify_es256(token: &str, key: &VerifyingKey, checks: &Checks, now: i64) -> Result<Claims, VerifyError> {
    es256_header(token)?;
    let (input, sig) = token.rsplit_once('.').expect("three parts");
    let Ok(sig) = LOOSE.decode(sig) else { return other("Failed to base64url decode the signature") };
    let ok = Signature::from_slice(&sig).is_ok_and(|s| key.verify(input.as_bytes(), &s).is_ok());
    if !ok {
        return other("signature verification failed");
    }
    let Some(claims) = object(input.split_once('.').expect("three parts").1) else {
        return other("JWT Claims Set must be a top-level JSON object");
    };
    check_claims(&claims, checks, now)?;
    Ok(claims)
}

fn check_claims(c: &Claims, checks: &Checks, now: i64) -> Result<(), VerifyError> {
    if checks.issuer.is_some() && !c.contains_key("iss") {
        return other("missing required \"iss\" claim");
    }
    if checks.audience.is_some() && !c.contains_key("aud") {
        return other("missing required \"aud\" claim");
    }
    if let Some(iss) = checks.issuer
        && c.get("iss").and_then(Value::as_str) != Some(iss)
    {
        return other("unexpected \"iss\" claim value");
    }
    if let Some(aud) = checks.audience {
        let ok = match c.get("aud") {
            Some(Value::String(s)) => s == aud,
            Some(Value::Array(a)) => a.iter().any(|v| v.as_str() == Some(aud)),
            _ => false,
        };
        if !ok {
            return other("unexpected \"aud\" claim value");
        }
    }
    let date = |k: &str| match c.get(k) {
        None => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(_) => Err(VerifyError::Other(format!("\"{k}\" claim must be a number"))),
    };
    let (now, tol) = (now as f64, checks.tolerance as f64);
    date("iat")?;
    if date("nbf")?.is_some_and(|nbf| nbf > now + tol) {
        return other("\"nbf\" claim timestamp check failed");
    }
    if date("exp")?.is_some_and(|exp| exp <= now - tol) {
        return Err(VerifyError::Expired);
    }
    Ok(())
}

const HS256_HEADER: &str = r#"{"alg":"HS256","typ":"JWT"}"#;

/// `jwt.sign(claims, secret, { expiresIn })`: `iat` and `exp` go after the claims.
pub fn sign_hs256(claims: &Claims, secret: &str, now: i64, lifetime_secs: i64) -> String {
    let mut c = claims.clone();
    c.insert("iat".into(), now.into());
    c.insert("exp".into(), (now + lifetime_secs).into());
    let input = format!("{}.{}", b64url(HS256_HEADER.as_bytes()), b64url(Value::Object(c).to_string().as_bytes()));
    format!("{input}.{}", b64url(&hs256(secret, &input)))
}

fn hs256(secret: &str, input: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    mac.update(input.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// `jwt.verify(token, secret)`. HS256 alone: jsonwebtoken would also take HS384 and
/// HS512, which only a holder of the secret could make, and the server makes none.
pub fn verify_hs256(token: &str, secret: &str, now: i64, ignore_expiration: bool) -> Option<Claims> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || object(parts[0])?.get("alg")?.as_str()? != "HS256" {
        return None;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(format!("{}.{}", parts[0], parts[1]).as_bytes());
    // Strict decoding: jws compares the signature as canonical base64url text.
    mac.verify_slice(&URL_SAFE_NO_PAD.decode(parts[2]).ok()?).ok()?;
    let claims = object(parts[1])?;
    let date = |k: &str| match claims.get(k) {
        None => Some(None),
        Some(v) => v.as_f64().map(Some),
    };
    if date("nbf")?.is_some_and(|nbf| nbf > now as f64) {
        return None;
    }
    if !ignore_expiration && date("exp")?.is_some_and(|exp| now as f64 >= exp) {
        return None;
    }
    Some(claims)
}
