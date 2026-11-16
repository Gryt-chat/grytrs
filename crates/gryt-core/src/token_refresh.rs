//! The client's `tokenRefreshSchedule.ts` and `getTokenExpiryTime`: when to
//! refresh one server's access token. Planned from its own expiry and offset
//! per host, so servers that handed out tokens in the same second aren't all
//! asked at once.

use base64::Engine;

pub const REFRESH_LEAD_MS: f64 = 6.0 * 60_000.0;
pub const REFRESH_SPREAD_MS: f64 = 2.0 * 60_000.0;
/// The soonest a refresh goes, since at start-up every token may already be due.
pub const MIN_REFRESH_DELAY_MS: f64 = 3_000.0;
pub const SOON_SPREAD_MS: f64 = 5_000.0;
/// Answered or not, look again this much later. An answer re-plans before then.
pub const RETRY_DELAY_MS: f64 = 4.0 * 60_000.0;

/// `hostOffsetMs`: FNV-1a over the host's UTF-16 units, modulo `spread`.
pub fn host_offset_ms(host: &str, spread: f64) -> f64 {
    let mut hash: u32 = 2_166_136_261;
    for unit in host.encode_utf16() {
        hash ^= unit as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    hash as f64 % spread
}

/// `refreshDelayMs`. A NaN expiry, which a token with no `exp` gives, comes back
/// as NaN, and a timer reads that as now.
pub fn refresh_delay_ms(host: &str, expires_at_ms: Option<f64>, now_ms: f64) -> f64 {
    let soonest = MIN_REFRESH_DELAY_MS + host_offset_ms(host, SOON_SPREAD_MS);
    let Some(expires) = expires_at_ms else { return soonest };
    let due = expires - REFRESH_LEAD_MS - host_offset_ms(host, REFRESH_SPREAD_MS);
    let wait = due - now_ms;
    if wait.is_nan() { f64::NAN } else { soonest.max(wait) }
}

/// `getTokenExpiryTime`: the JWT's `exp` in milliseconds. `None` where `jwtDecode`
/// throws; NaN where it decodes but carries no numeric `exp`.
pub fn token_expiry_ms(token: &str) -> Option<f64> {
    let payload = token.split('.').nth(1)?;
    let trimmed = payload.trim_end_matches('=');
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(trimmed).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    // `.exp` on null throws; on a number or an array it's undefined, so NaN.
    let exp = match &value {
        serde_json::Value::Null => return None,
        serde_json::Value::Object(o) => o.get("exp").map_or(f64::NAN, crate::js::number),
        _ => f64::NAN,
    };
    Some(exp * 1000.0)
}
