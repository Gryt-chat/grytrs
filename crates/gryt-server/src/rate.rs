//! `utils/rateLimiter.ts`: a sliding window per event, caller and address, with an optional score
//! that decays over time and an optional ban. Process-local, as in TS.

use std::collections::{HashMap, VecDeque};

use serde_json::{Value, json};

use crate::http::State;
use crate::socket::Conn;

pub(crate) struct Rule {
    pub limit: usize,
    pub window_ms: i64,
    pub ban_ms: Option<i64>,
    /// Zero for either turns the score off, as a falsy value does in TS.
    pub score_per_action: f64,
    pub max_score: f64,
    pub score_decay_ms: i64,
}

const fn rule(limit: usize, window_ms: i64, score_per_action: f64, max_score: f64, score_decay_ms: i64) -> Rule {
    Rule { limit, window_ms, ban_ms: None, score_per_action, max_score, score_decay_ms }
}

const SETTINGS: Rule = rule(30, 60_000, 1.0, 20.0, 3_000);
const INVITE: Rule = rule(20, 60_000, 1.0, 10.0, 5_000);
const MODERATION: Rule = rule(15, 60_000, 2.0, 10.0, 5_000);

/// The rule each admin event checks first. shortcut: the other handlers' limits come next.
fn admin_rule(event: &str) -> Option<&'static Rule> {
    Some(match event {
        "server:kick" | "server:ban" | "server:unban" | "server:mute" | "server:deafen" | "server:user:replace" => &MODERATION,
        "server:invites:create" | "server:invites:revoke" | "server:joinRequests:list" | "server:joinRequests:decide" => &INVITE,
        "server:settings:update" | "server:roles:set" | "server:roles:add" | "server:roles:remove" | "server:roles:definitions:save"
        | "server:roles:definitions:delete" | "server:roles:defaults:set" | "server:bots:decide" | "server:bots:register" | "server:bots:update"
        | "server:bots:revoke" | "server:bots:policy:set" | "server:channels:upsert" | "server:channels:delete" | "server:channels:reorder"
        | "server:channels:scope:set" | "server:channels:scope:follow" | "server:folders:scope:set" | "server:permissions:template:save"
        | "server:permissions:template:delete" | "server:sidebar:item:upsert" | "server:sidebar:item:delete" | "server:sidebar:reorder" => &SETTINGS,
        _ => return None,
    })
}

#[derive(Debug, PartialEq)]
pub(crate) struct Verdict {
    pub allowed: bool,
    pub retry_after_ms: Option<i64>,
}

#[derive(Default)]
pub(crate) struct Limiter {
    buckets: HashMap<String, VecDeque<i64>>,
    bans: HashMap<String, i64>,
    scores: HashMap<String, (f64, i64)>,
    swept: i64,
}

/// Whole decay steps before the next action scores at or under the max, by the same arithmetic.
fn steps_until_allowed(score: f64, per: f64, max: f64) -> i64 {
    let passes = |steps: f64| (score - steps).max(0.0) + per <= max;
    if per > max {
        return score.ceil() as i64;
    }
    let mut steps = (score + per - max).floor().max(0.0);
    while !passes(steps) {
        steps += 1.0;
    }
    steps as i64
}

impl Limiter {
    /// `evictStale`, once a minute: only memory, since what it drops answers the same.
    fn sweep(&mut self, now: i64) {
        if now - self.swept < 60_000 {
            return;
        }
        self.swept = now;
        self.bans.retain(|_, until| *until > now);
        self.buckets.retain(|_, q| q.back().is_some_and(|t| *t >= now - 60_000));
        self.scores.retain(|_, (score, at)| *score > 0.0 && now - *at <= 300_000);
    }

    pub fn check(&mut self, event: &str, user: Option<&str>, ip: Option<&str>, rule: &Rule, now: i64) -> Verdict {
        self.sweep(now);
        let k = format!("{event}:{}:{}", user.filter(|u| !u.is_empty()).unwrap_or("anonymous"), ip.filter(|i| !i.is_empty()).unwrap_or("unknown"));
        match self.bans.get(&k).copied() {
            Some(until) if until > now => return Verdict { allowed: false, retry_after_ms: Some(until - now) },
            Some(_) => drop(self.bans.remove(&k)),
            None => {}
        }
        if rule.max_score != 0.0 && rule.score_per_action != 0.0 {
            let decay = if rule.score_decay_ms == 0 { 1_000 } else { rule.score_decay_ms };
            let mut score = self.scores.get(&k).map_or(0.0, |(s, at)| (s - ((now - at) / decay) as f64).max(0.0));
            score += rule.score_per_action;
            self.scores.insert(k.clone(), (score, now));
            if score > rule.max_score {
                if let Some(ban) = rule.ban_ms.filter(|_| !self.bans.contains_key(&k)) {
                    self.bans.insert(k.clone(), now + ban);
                    eprintln!("Rate limit ban applied (score-based) event={event} user={}", user.unwrap_or("anonymous"));
                }
                let ban_left = self.bans.get(&k).map_or(0, |u| u - now);
                let wait = (steps_until_allowed(score, rule.score_per_action, rule.max_score) * decay).max(ban_left).max(0);
                return Verdict { allowed: false, retry_after_ms: Some(wait) };
            }
        }
        let q = self.buckets.entry(k.clone()).or_default();
        while q.front().is_some_and(|t| *t < now - rule.window_ms) {
            q.pop_front();
        }
        if q.len() >= rule.limit {
            let first = q.front().copied().unwrap_or(now);
            if let Some(ban) = rule.ban_ms.filter(|_| !self.bans.contains_key(&k)) {
                self.bans.insert(k.clone(), now + ban);
                eprintln!("Rate limit ban applied (window-based) event={event} user={}", user.unwrap_or("anonymous"));
            }
            let ban_left = self.bans.get(&k).map_or(0, |u| u - now);
            return Verdict { allowed: false, retry_after_ms: Some((first + rule.window_ms - now).max(ban_left).max(0)) };
        }
        q.push_back(now);
        Verdict { allowed: true, retry_after_ms: None }
    }
}

