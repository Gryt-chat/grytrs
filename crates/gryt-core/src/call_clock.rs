//! `useCallClock.ts`: how long this call has been up.
//!
//! Counted on this side, because the engine does not say when it started.

/// `4:07`, or `1:02:07` once it is past the hour.
pub fn call_clock(seconds: i64) -> String {
    let m = seconds / 60;
    let s = seconds % 60;
    let h = m / 60;
    if h > 0 {
        format!("{h}:{:02}:{s:02}", m % 60)
    } else {
        format!("{m}:{s:02}")
    }
}

/// Seconds since `since`, never negative: a clock that goes back mid-call
/// reads zero rather than counting down.
pub fn elapsed(since: Option<i64>, now_ms: i64) -> i64 {
    match since {
        None => 0,
        Some(at) => ((now_ms - at) / 1000).max(0),
    }
}

/// The capsule's own line, which says whether anything is actually flowing.
pub fn capsule_line(live: bool, seconds: i64) -> String {
    if live {
        format!("In a call \u{b7} {}", call_clock(seconds))
    } else {
        "Connecting\u{2026}".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_an_hour_it_is_minutes_and_seconds() {
        assert_eq!(call_clock(0), "0:00");
        assert_eq!(call_clock(7), "0:07");
        assert_eq!(call_clock(247), "4:07");
        assert_eq!(call_clock(3599), "59:59");
    }

    #[test]
    fn past_the_hour_the_minutes_are_padded_too() {
        assert_eq!(call_clock(3600), "1:00:00");
        assert_eq!(call_clock(3727), "1:02:07");
        assert_eq!(call_clock(36_000), "10:00:00");
    }

    #[test]
    fn a_clock_that_went_back_reads_zero() {
        assert_eq!(elapsed(Some(1_000), 0), 0);
        assert_eq!(elapsed(None, 10_000), 0);
        assert_eq!(elapsed(Some(0), 247_000), 247);
    }

    #[test]
    fn the_capsule_says_connecting_until_something_flows() {
        assert_eq!(capsule_line(false, 99), "Connecting\u{2026}");
        assert_eq!(capsule_line(true, 247), "In a call \u{b7} 4:07");
    }
}
