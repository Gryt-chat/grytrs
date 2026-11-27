//! `auth.ts`: the app key, and the identity assertion checked the way jose's `jwtVerify` with
//! `EmbeddedJWK` checks it under Node's WebCrypto.

use std::collections::HashMap;

use base64::Engine as _;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, URL_SAFE_NO_PAD};
use base64::engine::DecodePaddingMode;
use p256::ecdsa::signature::Verifier as _;
use p256::ecdsa::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::http::HttpError;
use crate::json::{self, Obj, Value};

pub const REPORT_AUDIENCE: &str = "gryt:reports";
const MAX_AGE_S: f64 = 300.0;
const TOLERANCE_S: f64 = 60.0;

fn app_id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    let tail = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-');
    !b.is_empty() && b.len() <= 31 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) && b[1..].iter().all(tail)
}

/// Which app is submitting. One answer for "no such app" and "wrong key".
pub fn check_app_key(app_id: Option<&str>, app_key: Option<&str>, keys: &HashMap<String, String>, allow_unkeyed: bool) -> Result<String, HttpError> {
    let Some(app_id) = app_id else {
        if allow_unkeyed {
            return Ok("unknown".into());
        }
        return Err(HttpError::new(401, "missing_app", "X-Gryt-App header is required"));
    };
    if !app_id_ok(app_id) {
        return Err(HttpError::new(400, "invalid_app", "X-Gryt-App is not a valid app id"));
    }
    if allow_unkeyed && keys.is_empty() {
        return Ok(app_id.into());
    }
    let ok = match (keys.get(app_id), app_key) {
        (Some(want), Some(got)) => want.len() == got.len() && want.bytes().zip(got.bytes()).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0,
        _ => false,
    };
    if !ok {
        return Err(HttpError::new(401, "bad_app_key", "X-Gryt-App-Key is wrong or missing"));
    }
    Ok(app_id.into())
}

/// atob after jose's `-`/`_` swap: whitespace dropped, padding only where it completes a block.
pub(crate) fn jose_b64(s: &str) -> Option<Vec<u8>> {
    if s.contains(['+', '/']) {
        return None;
    }
    let t: String = s.chars().filter(|c| !matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ')).collect();
    let mut t = t.as_str();
    if t.len().is_multiple_of(4) {
        t = t.strip_suffix("==").or_else(|| t.strip_suffix('=')).unwrap_or(t);
    }
    if t.len() % 4 == 1 || !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return None;
    }
    const LOOSE: GeneralPurpose = GeneralPurpose::new(&base64::alphabet::URL_SAFE, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::RequireNone).with_decode_allow_trailing_bits(true));
    LOOSE.decode(t).ok()
}

/// Node's own base64 reader, which JWK import uses: other characters skipped, `=` ends it, and
/// a UTF-16 unit is cut to its low byte first.
fn node_b64(s: &[u16]) -> Vec<u8> {
    let sextet = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut bits: Vec<u8> = Vec::new();
    for &u in s {
        let c = u as u8;
        match sextet(c) {
            Some(v) => bits.push(v),
            None if c == b'=' => break,
            None => {}
        }
    }
    let mut out = Vec::new();
    for g in bits.chunks(4) {
        if g.len() >= 2 {
            out.push(g[0] << 2 | g[1] >> 4);
        }
        if g.len() >= 3 {
            out.push(g[1] << 4 | g[2] >> 2);
        }
        if g.len() == 4 {
            out.push(g[2] << 6 | g[3]);
        }
    }
    out
}

/// Any spelling Node reads as the same number is the same key, with its own thumbprint (GRYT-2343).
fn coordinate(v: Option<&Value>) -> Option<[u8; 32]> {
    let Some(Value::Str(s)) = v else { return None };
    let bytes = node_b64(s);
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len());
    let n = &bytes[start..];
    if n.len() > 32 {
        return None;
    }
    let mut out = [0; 32];
    out[32 - n.len()..].copy_from_slice(n);
    Some(out)
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn is(v: Option<&Value>, text: &str) -> bool {
    matches!(v, Some(Value::Str(s)) if *s == json::u(text))
}

/// `EmbeddedJWK`, then `importKey` under WebCrypto: a public P-256 key usable for verify.
fn embedded_key(header: &Obj) -> Option<VerifyingKey> {
    let Some(Value::Obj(jwk)) = header.get("jwk") else { return None };
    if jwk.get("ext").is_some_and(|e| !matches!(e, Value::Bool(_))) {
        return None;
    }
    if let Some(ops) = jwk.get("key_ops") {
        let Value::Arr(ops) = ops else { return None };
        if ops.len() != 1 || !is(ops.first(), "verify") {
            return None;
        }
    }
    let plain = |k: &str, want: &str| jwk.get(k).is_none() || is(jwk.get(k), want);
    if !plain("use", "sig") || !plain("alg", "ES256") || !is(jwk.get("kty"), "EC") || !is(jwk.get("crv"), "P-256") {
        return None;
    }
    if jwk.get("d").is_some() || truthy(jwk.get("priv")) {
        return None;
    }
    let (x, y) = (coordinate(jwk.get("x"))?, coordinate(jwk.get("y"))?);
    let point = p256::EncodedPoint::from_affine_coordinates(&x.into(), &y.into(), false);
    VerifyingKey::from_encoded_point(&point).ok()
}

fn object(part: &str) -> Option<Obj> {
    let bytes = jose_b64(part)?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    json::into_obj(json::parse(&json::u(text))?)
}

