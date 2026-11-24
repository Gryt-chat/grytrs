//! `useAloneInCall.ts`, and the two bits of copy `VoiceView` writes around the
//! grid.
//!
//! Leaving a call once you are the only one left. The SFU counts too and is
//! what frees the resources; this half is so the person there is told
//! (GRYT-711).

/// What to count down from when the SFU has not said. Matches
/// `DefaultCallAloneTimeout`; a fallback for an SFU too old to send one.
pub const ALONE_SECONDS: i64 = 120;

/// How long the countdown is on screen before it happens.
pub const WARN_SECONDS: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Countdown {
    /// Seconds to show, or `None` when there is nothing to say yet.
    pub seconds_left: Option<i64>,
    /// The call should end now.
    pub ended: bool,
}

/// What to show after this many seconds alone, and whether to hang up.
pub fn call_countdown(seconds_alone: i64, alone_seconds: i64) -> Countdown {
    // The SFU's off switch, SFU_CALL_ALONE_TIMEOUT=0. Nothing counts on the
    // other end, so nothing counts here — the disagreement GRYT-715 removed.
    if alone_seconds <= 0 {
        return Countdown::default();
    }
    let remaining = alone_seconds - seconds_alone;
    Countdown {
        seconds_left: (remaining <= WARN_SECONDS).then(|| remaining.max(0)),
        ended: remaining <= 0,
    }
}

/// The warning's line, with the number already in it.
pub fn alone_line(seconds_left: i64) -> String {
    format!("You\u{2019}re the only one here. Ending the call in {seconds_left}s.")
}

pub const STAY_LABEL: &str = "Stay in the call";

/// The header's count.
pub fn people_line(n: usize) -> String {
    format!("{n} {}", if n == 1 { "person" } else { "people" })
}

/// The "+N others" tile's two lines.
pub fn overflow_lines(hidden: usize) -> (String, &'static str) {
    (
        format!("+{hidden}"),
        if hidden == 1 { "other" } else { "others" },
    )
}

/// `peersInChannel`: who else has joined that voice channel, one entry per person however many sockets.
pub fn peers_in_channel(roster: &crate::held_presence::Roster, channel: &str, me: &str) -> std::collections::BTreeSet<String> {
    let text = |c: &serde_json::Value, k: &str| c.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
    roster
        .iter()
        .filter(|(_, c)| c.get("hasJoinedChannel").and_then(serde_json::Value::as_bool) == Some(true) && text(c, "voiceChannelId").as_deref() == Some(channel))
        .map(|(id, c)| text(c, "serverUserId").filter(|u| !u.is_empty()).unwrap_or_else(|| id.clone()))
        .filter(|who| who != me)
        .collect()
}

/// `peerChange`: which sound a change in the call's people calls for. An arrival wins when both happen.
pub fn peer_change(before: &std::collections::BTreeSet<String>, after: &std::collections::BTreeSet<String>) -> Option<PeerChange> {
    if after.iter().any(|p| !before.contains(p)) {
        Some(PeerChange::Join)
    } else if before.iter().any(|p| !after.contains(p)) {
        Some(PeerChange::Leave)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerChange {
    Join,
    Leave,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_who_joined_that_channel_count() {
        let c = |user: &str, ch: &str, joined: bool| serde_json::json!({"serverUserId": user, "voiceChannelId": ch, "hasJoinedChannel": joined});
        let roster = vec![
            ("s1".to_string(), c("me", "voice", true)),
            ("s2".to_string(), c("wren", "voice", true)),
            ("s3".to_string(), c("wren", "voice", true)),
            ("s4".to_string(), c("left", "voice", false)),
            ("s5".to_string(), c("other", "lounge", true)),
            ("s6".to_string(), serde_json::json!({"voiceChannelId": "voice", "hasJoinedChannel": true})),
        ];
        let peers: Vec<String> = peers_in_channel(&roster, "voice", "me").into_iter().collect();
        assert_eq!(peers, vec!["s6".to_string(), "wren".to_string()]);
    }

    #[test]
    fn an_arrival_wins_over_a_departure() {
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(peer_change(&set(&["a"]), &set(&["a", "b"])), Some(PeerChange::Join));
        assert_eq!(peer_change(&set(&["a", "b"]), &set(&["a"])), Some(PeerChange::Leave));
        assert_eq!(peer_change(&set(&["a"]), &set(&["b"])), Some(PeerChange::Join));
        assert_eq!(peer_change(&set(&["a"]), &set(&["a"])), None);
    }

    #[test]
    fn nothing_is_said_until_the_last_thirty_seconds() {
        assert_eq!(call_countdown(0, ALONE_SECONDS).seconds_left, None);
        assert_eq!(call_countdown(89, ALONE_SECONDS).seconds_left, None);
        assert_eq!(call_countdown(90, ALONE_SECONDS).seconds_left, Some(30));
        assert_eq!(call_countdown(119, ALONE_SECONDS).seconds_left, Some(1));
    }

    #[test]
    fn it_ends_at_the_limit_and_shows_zero_on_the_way() {
        let at = call_countdown(120, ALONE_SECONDS);
        assert_eq!(at.seconds_left, Some(0));
        assert!(at.ended);
        // Past it, in case a tick was missed: still zero rather than negative.
        assert_eq!(call_countdown(130, ALONE_SECONDS).seconds_left, Some(0));
    }

    #[test]
    fn a_zero_timeout_counts_nothing() {
        assert_eq!(call_countdown(10_000, 0), Countdown::default());
        assert_eq!(call_countdown(10_000, -1), Countdown::default());
    }

    #[test]
    fn a_short_sfu_timeout_is_a_countdown_from_the_start() {
        // Under the warning window the bar is up the whole time.
        assert_eq!(call_countdown(0, 10).seconds_left, Some(10));
        assert!(call_countdown(10, 10).ended);
    }

    #[test]
    fn the_copy_counts() {
        assert_eq!(people_line(1), "1 person");
        assert_eq!(people_line(0), "0 people");
        assert_eq!(people_line(4), "4 people");
        assert_eq!(overflow_lines(1), ("+1".into(), "other"));
        assert_eq!(overflow_lines(7), ("+7".into(), "others"));
        assert!(alone_line(12).ends_with("in 12s."));
    }
}
