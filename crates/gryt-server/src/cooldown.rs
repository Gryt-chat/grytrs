//! The wrong-invite cooldown from `socket/handlers/joinHelpers.ts`, per address and identity and per
//! address alone, so cycling identities from one address is caught too. Not a rate limit: the
//! flag that turns those off leaves this on, as in TS.

use std::collections::HashMap;
use std::sync::OnceLock;

struct Settings {
    max_retries: u32,
    window_ms: i64,
    base_ms: i64,
    max_ms: i64,
    ip_max_retries: u32,
}

/// `parseInt(v, 10) || fallback`, clamped. Read once, as TS reads them when the module loads.
fn settings() -> &'static Settings {
    static S: OnceLock<Settings> = OnceLock::new();
    S.get_or_init(|| {
        let env = |k: &str, d: i64| std::env::var(k).ok().and_then(|v| crate::js::parse_int(&v)).filter(|n| *n != 0).unwrap_or(d);
        let base = env("SERVER_INVITE_RETRY_COOLDOWN_MS", 60_000).clamp(1_000, 86_400_000);
        Settings {
            max_retries: env("SERVER_INVITE_MAX_RETRIES", 8).clamp(1, 50) as u32,
            window_ms: env("SERVER_INVITE_RETRY_WINDOW_MS", 300_000).clamp(10_000, 3_600_000),
            base_ms: base,
            max_ms: env("SERVER_INVITE_MAX_COOLDOWN_MS", 3_600_000).min(86_400_000).max(base),
            ip_max_retries: env("SERVER_INVITE_IP_MAX_RETRIES", 20).clamp(1, 200) as u32,
        }
    })
}

#[derive(Clone, Copy)]
struct Counter {
    count: u32,
    lockouts: u32,
    window_start: i64,
    until: i64,
}

#[derive(Default)]
pub(crate) struct Cooldowns {
    by_key: HashMap<String, Counter>,
    by_ip: HashMap<String, Counter>,
    swept: i64,
}

/// `getState`: a window that has passed starts over, and a lockout long gone is forgotten.
fn counter<'a>(map: &'a mut HashMap<String, Counter>, key: &str, now: i64, s: &Settings) -> &'a mut Counter {
    let fresh = Counter { count: 0, lockouts: 0, window_start: now, until: 0 };
    let c = map.entry(key.to_string()).or_insert(fresh);
    if now - c.window_start > s.window_ms {
        c.count = 0;
        c.window_start = now;
    }
    if c.count == 0 && c.until > 0 && now > c.until + s.window_ms {
        *c = fresh;
    }
    c
}

/// `applyFailure`: one more miss, and a lockout of base × 2^(lockouts-1) at the limit.
fn fail(map: &mut HashMap<String, Counter>, key: &str, max: u32, now: i64, s: &Settings) -> (bool, i64) {
    let c = counter(map, key, now, s);
    if c.until != 0 && now < c.until {
        return (true, (c.until - now).max(0));
    }
    c.count += 1;
    if c.count >= max {
        c.lockouts += 1;
        c.count = 0;
        c.window_start = now;
        let cooldown = (s.base_ms.saturating_mul(1 << (c.lockouts - 1).min(40))).min(s.max_ms);
        c.until = now + cooldown;
        return (true, cooldown);
    }
    (false, 0)
}

impl Cooldowns {
    /// Every ten minutes TS drops what's stale. Only memory: what goes would read as new anyway.
    fn sweep(&mut self, now: i64, s: &Settings) {
        if now - self.swept < 600_000 {
            return;
        }
        self.swept = now;
        let stale = s.window_ms + s.max_ms;
        for map in [&mut self.by_key, &mut self.by_ip] {
            map.retain(|_, c| !(now - c.window_start > stale && now > c.until));
        }
    }

    /// How long until this address and identity may try an invite again, if either is locked out.
    pub fn locked(&mut self, key: &str, ip: &str, now: i64) -> Option<i64> {
        let s = settings();
        self.sweep(now, s);
        let left = |c: &Counter| if c.until != 0 && now < c.until { Some(c.until - now) } else { None };
        let (a, b) = (left(counter(&mut self.by_key, key, now, s)), left(counter(&mut self.by_ip, ip, now, s)));
        if a.is_none() && b.is_none() {
            return None;
        }
        Some(a.unwrap_or(0).max(b.unwrap_or(0)).max(0))
    }

    /// A wrong invite counts against both. Whether either is now locked, and for how long.
    pub fn failed(&mut self, key: &str, ip: &str, now: i64) -> (bool, i64) {
        let s = settings();
        let (a, wait_a) = fail(&mut self.by_key, key, s.max_retries, now, s);
        let (b, wait_b) = fail(&mut self.by_ip, ip, s.ip_max_retries, now, s);
        (a || b, wait_a.max(wait_b))
    }

    pub fn clear(&mut self, key: &str, ip: &str) {
        self.by_key.remove(key);
        self.by_ip.remove(ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_misses_lock_and_the_lockout_doubles() {
        let mut c = Cooldowns::default();
        let t = 1_000_000;
        for _ in 0..7 {
            assert_eq!(c.failed("ip::a", "ip", t), (false, 0));
        }
        assert_eq!(c.failed("ip::a", "ip", t), (true, 60_000));
        assert_eq!(c.locked("ip::a", "ip", t + 1_000), Some(59_000));
        assert_eq!(c.failed("ip::a", "ip", t + 1_000), (true, 59_000));
        assert_eq!(c.locked("ip::a", "ip", t + 60_001), None);
        for _ in 0..7 {
            assert!(!c.failed("ip::a", "ip", t + 60_001).0);
        }
        assert_eq!(c.failed("ip::a", "ip", t + 60_001), (true, 120_000));
        c.clear("ip::a", "ip");
        assert_eq!(c.locked("ip::a", "ip", t + 60_002), None);
        // Twenty misses from one address lock it, whoever it claims to be.
        let mut c = Cooldowns::default();
        for i in 0..19 {
            assert!(!c.failed(&format!("ip::k{i}"), "ip", t).0);
        }
        assert!(c.failed("ip::new", "ip", t).0);
        assert!(c.locked("ip::other", "ip", t + 1).is_some());
    }
}
