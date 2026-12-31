use std::collections::{HashMap, VecDeque};

use serde_json::{Value, json};

use crate::http::State;
use crate::socket::Conn;

pub(crate) struct Rule {
    pub limit: usize,
    pub window_ms: i64,
    pub ban_ms: Option<i64>,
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

const fn banned(r: Rule, ban_ms: i64) -> Rule {
    Rule { ban_ms: Some(ban_ms), ..r }
}

const SEND: Rule = banned(rule(20, 10_000, 1.0, 10.0, 2_000), 30_000);
const REACT: Rule = rule(60, 60_000, 0.5, 15.0, 3_000);
const DELETE: Rule = rule(30, 60_000, 1.0, 15.0, 3_000);
const EDIT: Rule = rule(20, 60_000, 1.0, 10.0, 2_000);
pub(crate) const FETCH: Rule = rule(15, 10_000, 0.3, 8.0, 1_500);
pub(crate) const SEARCH: Rule = rule(20, 10_000, 0.4, 8.0, 1_500);
pub(crate) const TYPING: Rule = rule(30, 10_000, 0.2, 6.0, 1_500);
// Every keystroke and caret move while editing a page together.
const DRAFT: Rule = rule(600, 10_000, 0.05, 30.0, 1_500);
// Sent by the app itself, so far above what a person's clicks or a push-to-talk key add up to.
const CLIENT_STATE: Rule = rule(300, 10_000, 0.0, 0.0, 0);
pub(crate) const LIST: Rule = rule(20, 30_000, 0.5, 8.0, 2_000);
pub(crate) const SEEN: Rule = rule(60, 60_000, 0.3, 10.0, 1_500);
const DM_OPEN: Rule = rule(10, 60_000, 1.0, 10.0, 3_000);
const DM_GROUP: Rule = rule(20, 60_000, 1.0, 10.0, 3_000);
const DM_LIST: Rule = rule(20, 60_000, 0.3, 8.0, 2_000);
pub(crate) const DM_HISTORY_ASK: Rule = rule(6, 60_000, 1.0, 6.0, 10_000);
const FRIEND_REQUEST: Rule = rule(20, 600_000, 1.0, 8.0, 15_000);
const FRIEND_ANSWER: Rule = rule(60, 60_000, 1.0, 30.0, 2_000);
const BLOCK: Rule = rule(30, 60_000, 1.0, 20.0, 3_000);
const PREFS: Rule = rule(20, 60_000, 1.0, 12.0, 3_000);
const REACHABLE: Rule = rule(30, 60_000, 1.0, 15.0, 2_000);
pub(crate) const RING: Rule = rule(6, 60_000, 2.0, 8.0, 5_000);
pub(crate) const CALL_ANSWER: Rule = rule(20, 60_000, 0.5, 8.0, 2_000);
const REPORT: Rule = rule(10, 60_000, 2.0, 10.0, 5_000);
const REPORT_ADMIN: Rule = rule(30, 60_000, 1.0, 15.0, 3_000);
pub(crate) const DM_KEY: Rule = rule(5, 60_000, 1.0, 10.0, 30_000);
const PERSON_KEY: Rule = rule(5, 60_000, 1.0, 10.0, 30_000);
const MLS_PUBLISH: Rule = rule(100, 60_000, 1.0, 80.0, 6_000);
const MLS_CLAIM: Rule = rule(20, 60_000, 1.0, 10.0, 3_000);
pub(crate) const MLS_COMMIT: Rule = rule(30, 60_000, 1.0, 15.0, 2_000);
const MLS_OWN_DEVICE: Rule = rule(120, 60_000, 1.0, 60.0, 1_000);
const MLS_GROUP_INFO: Rule = rule(120, 60_000, 1.0, 60.0, 1_000);
const MLS_SEND: Rule = banned(rule(20, 10_000, 1.0, 10.0, 2_000), 30_000);
const MLS_ADD: Rule = rule(10, 60_000, 1.0, 5.0, 6_000);
const MLS_READ: Rule = rule(300, 60_000, 0.2, 60.0, 500);
const ROOM_REQUEST: Rule = rule(10, 60_000, 1.0, 8.0, 5_000);
const CHANNEL_JOINED: Rule = rule(10, 60_000, 0.5, 6.0, 3_000);
// Each report can flip a member and send the whole member list, so a room member can't spam them.
const PEER_STATE: Rule = rule(60, 10_000, 0.0, 0.0, 0);
const DOCTOR: Rule = rule(3, 60_000, 2.0, 6.0, 10_000);
pub(crate) const JOIN: Rule = banned(rule(20, 60_000, 0.5, 10.0, 5_000), 60_000);
pub(crate) const JOIN_REQUEST: Rule = banned(rule(10, 3_600_000, 1.0, 10.0, 60_000), 600_000);
const SESSION: Rule = rule(20, 60_000, 0.5, 10.0, 3_000);
pub(crate) const ACTIVITY: Rule = banned(rule(10, 10_000, 1.0, 10.0, 2_000), 30_000);

#[derive(Clone, Copy)]
enum Shape {
    Emit(&'static str),
    Bare,
    Friend,
    Ack,
}

fn first_line<'a>(event: &'a str) -> Option<(&'a str, &'static Rule, Shape)> {
    use Shape::*;
    Some(match event {
        "chat:send" => ("chat:send", &SEND, Emit("chat:error")),
        "thread:create" => ("chat:send", &SEND, Emit("thread:error")),
        "forum:topic:create" => ("chat:send", &SEND, Emit("forum:error")),
        "thread:status:set" | "thread:tags:set" => ("chat:edit", &EDIT, Emit("thread:error")),
        "chat:edit" => ("chat:edit", &EDIT, Emit("chat:error")),
        "chat:pin" => ("chat:pin", &EDIT, Emit("chat:error")),
        "chat:react" => ("chat:react", &REACT, Emit("chat:error")),
        "poll:vote" => ("poll:vote", &REACT, Emit("chat:error")),
        "chat:delete" => ("chat:delete", &DELETE, Emit("chat:error")),
        "dm:open" | "dm:group:create" | "dm:theme:set" => (event, &DM_OPEN, Emit("dm:error")),
        // Each add or rename goes out to every member. Leaving isn't limited: a second leave needs a new add.
        "dm:group:add" | "dm:group:update" => (event, &DM_GROUP, Emit("dm:error")),
        "dm:list" | "dm:requests" => (event, &DM_LIST, Emit("dm:error")),
        "friend:request" => (event, &FRIEND_REQUEST, Friend),
        "friend:accept" | "friend:decline" | "friend:cancel" | "friend:remove" => ("friend:answer", &FRIEND_ANSWER, Friend),
        "dm:request:accept" | "dm:request:delete" => ("friend:answer", &FRIEND_ANSWER, Emit("dm:error")),
        "user:block" | "user:unblock" => (event, &BLOCK, Bare),
        "contact:prefs:set" | "tips:get" | "tips:set" => (event, &PREFS, Bare),
        "contact:reachable" => (event, &REACHABLE, Bare),
        "chat:report" | "user:report" => (event, &REPORT, Emit("chat:error")),
        "reports:list" | "reports:resolve" | "reports:resolve_user" => (event, &REPORT_ADMIN, Emit("server:error")),
        "mls:person:publish" => (event, &PERSON_KEY, Ack),
        "mls:keypackages:publish" | "mls:device:remove" => ("mls:keypackages:publish", &MLS_PUBLISH, Ack),
        "mls:keypackages:claim" => (event, &MLS_CLAIM, Ack),
        "mls:group:create" | "mls:group:replace" => ("mls:commit", &MLS_COMMIT, Ack),
        "mls:commit" => ("mls:commit:any", &MLS_OWN_DEVICE, Ack),
        "mls:groupinfo:put" => (event, &MLS_GROUP_INFO, Ack),
        "mls:send" => (event, &MLS_SEND, Ack),
        "mls:add:request" => (event, &MLS_ADD, Ack),
        "mls:devices" | "mls:log:fetch" | "mls:sync" | "mls:groupinfo:get" | "mls:welcome:ack" => ("mls:read", &MLS_READ, Ack),
        "voice:doctor:request" => (event, &DOCTOR, Emit("voice:doctor:error")),
        "voice:room:request" => (event, &ROOM_REQUEST, Emit("voice:room:error")),
        "presence:heartbeat" | "avatar:updated" | "profile:update" | "members:fetch" | "server:details" | "voice:state:update" | "voice:camera:state" | "voice:screen:state" => {
            (event, &CLIENT_STATE, Bare)
        }
        "voice:channel:joined" => (event, &CHANNEL_JOINED, Emit("voice:room:error")),
        "voice:peer:connected" | "voice:peer:disconnected" => ("voice:peer", &PEER_STATE, Bare),
        e => (e, admin_rule(e)?, Emit("server:error")),
    })
}

fn admin_rule(event: &str) -> Option<&'static Rule> {
    Some(match event {
        "server:kick" | "server:ban" | "server:unban" | "server:mute" | "server:deafen" | "server:user:replace" => &MODERATION,
        "server:invites:create" | "server:invites:revoke" | "server:joinRequests:list" | "server:joinRequests:decide" => &INVITE,
        "server:settings:update" | "server:roles:set" | "server:roles:add" | "server:roles:remove" | "server:roles:definitions:save"
        | "server:roles:definitions:delete" | "server:roles:defaults:set" | "server:bots:decide" | "server:bots:register" | "server:bots:update"
        | "server:bots:revoke" | "server:bots:policy:set" | "server:channels:upsert" | "server:channels:look" | "server:channels:delete" | "server:channels:reorder"
        | "server:channels:scope:set" | "server:channels:scope:follow" | "server:folders:scope:set" | "server:permissions:template:save"
        | "server:permissions:template:delete" | "server:sidebar:item:upsert" | "server:sidebar:item:delete" | "server:sidebar:reorder"
        | "readme:get" | "readme:save" | "readme:set" | "readme:delete" | "readme:agree" | "readme:draft:join" | "readme:draft:files" => &SETTINGS,
        "readme:draft:op" | "readme:draft:cursor" | "readme:draft:title" | "readme:draft:leave" => &DRAFT,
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
    buckets: HashMap<String, (i64, VecDeque<i64>)>,
    bans: HashMap<String, i64>,
    scores: HashMap<String, (f64, i64)>,
    swept: i64,
}

fn steps_until_allowed(score: f64, per: f64, max: f64) -> i64 {
    let passes = |steps: f64| (score - steps).max(0.0) + per <= max;
    if per > max {
        return (score + per).ceil() as i64;
    }
    let mut steps = (score + per - max).floor().max(0.0);
    while !passes(steps) {
        steps += 1.0;
    }
    steps as i64
}

impl Limiter {
    fn sweep(&mut self, now: i64) {
        if now - self.swept < 60_000 {
            return;
        }
        self.swept = now;
        self.bans.retain(|_, until| *until > now);
        self.buckets.retain(|_, (window, q)| q.back().is_some_and(|t| *t >= now - *window));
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
        let mut scored = None;
        if rule.max_score != 0.0 && rule.score_per_action != 0.0 {
            let decay = if rule.score_decay_ms == 0 { 1_000 } else { rule.score_decay_ms };
            let score = self.scores.get(&k).map_or(0.0, |(s, at)| (s - ((now - at) / decay) as f64).max(0.0));
            // A refused call adds nothing, or callers retrying together keep each other out.
            if score + rule.score_per_action > rule.max_score {
                if let Some(ban) = rule.ban_ms.filter(|_| !self.bans.contains_key(&k)) {
                    self.bans.insert(k.clone(), now + ban);
                    eprintln!("Rate limit ban applied (score-based) event={event} user={}", user.unwrap_or("anonymous"));
                }
                let ban_left = self.bans.get(&k).map_or(0, |u| u - now);
                let wait = (steps_until_allowed(score, rule.score_per_action, rule.max_score) * decay).max(ban_left).max(0);
                return Verdict { allowed: false, retry_after_ms: Some(wait) };
            }
            scored = Some(score + rule.score_per_action);
        }
        let (window, q) = self.buckets.entry(k.clone()).or_default();
        *window = rule.window_ms;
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
        if let Some(score) = scored {
            self.scores.insert(k, (score, now));
        }
        Verdict { allowed: true, retry_after_ms: None }
    }
}

pub(crate) fn check_as(state: &State, key: &str, user: Option<&str>, ip: Option<&str>, rule: &Rule) -> Verdict {
    if state.cfg.rate_limits_off && !state.cfg.production {
        return Verdict { allowed: true, retry_after_ms: None };
    }
    state.limiter.lock().unwrap().check(key, user, ip, rule, crate::time::now_ms())
}

fn check(state: &State, conn: &Conn, key: &str, rule: &Rule) -> Verdict {
    let user = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone());
    check_as(state, key, user.as_deref(), Some(&conn.ip), rule)
}

pub(crate) fn invite_arrivals() -> Rule {
    let limit = std::env::var("GRYT_INVITE_MAX_JOINS_PER_HOUR").ok().and_then(|v| crate::js::parse_int(&v)).filter(|n| *n > 0).unwrap_or(60);
    rule(limit as usize, 3_600_000, 0.0, 0.0, 0)
}

pub(crate) fn refusal(v: &Verdict) -> Value {
    let ms = v.retry_after_ms.unwrap_or(0);
    let mut data = json!({ "error": "rate_limited" });
    if let Some(ms) = v.retry_after_ms {
        data["retryAfterMs"] = Value::from(ms);
    }
    data["message"] = format!("Too fast. Wait {}s.", (ms as f64 / 1000.0).ceil()).into();
    data
}

fn only_devices_of(me: Option<&str>, p: &Value) -> bool {
    me.is_some_and(|me| p["devices"].as_array().is_some_and(|d| !d.is_empty() && d.iter().all(|x| x["serverUserId"].as_str() == Some(me))))
}

// A refused leave keeps a seat nobody is in, and a leave costs nothing.
fn unlimited(event: &str, p: &Value) -> bool {
    event == "voice:channel:joined" && !crate::js::truthy(Some(p))
}

pub(crate) fn refused(state: &State, conn: &Conn, event: &str, p: &Value, ack: Option<u64>) -> bool {
    // Keyed by socket: these come before a member is known, and behind a proxy without hops every address is the same.
    if matches!(event, "server:identify" | "token:refresh" | "session:restore") {
        let v = check_as(state, event, Some(&conn.id), Some(&conn.ip), &SESSION);
        if !v.allowed {
            let mut r = refusal(&v);
            r.as_object_mut().unwrap().remove("message");
            conn.emit("server:error", r);
        }
        return !v.allowed;
    }
    if unlimited(event, p) {
        return false;
    }
    let Some((key, rule, shape)) = first_line(event) else { return false };
    // The server's own browser joins the call once for every opening, whoever opens it.
    if key.starts_with("voice:") && state.clients.lock().unwrap().get(&conn.id).is_some_and(|c| c.browser) {
        return false;
    }
    let me = || state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone());
    let (key, rule) = if event == "mls:keypackages:claim" && only_devices_of(me().as_deref(), p) { ("mls:keypackages:claim:own", &MLS_OWN_DEVICE) } else { (key, rule) };
    let v = check(state, conn, key, rule);
    if v.allowed {
        return false;
    }
    let mut r = refusal(&v);
    match shape {
        Shape::Emit(target) => match crate::send::nonce_of(p).filter(|_| event == "chat:send") {
            Some(n) => conn.emit_args(target, vec![r, json!({ "nonce": n })]),
            None => conn.emit(target, r),
        },
        Shape::Bare => {
            r.as_object_mut().unwrap().remove("message");
            conn.emit("server:error", r);
        }
        Shape::Friend => {
            r["message"] = "Too many friend requests. Try again in a bit.".into();
            conn.emit("friend:error", r);
        }
        Shape::Ack => {
            if let Some(id) = ack {
                let mut out = json!({ "ok": false, "error": "rate_limited", "message": r["message"] });
                if let Some(ms) = v.retry_after_ms {
                    out["retryAfterMs"] = ms.into();
                }
                conn.ack(id, out);
            }
        }
    }
    true
}

