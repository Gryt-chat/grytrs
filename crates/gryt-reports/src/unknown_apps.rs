//! `unknownApps.ts`: app ids the desktop app couldn't name, for the game list's daily job.

use std::collections::HashMap;

use crate::http::HttpError;
use crate::json::Value;

pub const MAX_IDS_PER_REQUEST: usize = 20;
pub const MAX_LISTED: i64 = 500;
pub const LISTED_FOR_MS: i64 = 30 * 24 * 60 * 60 * 1000;
pub const PER_HOUR: usize = 12;

/// `cleanIds`: 17 to 20 ASCII digits, deduplicated; anything else in the list is dropped.
pub fn clean_ids(value: &Value) -> Result<Vec<String>, HttpError> {
    let list = match value {
        Value::Obj(o) => o.get("ids"),
        _ => None,
    };
    let Some(Value::Arr(list)) = list else { return Err(HttpError::new(400, "invalid_body", "Expected { ids: [...] }")) };
    let mut ids: Vec<String> = Vec::new();
    for item in list {
        let Value::Str(s) = item else { continue };
        if !(17..=20).contains(&s.len()) || !s.iter().all(|u| (u16::from(b'0')..=u16::from(b'9')).contains(u)) {
            continue;
        }
        let id: String = s.iter().map(|&u| char::from(u as u8)).collect();
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.truncate(MAX_IDS_PER_REQUEST);
    Ok(ids)
}

/// In memory on purpose: the address decides the limit and is never written down.
#[derive(Default)]
pub struct Recent(HashMap<String, Vec<i64>>);

impl Recent {
    pub fn within_limit(&mut self, key: &str, now: i64, per_hour: usize) -> bool {
        let since = now - 60 * 60 * 1000;
        let mut times: Vec<i64> = self.0.remove(key).unwrap_or_default().into_iter().filter(|&t| t >= since).collect();
        if times.len() >= per_hour {
            self.0.insert(key.into(), times);
            return false;
        }
        times.push(now);
        self.0.insert(key.into(), times);
        if self.0.len() > 50_000 {
            self.0.clear();
        }
        true
    }
}

/// `mayReadUnknownApps`: a bearer token, compared whole.
pub fn may_read(authorization: Option<&str>, token: Option<&str>) -> bool {
    let (Some(token), Some(given)) = (token, authorization.and_then(|a| a.strip_prefix("Bearer "))) else { return false };
    given.len() == token.len() && given.bytes().zip(token.bytes()).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::{self, parse};

    fn ids(text: &str) -> Result<Vec<String>, u16> {
        clean_ids(&parse(&json::u(text)).unwrap()).map_err(|e| e.status)
    }

    #[test]
    fn keeps_snowflakes_once() {
        let r = ids(r#"{"ids":["12345678901234567","12345678901234567","1234567890123456","123456789012345678901","a2345678901234567",5,"٣2345678901234567"]}"#);
        assert_eq!(r, Ok(vec!["12345678901234567".to_string()]));
    }

    #[test]
    fn refuses_other_shapes() {
        for t in ["null", "[]", "5", r#"{"ids":"x"}"#, "{}"] {
            assert_eq!(ids(t), Err(400), "{t}");
        }
    }

    #[test]
    fn stops_at_twenty() {
        let list: Vec<String> = (0..30).map(|i| format!("\"{}\"", 10_000_000_000_000_000u64 + i)).collect();
        assert_eq!(ids(&format!("{{\"ids\":[{}]}}", list.join(","))).unwrap().len(), 20);
    }

    #[test]
    fn limit_is_twelve_an_hour() {
        let mut r = Recent::default();
        assert!((0..12).all(|i| r.within_limit("a", i, PER_HOUR)));
        assert!(!r.within_limit("a", 13, PER_HOUR));
        assert!(r.within_limit("b", 13, PER_HOUR));
        assert!(r.within_limit("a", 3_600_000 + 1, PER_HOUR));
    }

    #[test]
    fn bearer_must_match() {
        assert!(may_read(Some("Bearer t0k"), Some("t0k")));
        assert!(!may_read(Some("Bearer t0"), Some("t0k")));
        assert!(!may_read(Some("bearer t0k"), Some("t0k")));
        assert!(!may_read(Some("Bearer t0k"), None));
        assert!(!may_read(None, Some("t0k")));
    }
}