/// `crit` as jose's `validateCrit` and `validateB64` read it; true when the payload is base64url.
fn crit_ok(h: &Obj) -> Option<bool> {
    let Some(crit) = h.get("crit") else { return Some(true) };
    let Value::Arr(names) = crit else { return None };
    if names.is_empty() {
        return None;
    }
    let mut b64 = false;
    for n in names {
        if !is(Some(n), "b64") || matches!(h.get("b64"), None | Some(Value::Null)) {
            return None;
        }
        b64 = true;
    }
    match (b64, h.get("b64")) {
        (true, Some(Value::Bool(b))) => Some(*b),
        (true, _) => None,
        _ => Some(true),
    }
}

/// jose's `jwtVerify` with every option `verifyIdentity` passes. `now_s` is unix seconds.
fn jwt_verify(token: &str, now_s: f64) -> Option<(Obj, Obj)> {
    let parts: Vec<&str> = token.split('.').collect();
    let [h, p, sig] = parts[..] else { return None };
    let header = object(h)?;
    let b64 = crit_ok(&header)?;
    if !is(header.get("alg"), "ES256") {
        return None;
    }
    let key = embedded_key(&header)?;
    let sig = jose_b64(sig)?;
    let input = format!("{h}.{p}");
    Signature::from_slice(&sig).ok().filter(|s| key.verify(input.as_bytes(), s).is_ok())?;
    if !b64 {
        return None;
    }
    let claims = object(p)?;
    for c in ["sub", "jti", "iat", "exp", "aud"] {
        claims.get(c)?;
    }
    let aud = match claims.get("aud") {
        Some(Value::Str(s)) => *s == json::u(REPORT_AUDIENCE),
        Some(Value::Arr(a)) => a.iter().any(|v| is(Some(v), REPORT_AUDIENCE)),
        _ => false,
    };
    if !aud {
        return None;
    }
    let date = |k: &str| match claims.get(k) {
        None => Some(None),
        Some(Value::Num(n)) => Some(Some(*n)),
        Some(_) => None,
    };
    let iat = date("iat")??;
    if date("nbf")?.is_some_and(|nbf| nbf > now_s + TOLERANCE_S) || date("exp")?.is_some_and(|exp| exp <= now_s - TOLERANCE_S) {
        return None;
    }
    let age = now_s - iat;
    if age - TOLERANCE_S > MAX_AGE_S || age < -TOLERANCE_S {
        return None;
    }
    Some((header, claims))
}

pub struct Verified {
    pub subject: String,
    pub jti: String,
    pub expires_at_ms: f64,
}

fn bad(message: &str) -> HttpError {
    HttpError::new(401, "bad_signature", message)
}

/// `verifyIdentity` up to the replay check, which the caller makes against the database.
pub fn verify_identity(token: &str, body: &[u8], now_ms: i64) -> Result<Verified, HttpError> {
    let Some((header, claims)) = jwt_verify(token, (now_ms / 1000) as f64) else {
        return Err(bad("Identity assertion did not verify"));
    };
    let Some(Value::Obj(jwk)) = header.get("jwk") else { return Err(bad("Assertion carries no public key")) };
    let mut parts = Obj::default();
    for k in ["crv", "kty", "x", "y"] {
        match jwk.get(k) {
            Some(Value::Str(s)) if !s.is_empty() => parts.0.push((json::u(k), Value::Str(s.clone()))),
            // jose throws JWKInvalid, a 500. Needs a signature by the key at x = 0, which nobody holds.
            _ => return Err(HttpError::internal()),
        }
    }
    let subject = URL_SAFE_NO_PAD.encode(Sha256::digest(json::stringify(&Value::Obj(parts)).as_bytes()));
    if !is(claims.get("sub"), &subject) {
        return Err(bad("Assertion subject is not this key's thumbprint"));
    }
    if !is(claims.get("bh"), &URL_SAFE_NO_PAD.encode(Sha256::digest(body))) {
        return Err(bad("Assertion was not signed over this body"));
    }
    let jti = match claims.get("jti") {
        Some(Value::Str(s)) => json::utf8(s),
        Some(v) => js_string(v),
        None => "undefined".into(),
    };
    let exp = match claims.get("exp") {
        Some(Value::Num(n)) => *n,
        _ => f64::NAN,
    };
    Ok(Verified { subject, jti, expires_at_ms: exp * 1000.0 })
}

/// `String(v)` for a JSON value.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => json::number(*n),
        Value::Str(s) => json::utf8(s),
        Value::Arr(a) => a.iter().map(|e| if matches!(e, Value::Null) { String::new() } else { js_string(e) }).collect::<Vec<_>>().join(","),
        Value::Obj(_) => "[object Object]".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_keys() {
        let keys = HashMap::from([("mobile".to_string(), "k1".to_string())]);
        assert_eq!(check_app_key(Some("mobile"), Some("k1"), &keys, false).ok().as_deref(), Some("mobile"));
        assert_eq!(check_app_key(Some("mobile"), Some("k2"), &keys, false).err().map(|e| e.code), Some("bad_app_key"));
        assert_eq!(check_app_key(Some("Mobile"), None, &keys, false).err().map(|e| e.code), Some("invalid_app"));
        assert_eq!(check_app_key(None, None, &keys, true).ok().as_deref(), Some("unknown"));
        assert!(app_id_ok("a") && app_id_ok(&"a".repeat(31)) && !app_id_ok(&"a".repeat(32)) && !app_id_ok("-a") && !app_id_ok("a\n"));
    }

    #[test]
    fn base64_readers() {
        assert_eq!(jose_b64("aGk"), Some(b"hi".to_vec()));
        assert_eq!(jose_b64(" aG k"), Some(b"hi".to_vec()));
        assert_eq!(jose_b64("aGk="), Some(b"hi".to_vec()));
        assert_eq!((jose_b64("aGk=="), jose_b64("aG+k"), jose_b64("a")), (None, None, None));
        assert_eq!(node_b64(&json::u("aG!k=zz")), b"hi".to_vec());
    }
}
