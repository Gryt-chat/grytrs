use std::io::Read;

use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::{HeaderMap, StatusCode};
use serde_json::{Value, json};

use crate::http::{Res, json};

fn refuse(status: StatusCode, error: &str, message: &str) -> Res {
    json(status, &json!({ "error": error, "message": message }))
}

fn invalid(status: StatusCode, message: &str) -> Res {
    refuse(status, "invalid_body", message)
}

fn too_large(limit: usize) -> Res {
    refuse(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", &format!("The body is too large. The limit is {} KB.", (limit as f64 / 1024.0).round()))
}

fn is_type(headers: &HeaderMap, ty: &str, sub: &str) -> bool {
    let has_body = headers.contains_key("transfer-encoding")
        || headers.get("content-length").and_then(|v| v.to_str().ok()).is_some_and(|v| !crate::polls::js_number(&Value::String(v.into())).is_nan());
    let parsed = headers.get("content-type").and_then(|v| v.to_str().ok()).and_then(crate::multipart::content_type);
    has_body && parsed.is_some_and(|(t, s, _)| t == ty && s == sub)
}

pub(crate) fn is_json(headers: &HeaderMap) -> bool {
    is_type(headers, "application", "json")
}

pub(crate) async fn read_raw(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Vec<u8>, Res> {
    if !is_type(headers, "application", "octet-stream") {
        return Ok(Vec::new());
    }
    read_bytes(headers, body, limit).await
}

pub(crate) async fn read(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Value, Res> {
    if !is_json(headers) {
        return Ok(json!({}));
    }
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let charset = header("content-type").and_then(crate::multipart::content_type).and_then(|(_, _, p)| p.into_iter().find(|(n, _)| n == "charset").map(|(_, v)| v.to_lowercase())).unwrap_or("utf-8".into());
    if !charset.starts_with("utf-") {
        return Err(invalid(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("unsupported charset \"{}\"", charset.to_uppercase())));
    }
    let bytes = read_bytes(headers, body, limit).await?;
    let text = decode(&bytes, &charset);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.is_empty() {
        return Ok(json!({}));
    }
    let first = text.trim_start_matches([' ', '\t', '\n', '\r']).chars().next();
    let parsed = matches!(first, Some('{' | '[')).then(|| serde_json::from_str::<Value>(text).ok()).flatten();
    parsed.ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "invalid_json", "The body isn't valid JSON."))
}

fn decode(bytes: &[u8], charset: &str) -> String {
    let (big, bytes) = match (charset, bytes) {
        ("utf-16be", _) => (true, bytes),
        ("utf-16le", _) => (false, bytes),
        ("utf-16", [0xfe, 0xff, rest @ ..]) => (true, rest),
        ("utf-16", [0xff, 0xfe, rest @ ..]) => (false, rest),
        ("utf-16", _) => (false, bytes),
        _ => return String::from_utf8_lossy(bytes).into_owned(),
    };
    let units = bytes.chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) });
    char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect()
}

async fn read_bytes(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Vec<u8>, Res> {
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let encoding = header("content-encoding").unwrap_or("identity").to_lowercase();
    if !matches!(encoding.as_str(), "identity" | "gzip" | "deflate") {
        return Err(invalid(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("unsupported content encoding \"{encoding}\"")));
    }
    let length = header("content-length").filter(|_| encoding == "identity").and_then(|v| crate::js::trim(v).parse::<usize>().ok());
    if length.is_some_and(|n| n > limit) {
        return Err(too_large(limit));
    }
    let raw_cap = if encoding == "identity" { limit } else { usize::MAX };
    let mut raw = Vec::new();
    let mut body = body;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { return Err(invalid(StatusCode::BAD_REQUEST, "request aborted")) };
        if let Ok(data) = frame.into_data() {
            raw.extend_from_slice(&data);
            if raw.len() > raw_cap {
                return Err(too_large(limit));
            }
        }
    }
    if length.is_some_and(|n| n != raw.len()) {
        return Err(invalid(StatusCode::BAD_REQUEST, "request size did not match content length"));
    }
    match encoding.as_str() {
        "gzip" => inflate(flate2::read::MultiGzDecoder::new(&raw[..]), limit),
        "deflate" => inflate(flate2::read::ZlibDecoder::new(&raw[..]), limit),
        _ => Ok(raw),
    }
}

fn inflate(mut r: impl Read, limit: usize) -> Result<Vec<u8>, Res> {
    let mut out = Vec::new();
    match r.by_ref().take(limit as u64 + 1).read_to_end(&mut out) {
        Ok(_) if out.len() > limit => Err(too_large(limit)),
        Ok(_) => Ok(out),
        Err(_) => Err(invalid(StatusCode::BAD_REQUEST, "incorrect header check")),
    }
}

#[cfg(test)]
mod tests {
    use super::decode;

    fn utf16(text: &str, big: bool) -> Vec<u8> {
        text.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() }).collect()
    }

    #[test]
    fn utf16_bodies_decode_by_charset_and_bom() {
        let text = "{\"a\":\"æ😀\"}";
        assert_eq!(decode(&utf16(text, false), "utf-16le"), text);
        assert_eq!(decode(&utf16(text, true), "utf-16be"), text);
        assert_eq!(decode(&utf16(text, false), "utf-16"), text);
        let mut be = vec![0xfe, 0xff];
        be.extend(utf16(text, true));
        assert_eq!(decode(&be, "utf-16"), text);
        let mut le = vec![0xff, 0xfe];
        le.extend(utf16(text, false));
        assert_eq!(decode(&le, "utf-16"), text);
    }

    #[test]
    fn utf8_stays_utf8() {
        assert_eq!(decode("{\"a\":\"æ\"}".as_bytes(), "utf-8"), "{\"a\":\"æ\"}");
    }
}
