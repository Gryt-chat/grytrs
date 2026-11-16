//! `linkPreviewRetry.ts`: what to do after a failed `/api/link-preview`. A 4xx
//! is the server's verdict, a 429 backs off for up to eight tries, and a 5xx or
//! a dropped request gets two more after 2s and 8s.

/// A request the server hasn't answered by now counts as dropped.
pub const PREVIEW_REQUEST_TIMEOUT_MS: f64 = 25_000.0;
pub const TRANSIENT_DELAYS_MS: [f64; 2] = [2_000.0, 8_000.0];
/// The server bans for 60s past 20 a minute, and answers `Retry-After: 1` during the ban.
pub const RATE_LIMIT_FLOOR_MS: f64 = 5_000.0;
pub const RATE_LIMIT_CAP_MS: f64 = 60_000.0;
pub const RATE_LIMIT_MAX_ATTEMPTS: u32 = 8;
/// Up to this share of the wait goes on top, so a screenful of cards spreads out.
pub const JITTER_SHARE: f64 = 0.25;

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// `retry_after_ms` is the JSON body's figure, which only counts when it's a finite number.
    Status { status: u16, retry_after: Option<String>, retry_after_ms: Option<f64> },
    Network,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Refuse,
    GiveUp,
    Retry { delay_ms: f64 },
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// An IMF-fixdate, `Wed, 21 Oct 2015 07:28:00 GMT`, which is the form `Retry-After` uses.
/// V8 also reads junk like `abc 12` as a date in 2001 and so waits 0; here that's no hint.
fn http_date(s: &str) -> Option<f64> {
    let rest = s.split_once(", ").map_or(s, |(_, r)| r);
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let [day, month, year, time, zone] = parts[..] else { return None };
    if !zone.eq_ignore_ascii_case("GMT") && !zone.eq_ignore_ascii_case("UTC") {
        return None;
    }
    let month = MONTHS.iter().position(|m| month.eq_ignore_ascii_case(m))? as u32 + 1;
    let (day, year): (u32, i64) = (day.parse().ok()?, year.parse().ok()?);
    let mut hms = time.split(':').map(|p| p.parse::<u32>().ok());
    let (h, m, sec) = (hms.next()??, hms.next()??, hms.next()??);
    if hms.next().is_some() {
        return None;
    }
    let iso = format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{sec:02}Z");
    Some(crate::js::date_parse(&iso)).filter(|v| !v.is_nan())
}

/// `retryAfterHint`: milliseconds the server asked for, or None when it said nothing usable.
pub fn retry_after_hint(retry_after: Option<&str>, retry_after_ms: Option<f64>, now: f64) -> Option<f64> {
    let header = retry_after.map(crate::js::trim).unwrap_or("");
    if !header.is_empty() {
        if header.bytes().all(|b| b.is_ascii_digit()) {
            return header.parse::<f64>().ok().map(|n| n * 1000.0);
        }
        // An HTTP-date always names the day, and `Date.parse` would take "-5" as a year.
        if header.bytes().any(|b| b.is_ascii_alphabetic()) {
            let at = http_date(header).unwrap_or_else(|| crate::js::date_parse(header));
            if !at.is_nan() {
                return Some((at - now).max(0.0));
            }
        }
    }
    retry_after_ms.filter(|ms| ms.is_finite() && *ms >= 0.0)
}

fn jittered(delay_ms: f64, random: f64) -> f64 {
    crate::js::round(delay_ms + delay_ms * JITTER_SHARE * random)
}

/// `nextPreviewStep`: after try number `attempt` (0 for the first) failed.
/// `random` is the one `Math.random()` draw the jitter takes.
pub fn next_preview_step(failure: &Failure, attempt: u32, random: f64, now: f64) -> Step {
    if let Failure::Status { status: 429, retry_after, retry_after_ms } = failure {
        if attempt + 1 >= RATE_LIMIT_MAX_ATTEMPTS {
            return Step::GiveUp;
        }
        let hint = retry_after_hint(retry_after.as_deref(), *retry_after_ms, now).unwrap_or(0.0);
        let floor = RATE_LIMIT_FLOOR_MS * 2f64.powi(attempt as i32);
        return Step::Retry { delay_ms: jittered(RATE_LIMIT_CAP_MS.min(hint.max(floor)), random) };
    }
    if matches!(failure, Failure::Status { status: 400..=499, .. }) {
        return Step::Refuse;
    }
    match TRANSIENT_DELAYS_MS.get(attempt as usize) {
        Some(delay) => Step::Retry { delay_ms: jittered(*delay, random) },
        None => Step::GiveUp,
    }
}
