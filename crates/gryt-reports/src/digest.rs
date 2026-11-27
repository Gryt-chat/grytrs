//! `digest.ts`: a weekly note saying what arrived, because nothing else tells anybody a report
//! exists. A quiet week still sends: otherwise "nothing arrived" and "the digest is broken" look alike.

use std::sync::Arc;
use std::time::Duration;

use rusqlite::Connection;

use crate::digest_mail::{Week, render};
use crate::http::State;
use crate::mail::Mail;
use crate::{db, time};

const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// What arrived in the week, and the standing totals it sits against.
pub fn week_for(db: &Connection, now_ms: i64) -> rusqlite::Result<Week> {
    let (to, from) = (time::iso(now_ms), time::iso(now_ms - WEEK_MS));
    let (bug, feedback) = db::count_by_type_between(db, &from, &to)?;
    let (total_bug, total_feedback) = db::totals_by_type(db)?;
    Ok(Week {
        bug,
        feedback,
        open_now: db::count_reports(db, &db::ListFilter::default())?,
        total_bug,
        total_feedback,
        by_app: db::totals_by_app(db)?,
        waitlist_total: db::waitlist_count(db)?,
        waitlist_this_week: db::waitlist_joined_between(db, &from, &to)?,
        waitlist_news: db::waitlist_news_count(db)?,
        by_plan: db::waitlist_by_plan(db)?,
        from,
        to,
    })
}

/// A week that never happened, for looking at the design.
pub fn sample_week(now_ms: i64) -> Week {
    Week {
        from: time::iso(now_ms - WEEK_MS),
        to: time::iso(now_ms),
        bug: 23,
        feedback: 9,
        open_now: 46,
        total_bug: 428,
        total_feedback: 137,
        by_app: vec![("desktop".into(), 291), ("mobile".into(), 194), ("web".into(), 66), ("cli".into(), 14)],
        waitlist_total: 37,
        waitlist_this_week: 12,
        waitlist_news: 9,
        by_plan: vec![("community".into(), 18), ("friends".into(), 11), ("large".into(), 3), ("none".into(), 5)],
    }
}

/// Whether this is the moment: the configured hour has come round, and nothing has gone out in
/// six days. Without the second, a restart on the right morning sends a second copy.
pub fn is_due(st: &State, now_ms: i64, last: Option<&str>) -> bool {
    let d = &st.cfg.digest;
    let local = time::local(now_ms);
    if !d.enabled || local.weekday != d.day || local.hour < d.hour {
        return false;
    }
    match last {
        None => true,
        Some(l) => time::parse_iso(l).is_some_and(|t| now_ms - t > 6 * 24 * 60 * 60 * 1000),
    }
}

/// Send now, whatever the day is. What the admin button calls.
pub async fn send_now(st: &State, now_ms: i64) -> Result<(usize, usize), rusqlite::Error> {
    let week = week_for(&st.db.lock().unwrap_or_else(|e| e.into_inner()), now_ms)?;
    send(st, week, now_ms).await
}

async fn send(st: &State, week: Week, now_ms: i64) -> Result<(usize, usize), rusqlite::Error> {
    let now_iso = time::iso(now_ms);
    let people = db::admin_emails(&st.db.lock().unwrap_or_else(|e| e.into_inner()))?;
    if people.is_empty() {
        eprintln!("[digest] Nobody on the allowlist has a known address.");
        db::record_digest(&st.db.lock().unwrap_or_else(|e| e.into_inner()), &now_iso, &week.from, 0)?;
        return Ok((0, 0));
    }
    let mail = render(&week, st.cfg.public_url.as_deref());
    let mut sent = 0;
    for (_, email) in &people {
        // One message each: the allowlist is people who can read the inbox, not people who agreed to be shown to each other.
        let result = match st.mailer.as_ref().filter(|_| st.cfg.digest.enabled) {
            Some(m) => m.send(&Mail { to: email, subject: &mail.subject, text: &mail.text, html: &mail.html }).await,
            // With the digest off there is no transport, and the TS service counts the mail as sent all the same.
            None => Ok(()),
        };
        match result {
            Ok(()) => sent += 1,
            Err(e) => eprintln!("[digest] Could not send to one recipient: {e}"),
        }
    }
    db::record_digest(&st.db.lock().unwrap_or_else(|e| e.into_inner()), &now_iso, &week.from, sent as i64)?;
    eprintln!("[digest] Sent to {sent} of {}", people.len());
    Ok((sent, people.len() - sent))
}

async fn tick(st: &State) {
    let now = time::now_ms();
    let last = db::last_digest_at(&st.db.lock().unwrap_or_else(|e| e.into_inner())).unwrap_or(None);
    if !is_due(st, now, last.as_deref()) {
        return;
    }
    let week = week_for(&st.db.lock().unwrap_or_else(|e| e.into_inner()), now);
    // Not fatal, and not retried until the next quarter hour.
    if let Err(e) = async { send(st, week?, now).await }.await {
        eprintln!("[digest] Send failed {e}");
    }
}

pub fn start(st: &Arc<State>) {
    let d = &st.cfg.digest;
    if !d.enabled {
        eprintln!("[digest] Off. No GRYT_SMTP_HOST, or turned off.");
        return;
    }
    if d.smtp.host.is_empty() {
        eprintln!("[digest] On, but no SMTP host. Nothing will send.");
        return;
    }
    let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    eprintln!("[digest] On, {}s from {:02}:00", days[d.day as usize], d.hour);
    let st = st.clone();
    tokio::spawn(async move {
        // Every fifteen minutes: three integer comparisons and one indexed row.
        let mut every = tokio::time::interval(Duration::from_secs(15 * 60));
        loop {
            every.tick().await;
            tick(&st).await;
        }
    });
}
