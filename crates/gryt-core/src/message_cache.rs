//! The fetch decision in `chatEventHandlers.ts`: `shouldFetchHistory` and the
//! two-minute life of a cached channel.

pub const CHAT_CACHE_TTL_MS: f64 = 2.0 * 60.0 * 1000.0;

/// `MessageCacheMeta`, one per conversation.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Meta {
    pub last_fetched_at_ms: Option<f64>,
    /// Set from a `rate_limited` refusal's `retryAfterMs`.
    pub rate_limited_until_ms: Option<f64>,
}

/// `shouldFetchHistory`: a channel with no copy here, or one older than two minutes,
/// is fetched, unless a rate limit is still holding it.
pub fn should_fetch_history(conversation_id: &str, connected: bool, has_cache: bool, meta: Option<&Meta>, now: f64) -> bool {
    // `!meta?.lastFetchedAtMs` and `|| 0`: a zero reads as never.
    let fetched = meta.and_then(|m| m.last_fetched_at_ms).filter(|&t| t != 0.0 && !t.is_nan());
    let is_stale = fetched.is_none_or(|t| now - t > CHAT_CACHE_TTL_MS);
    let until = meta.and_then(|m| m.rate_limited_until_ms).filter(|t| !t.is_nan()).unwrap_or(0.0);
    let blocked_by_backoff = until > now;
    !conversation_id.is_empty() && connected && (!has_cache || is_stale) && !blocked_by_backoff
}
