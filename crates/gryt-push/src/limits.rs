//! `limits.ts`: counts per key over a sliding window, in memory. A restart forgetting them costs
//! at most one window.

use std::collections::HashMap;

pub struct RateLimiter {
    window_ms: i64,
    max: usize,
    hits: HashMap<String, Vec<i64>>,
}

impl RateLimiter {
    pub fn new(window_ms: i64, max: usize) -> Self {
        RateLimiter { window_ms, max, hits: HashMap::new() }
    }

    /// Records the attempt when it's allowed. A refused one costs nothing more. 0 is no limit.
    pub fn take(&mut self, key: &str, now: i64) -> bool {
        if self.max == 0 {
            return true;
        }
        let since = now - self.window_ms;
        let recent = self.hits.entry(key.to_string()).or_default();
        recent.retain(|&t| t > since);
        if recent.len() >= self.max {
            return false;
        }
        recent.push(now);
        true
    }

    pub fn prune(&mut self, now: i64) {
        let since = now - self.window_ms;
        self.hits.retain(|_, times| {
            times.retain(|&t| t > since);
            !times.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_slides() {
        let mut l = super::RateLimiter::new(1000, 2);
        assert!(l.take("a", 0) && l.take("a", 500) && !l.take("a", 999));
        assert!(l.take("a", 1001) && !l.take("a", 1400) && l.take("b", 1400));
        l.prune(5000);
        assert!(l.hits.is_empty());
        assert!((0..50).all(|t| super::RateLimiter::new(1000, 0).take("a", t)));
    }
}