/// `checkRateLimit`: never off in production, whatever the flag says.
fn check(state: &State, conn: &Conn, event: &str, rule: &Rule) -> Verdict {
    if state.cfg.rate_limits_off && !state.cfg.production {
        return Verdict { allowed: true, retry_after_ms: None };
    }
    let user = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone());
    state.limiter.lock().unwrap().check(event, user.as_deref(), Some(&conn.ip), rule, crate::time::now_ms())
}

/// `emitRateLimited` for an admin event. True when it was refused and the caller should stop.
pub(crate) fn refused(state: &State, conn: &Conn, event: &str) -> bool {
    let Some(rule) = admin_rule(event) else { return false };
    let v = check(state, conn, event, rule);
    if v.allowed {
        return false;
    }
    let ms = v.retry_after_ms.unwrap_or(0);
    let mut data = json!({ "error": "rate_limited" });
    if let Some(ms) = v.retry_after_ms {
        data["retryAfterMs"] = Value::from(ms);
    }
    data["message"] = format!("Too fast. Wait {}s.", (ms as f64 / 1000.0).ceil()).into();
    conn.emit("server:error", data);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: [(&str, Rule); 5] = [
        ("whole points", rule(1000, 60_000, 1.0, 10.0, 2000)),
        ("half points", rule(1000, 60_000, 0.5, 15.0, 3000)),
        ("fifth points", rule(1000, 60_000, 0.2, 6.0, 1500)),
        ("tenths of points", rule(1000, 60_000, 0.3, 10.0, 1500)),
        ("more than a point", rule(1000, 60_000, 2.0, 5.0, 1000)),
    ];

    /// Hammered until refused, then `extra` more times; returns the last refusal's wait.
    fn refuse(l: &mut Limiter, rule: &Rule, extra: usize, now: i64) -> i64 {
        for _ in 0..1000 {
            let r = l.check("t", Some("u1"), Some("203.0.113.7"), rule, now);
            if !r.allowed {
                let mut wait = r.retry_after_ms.unwrap();
                for _ in 0..extra {
                    let again = l.check("t", Some("u1"), Some("203.0.113.7"), rule, now);
                    assert!(!again.allowed);
                    wait = again.retry_after_ms.unwrap();
                }
                assert!(wait > 0);
                return wait;
            }
        }
        panic!("never refused");
    }

    #[test]
    fn retry_after_is_exactly_when_a_retry_succeeds() {
        for (name, rule) in &RULES {
            for extra in [0, 1, 7, 13] {
                for (offset, allowed) in [(-1, false), (0, true)] {
                    let mut l = Limiter::default();
                    let wait = refuse(&mut l, rule, extra, 1_000_000);
                    let r = l.check("t", Some("u1"), Some("203.0.113.7"), rule, 1_000_000 + wait + offset);
                    assert_eq!(r.allowed, allowed, "{name}, {extra} more, at {}", wait + offset);
                }
            }
        }
        assert_eq!(refuse(&mut Limiter::default(), &RULES[0].1, 0, 1_000_000), 4000);
        assert_eq!(refuse(&mut Limiter::default(), &rule(1000, 60_000, 2.5, 2.0, 1000), 0, 1_000_000), 3000);
    }

    #[test]
    fn window_and_ban() {
        let mut l = Limiter::default();
        let r = Rule { ban_ms: Some(10_000), ..rule(2, 1_000, 0.0, 0.0, 0) };
        assert!(l.check("w", None, None, &r, 0).allowed && l.check("w", None, None, &r, 10).allowed);
        assert_eq!(l.check("w", None, None, &r, 20), Verdict { allowed: false, retry_after_ms: Some(10_000) });
        assert_eq!(l.check("w", None, None, &r, 5_000).retry_after_ms, Some(5_020));
        assert!(l.check("w", None, None, &r, 10_021).allowed);
    }
}
