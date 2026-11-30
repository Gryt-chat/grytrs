pub const CHAT_CACHE_TTL_MS: f64 = 2.0 * 60.0 * 1000.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Meta {
    pub last_fetched_at_ms: Option<f64>,
    pub rate_limited_until_ms: Option<f64>,
}

pub fn should_fetch_history(conversation_id: &str, connected: bool, has_cache: bool, meta: Option<&Meta>, now: f64) -> bool {
    let fetched = meta.and_then(|m| m.last_fetched_at_ms).filter(|&t| t != 0.0 && !t.is_nan());
    let is_stale = fetched.is_none_or(|t| now - t > CHAT_CACHE_TTL_MS);
    let until = meta.and_then(|m| m.rate_limited_until_ms).filter(|t| !t.is_nan()).unwrap_or(0.0);
    let blocked_by_backoff = until > now;
    !conversation_id.is_empty() && connected && (!has_cache || is_stale) && !blocked_by_backoff
}
