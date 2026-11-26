//! A PKCS#8 PEM to DER, for the APNs `.p8` and the Firebase service account key. shortcut: only
//! `BEGIN PRIVATE KEY`, which is what Apple and Google hand out; Node also takes SEC1 and PKCS#1.

use base64::Engine;

pub fn pkcs8(pem: &str) -> Option<Vec<u8>> {
    let body = pem.trim().strip_prefix("-----BEGIN PRIVATE KEY-----")?.strip_suffix("-----END PRIVATE KEY-----")?;
    let b64: String = body.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}

/// base64url of `JSON.stringify(v)`, as both JWTs encode their parts.
pub fn b64_json(v: &serde_json::Value) -> String {
    b64(v.to_string().as_bytes())
}

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}