pub(crate) fn limited(state: &State, conn: &Conn, key: &str, rule: &Rule) -> Option<Value> {
    let v = check(state, conn, key, rule);
    (!v.allowed).then(|| refusal(&v))
}

pub(crate) fn bare(state: &State, conn: &Conn, key: &str, rule: &Rule) -> bool {
    let Some(mut r) = limited(state, conn, key, rule) else { return false };
    r.as_object_mut().unwrap().remove("message");
    conn.emit("server:error", r);
    true
}

pub(crate) fn over(state: &State, conn: &Conn, key: &str, rule: &Rule) -> bool {
    !check(state, conn, key, rule).allowed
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

    #[test]
    fn a_long_window_outlives_the_sweep() {
        let mut l = Limiter::default();
        let hourly = rule(2, 3_600_000, 0.0, 0.0, 0);
        let at = |i: i64| i * 120_000;
        assert!(l.check("t", Some("u1"), None, &hourly, at(1)).allowed);
        assert!(l.check("t", Some("u1"), None, &hourly, at(2)).allowed);
        assert!(!l.check("t", Some("u1"), None, &hourly, at(3)).allowed);
    }

    #[test]
    fn leaving_voice_is_never_limited() {
        assert!(unlimited("voice:channel:joined", &json!(false)));
        assert!(!unlimited("voice:channel:joined", &json!(true)));
        assert!(first_line("voice:channel:joined").is_some());
        assert_eq!(first_line("voice:peer:disconnected").map(|(key, _, _)| key), Some("voice:peer"));
    }

    #[test]
    fn group_adds_and_renames_are_limited_but_leaving_is_not() {
        let mut l = Limiter::default();
        let (_, rule, _) = first_line("dm:group:update").unwrap();
        assert!(first_line("dm:group:add").is_some() && first_line("dm:group:leave").is_none());
        assert_eq!((0..30).filter(|_| l.check("dm:group:update", Some("u1"), None, rule, 1_000).allowed).count(), 10);
    }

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
    fn a_claim_for_only_your_own_devices_is_told_apart() {
        let own = |me, p| only_devices_of(me, &p);
        assert!(own(Some("u1"), json!({ "devices": [{ "serverUserId": "u1", "deviceId": "d" }] })));
        assert!(!own(Some("u1"), json!({ "devices": [{ "serverUserId": "u1" }, { "serverUserId": "u2" }] })));
        assert!(!own(Some("u1"), json!({ "devices": [] })));
        assert!(!own(Some("u1"), json!({})));
        assert!(!own(None, json!({ "devices": [{}] })));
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
        assert_eq!(refuse(&mut Limiter::default(), &RULES[0].1, 0, 1_000_000), 2000);
        assert_eq!(refuse(&mut Limiter::default(), &rule(1000, 60_000, 2.5, 2.0, 1000), 0, 1_000_000), 3000);
    }

    #[test]
    fn callers_retrying_together_get_through_in_turn() {
        let own = &MLS_OWN_DEVICE;
        let mut l = Limiter::default();
        refuse(&mut l, own, 0, 1_000_000);
        let mut callers = [(1_000_000, 0, false); 3];
        while let Some(c) = callers.iter_mut().filter(|c| !c.2 && c.1 < 5).min_by_key(|c| c.0) {
            let r = l.check("t", Some("u1"), Some("203.0.113.7"), own, c.0);
            c.1 += 1;
            c.2 = r.allowed;
            c.0 += r.retry_after_ms.unwrap_or(0);
        }
        assert!(callers.iter().all(|c| c.2));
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
