//! body-parser 1.20's `json()` as Express runs it, with `apiErrorHandler`'s answers to its
//! refusals. A body that isn't JSON by its type reads as `{}`, as `req.body` starts out.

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

/// `typeis.hasBody` and `typeis(req, type)`.
fn is_type(headers: &HeaderMap, ty: &str, sub: &str) -> bool {
    let has_body = headers.contains_key("transfer-encoding")
        || headers.get("content-length").and_then(|v| v.to_str().ok()).is_some_and(|v| !crate::polls::js_number(&Value::String(v.into())).is_nan());
    let parsed = headers.get("content-type").and_then(|v| v.to_str().ok()).and_then(crate::multipart::content_type);
    has_body && parsed.is_some_and(|(t, s, _)| t == ty && s == sub)
}

pub(crate) fn is_json(headers: &HeaderMap) -> bool {
    is_type(headers, "application", "json")
}

/// `express.raw({ type: "application/octet-stream" })`: the bytes, or empty for another type.
pub(crate) async fn read_raw(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Vec<u8>, Res> {
    if !is_type(headers, "application", "octet-stream") {
        return Ok(Vec::new());
    }
    read_bytes(headers, body, limit).await
}

/// Reads and parses the body, held to `limit` bytes after any inflating.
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
    // iconv-lite drops a BOM on the way in. shortcut: UTF-16 bodies read as UTF-8.
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.is_empty() {
        return Ok(json!({}));
    }
    let first = text.trim_start_matches([' ', '\t', '\n', '\r']).chars().next();
    let parsed = matches!(first, Some('{' | '[')).then(|| serde_json::from_str::<Value>(text).ok()).flatten();
    parsed.ok_or_else(|| refuse(StatusCode::BAD_REQUEST, "invalid_json", "The body isn't valid JSON."))
}

/// raw-body under body-parser: inflated, and held to `limit` before and after.
async fn read_bytes(headers: &HeaderMap, body: Incoming, limit: usize) -> Result<Vec<u8>, Res> {
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok());
    let encoding = header("content-encoding").unwrap_or("identity").to_lowercase();
    if !matches!(encoding.as_str(), "identity" | "gzip" | "deflate") {
        return Err(invalid(StatusCode::UNSUPPORTED_MEDIA_TYPE, &format!("unsupported content encoding \"{encoding}\"")));
    }
    // raw-body knows the length only for a body it reads as sent.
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
