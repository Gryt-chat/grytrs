//! `limits.ts`: bans, and the per-window counters kept in SQLite so a restart clears nothing.

use rusqlite::Connection;

use crate::config::RateLimits;
use crate::db;
use crate::http::HttpError;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub struct Submitter {
    pub ip: String,
    pub app_id: String,
    pub install_id: Option<String>,
    pub subject: Option<String>,
}

/// `banFor`, weakest first: ip, install, subject, app.
pub fn ban_for(db: &Connection, who: &Submitter, now_iso: &str) -> rusqlite::Result<Option<(String, &'static str)>> {
    let targets = [("ip", Some(&who.ip)), ("install", who.install_id.as_ref()), ("subject", who.subject.as_ref()), ("app", Some(&who.app_id))];
    for (kind, value) in targets {
        let Some(value) = value.filter(|v| !v.is_empty()) else { continue };
        if let Some(id) = db::find_ban(db, kind, value, now_iso)? {
            return Ok(Some((id, kind)));
        }
    }
    Ok(None)
}

pub fn record_blocked(db: &Connection, who: &Submitter, ban_id: &str, now: i64) -> rusqlite::Result<()> {
    db::record_rate_event(db, &format!("blocked:{ban_id}"), now)?;
    record_submission(db, who, now)
}

fn buckets(who: &Submitter) -> Vec<String> {
    let mut b = vec![format!("ip:{}", who.ip)];
    if let Some(i) = who.install_id.as_ref().filter(|v| !v.is_empty()) {
        b.push(format!("install:{i}"));
    }
    if let Some(s) = who.subject.as_ref().filter(|v| !v.is_empty()) {
        b.push(format!("subject:{s}"));
    }
    b
}

fn windows(who: &Submitter, l: &RateLimits) -> Vec<(String, i64, i64)> {
    let mut list = Vec::new();
    if l.min_interval_sec > 0 {
        for bucket in buckets(who) {
            list.push((bucket, l.min_interval_sec * 1000, 1));
        }
    }
    let ip = format!("ip:{}", who.ip);
    list.push((ip.clone(), MINUTE, l.per_minute));
    list.push((ip.clone(), HOUR, l.per_hour_per_ip));
    list.push((ip, DAY, l.per_day_per_ip));
    if let Some(i) = who.install_id.as_ref().filter(|v| !v.is_empty()) {
        list.push((format!("install:{i}"), HOUR, l.per_hour_per_install));
    }
    if let Some(s) = who.subject.as_ref().filter(|v| !v.is_empty()) {
        list.push((format!("subject:{s}"), HOUR, l.per_hour_per_install));
    }
    list
}

/// `assertWithinLimits`: a 429 naming the full window of the first one that's full.
pub fn assert_within(db: &Connection, who: &Submitter, l: &RateLimits, now: i64) -> Result<(), HttpError> {
    for (bucket, window, max) in windows(who, l) {
        let used = db::count_rate_events(db, &bucket, now - window).map_err(|_| HttpError::internal())?;
        if used >= max {
            let mut e = HttpError::new(429, "rate_limited", "Too many reports from this client. Try again later.");
            e.retry_after = Some((window + 999) / 1000);
            return Err(e);
        }
    }
    Ok(())
}

pub fn record_submission(db: &Connection, who: &Submitter, now: i64) -> rusqlite::Result<()> {
    for bucket in buckets(who) {
        db::record_rate_event(db, &bucket, now)?;
    }
    Ok(())
}

pub fn prune_old_events(db: &Connection, now: i64) -> rusqlite::Result<()> {
    db::prune_rate_events(db, now - DAY)
}
