use std::collections::HashMap;

use serde_json::Value;

use crate::trf;
use crate::lang::tr;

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

pub fn elapsed(since: Option<i64>, now_ms: i64) -> i64 {
    match since {
        None => 0,
        Some(at) => ((now_ms - at) / 1000).max(0),
    }
}

// Past the hour the seconds go, so a long session reads "1h 23m".
pub fn session_clock(seconds: i64) -> String {
    if seconds < 3600 {
        return call_clock(seconds);
    }
    format!("{} {}", trf!("{count}h", count = seconds / 3600), trf!("{count}m", count = seconds % 3600 / 60))
}

// When the shown session time next changes, so a repaint can wait until then.
pub fn session_next_change(start: i64, now_ms: i64) -> i64 {
    let ms = (now_ms - start).max(0);
    let step = if ms < 3_600_000 { 1_000 } else { 60_000 };
    now_ms + step - ms % step
}

// Room to session start on this device's clock. Latency jitter under three seconds keeps the old start.
pub fn heard_session(starts: &mut HashMap<String, i64>, room: &str, elapsed_ms: Option<u64>, now_ms: i64) {
    let Some(ms) = elapsed_ms else {
        starts.remove(room);
        return;
    };
    let at = now_ms - ms as i64;
    if starts.get(room).is_none_or(|old| (old - at).abs() >= 3_000) {
        starts.insert(room.to_string(), at);
    }
}

// DM call times come with call members instead, so the roster leaves those rooms alone.
pub fn heard_roster(starts: &mut HashMap<String, i64>, roster: &[(String, Value)], now_ms: i64) {
    let mut running: HashMap<&str, u64> = HashMap::new();
    for (_, c) in roster {
        let room = c.get("voiceChannelId").and_then(Value::as_str).unwrap_or("");
        if let (false, Some(ms)) = (room.is_empty(), c.get("voiceSessionMs").and_then(Value::as_u64)) {
            running.insert(room, ms);
        }
    }
    starts.retain(|room, _| crate::notification_prefs::is_dm_conversation(room) || running.contains_key(room.as_str()));
    for (room, ms) in running {
        heard_session(starts, room, Some(ms), now_ms);
    }
}

pub fn capsule_line(live: bool, seconds: i64) -> String {
    if live {
        trf!("In a call \u{b7} {time}", time = call_clock(seconds))
    } else {
        tr("Connecting\u{2026}").to_string()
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
    fn a_session_drops_its_seconds_past_the_hour() {
        assert_eq!(session_clock(0), "0:00");
        assert_eq!(session_clock(3599), "59:59");
        assert_eq!(session_clock(3600), "1h 0m");
        assert_eq!(session_clock(5_000), "1h 23m");
        assert_eq!(session_clock(36_000), "10h 0m");
    }

    #[test]
    fn the_next_change_is_the_next_second_then_the_next_minute() {
        assert_eq!(session_next_change(0, 1_250), 2_000);
        assert_eq!(session_next_change(0, 3_600_500), 3_660_000);
        assert_eq!(session_next_change(5_000, 1_000), 2_000);
    }

    #[test]
    fn a_session_start_holds_through_jitter_and_moves_for_a_new_session() {
        let mut starts = HashMap::new();
        heard_session(&mut starts, "lounge", Some(60_000), 100_000);
        assert_eq!(starts["lounge"], 40_000);
        heard_session(&mut starts, "lounge", Some(61_200), 102_000);
        assert_eq!(starts["lounge"], 40_000);
        heard_session(&mut starts, "lounge", Some(1_000), 102_000);
        assert_eq!(starts["lounge"], 101_000);
        heard_session(&mut starts, "lounge", None, 103_000);
        assert!(starts.is_empty());
    }

    #[test]
    fn the_roster_ends_channel_sessions_but_not_dm_calls() {
        let mut starts = HashMap::from([("old".to_string(), 1), ("dm_a".to_string(), 2)]);
        let roster = vec![
            ("s1".to_string(), serde_json::json!({ "voiceChannelId": "lounge", "voiceSessionMs": 5_000 })),
            ("s2".to_string(), serde_json::json!({ "voiceChannelId": "quiet" })),
        ];
        heard_roster(&mut starts, &roster, 10_000);
        assert_eq!(starts, HashMap::from([("lounge".to_string(), 5_000), ("dm_a".to_string(), 2)]));
    }

    #[test]
    fn the_capsule_says_connecting_until_something_flows() {
        assert_eq!(capsule_line(false, 99), "Connecting\u{2026}");
        assert_eq!(capsule_line(true, 247), "In a call \u{b7} 4:07");
    }
}
