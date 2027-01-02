use crate::trf;
use crate::lang::{Msg, msg, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Connection {
    #[default]
    Disconnected,
    RequestingAccess,
    Connecting,
    Connected,
    Reconnecting,
    Failed,
}

pub fn opening(state: Connection) -> bool {
    matches!(
        state,
        Connection::RequestingAccess | Connection::Connecting | Connection::Reconnecting
    )
}

pub fn peer_connected_settles(prev: Connection) -> bool {
    opening(prev)
}

pub fn connecting_may_be_written(prev: Connection) -> bool {
    prev != Connection::Connected
}

#[derive(Debug, Clone, Default)]
pub struct Lifecycle {
    was_connected: bool,
    ever_connected: bool,
    pub last_host: String,
    pub last_channel: String,
}

impl Lifecycle {
    pub fn saw(&mut self, state: Connection) -> bool {
        if state == Connection::Connecting {
            self.ever_connected = false;
        }
        let now = state == Connection::Connected;
        let play = now && !self.was_connected;
        if now {
            self.ever_connected = true;
        }
        self.was_connected = now;
        play
    }

    pub fn remember(&mut self, host: Option<&str>, channel: Option<&str>) {
        if let Some(h) = host.filter(|h| !h.is_empty()) {
            self.last_host = h.to_string();
        }
        if let Some(c) = channel.filter(|c| !c.is_empty()) {
            self.last_channel = c.to_string();
        }
    }

    pub fn ever_connected(&self) -> bool {
        self.ever_connected
    }
}

pub const DROPPED: Msg =
    msg("The call dropped and could not be picked back up. Try joining again.");

pub const NEVER_REACHED: Msg = msg("Could not reach the voice server after several attempts. \
This network may not allow voice traffic through, which is common on mobile data.");

pub fn join_wait_text(left_ms: i64) -> String {
    trf!("You're joining too fast. Try again in {seconds}s.", seconds = ((left_ms.max(0) + 999) / 1000).max(1))
}

pub const ENGINE_DOWN: Msg = msg("Voice couldn't start, so you're not in the call.");

pub const ENGINE_DOWN_SHORT: Msg = msg("Voice couldn't start");

pub const NO_UDP: Msg = msg("Voice on this server doesn't work with this app yet. Whoever runs the server has to update it and fill in its public address.");

pub fn failure_message(
    error: Option<&str>,
    state: Connection,
    channel_id: &str,
    ever_connected: bool,
) -> Option<String> {
    let error = error?;
    if state != Connection::Disconnected {
        return None;
    }
    // Who rang says why a call was refused. This is the server's doing, and nobody else says it.
    if error != "reconnect-failed" && error != tr(NO_UDP) && channel_id.starts_with("dm_") {
        return None;
    }
    if error != "reconnect-failed" {
        return Some(error.to_string());
    }
    Some(if ever_connected { tr(DROPPED) } else { tr(NEVER_REACHED) }.to_string())
}

pub const MAX_RECONNECT_ATTEMPTS: u32 = 5;

pub fn retry_delay_ms(attempt: u32) -> i64 {
    (1500_i64 << attempt.saturating_sub(1).min(4)).min(10_000)
}

pub const CONNECT_TIMEOUT_MS: i64 = 20_000;

pub fn connect_timed_out(state: Connection, deadline: Option<i64>, now: i64) -> bool {
    state != Connection::Connected && deadline.is_some_and(|at| now >= at)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    Retry { attempt: u32, delay_ms: i64 },
    GiveUp,
}

pub fn recover(attempts: u32) -> Recovery {
    if attempts >= MAX_RECONNECT_ATTEMPTS {
        return Recovery::GiveUp;
    }
    Recovery::Retry { attempt: attempts + 1, delay_ms: retry_delay_ms(attempts + 1) }
}

pub fn should_end_on_server_gone(
    state: Connection,
    connected_host: Option<&str>,
    viewing_host: Option<&str>,
    server_still_listed: bool,
) -> bool {
    if state == Connection::Disconnected {
        return false;
    }
    let Some(host) = connected_host else { return false };
    if viewing_host == Some(host) {
        return false;
    }
    !server_still_listed
}

pub fn server_disconnect_is_ours(detail_host: Option<&str>, connected_host: Option<&str>) -> bool {
    match (detail_host, connected_host) {
        (Some(detail), Some(connected)) => detail == connected,
        _ => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adoption {
    Write,
    Hold,
    Keep,
}

pub fn adopt_device(settings_loaded: bool, stored_id: Option<&str>) -> Adoption {
    if !settings_loaded {
        return Adoption::Hold;
    }
    match stored_id {
        Some(id) if !id.is_empty() => Adoption::Keep,
        _ => Adoption::Write,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn join_wait_rounds_up_to_whole_seconds() {
        assert_eq!(super::join_wait_text(2_100), "You're joining too fast. Try again in 3s.");
        assert_eq!(super::join_wait_text(0), "You're joining too fast. Try again in 1s.");
    }

    use super::*;

    #[test]
    fn retries_back_off_as_use_sfu_does() {
        let delays: Vec<i64> = (1..=MAX_RECONNECT_ATTEMPTS).map(retry_delay_ms).collect();
        assert_eq!(delays, vec![1500, 3000, 6000, 10_000, 10_000]);
    }

    #[test]
    fn a_dead_sfu_is_retried_five_times_then_given_up() {
        let mut attempts = 0;
        let mut waited = Vec::new();
        while let Recovery::Retry { attempt, delay_ms } = recover(attempts) {
            attempts = attempt;
            waited.push(delay_ms);
        }
        assert_eq!(waited, vec![1500, 3000, 6000, 10_000, 10_000]);
        assert_eq!(recover(attempts), Recovery::GiveUp);
    }

    #[test]
    fn a_grant_that_never_connects_times_out_after_twenty_seconds() {
        let at = Some(CONNECT_TIMEOUT_MS);
        assert!(!connect_timed_out(Connection::Connecting, at, CONNECT_TIMEOUT_MS - 1));
        assert!(connect_timed_out(Connection::Connecting, at, CONNECT_TIMEOUT_MS));
        assert!(connect_timed_out(Connection::Reconnecting, at, CONNECT_TIMEOUT_MS));
        assert!(!connect_timed_out(Connection::Connected, at, CONNECT_TIMEOUT_MS));
        assert!(!connect_timed_out(Connection::Connecting, None, i64::MAX));
    }

    #[test]
    fn a_device_report_waits_for_the_stored_choice_to_be_read() {
        assert_eq!(adopt_device(false, None), Adoption::Hold);
        assert_eq!(adopt_device(false, Some("mic-1")), Adoption::Hold);
        assert_eq!(adopt_device(true, Some("mic-1")), Adoption::Keep);
        assert_eq!(adopt_device(true, None), Adoption::Write);
        assert_eq!(adopt_device(true, Some("")), Adoption::Write);
    }

    #[test]
    fn the_connect_sound_plays_on_the_change_and_not_after() {
        let mut life = Lifecycle::default();
        assert!(!life.saw(Connection::Connecting));
        assert!(life.saw(Connection::Connected));
        assert!(!life.saw(Connection::Connected));
        assert!(!life.saw(Connection::Disconnected));
        assert!(life.saw(Connection::Connected));
    }

    #[test]
    fn a_fresh_call_is_a_fresh_verdict() {
        let mut life = Lifecycle::default();
        life.saw(Connection::Connected);
        assert!(life.ever_connected());
        life.saw(Connection::Disconnected);
        assert!(life.ever_connected());
        life.saw(Connection::Connecting);
        assert!(!life.ever_connected());
    }

    #[test]
    fn where_the_call_was_survives_the_engine_forgetting() {
        let mut life = Lifecycle::default();
        life.remember(Some("gryt.chat"), Some("voice"));
        life.remember(None, None);
        life.remember(Some(""), Some(""));
        assert_eq!(life.last_host, "gryt.chat");
        assert_eq!(life.last_channel, "voice");
    }

    #[test]
    fn nothing_is_said_while_the_engine_is_still_trying() {
        assert_eq!(
            failure_message(Some("reconnect-failed"), Connection::Failed, "voice", true),
            None
        );
        assert_eq!(
            failure_message(Some("reconnect-failed"), Connection::Reconnecting, "voice", true),
            None
        );
        assert!(
            failure_message(Some("reconnect-failed"), Connection::Disconnected, "voice", true)
                .is_some()
        );
    }

    #[test]
    fn it_dropped_and_it_never_connected_are_different_sentences() {
        let dropped =
            failure_message(Some("reconnect-failed"), Connection::Disconnected, "voice", true);
        let never =
            failure_message(Some("reconnect-failed"), Connection::Disconnected, "voice", false);
        assert_eq!(dropped.as_deref(), Some(tr(DROPPED)));
        assert_eq!(never.as_deref(), Some(tr(NEVER_REACHED)));
    }

    #[test]
    fn a_refused_dm_call_is_said_once_by_whoever_rang() {
        assert!(failure_message(Some(tr(NO_UDP)), Connection::Disconnected, "dm_abc", false).is_some());
        assert_eq!(
            failure_message(Some("busy"), Connection::Disconnected, "dm_abc", true),
            None
        );
        assert!(
            failure_message(Some("reconnect-failed"), Connection::Disconnected, "dm_abc", true)
                .is_some()
        );
        assert_eq!(
            failure_message(Some("busy"), Connection::Disconnected, "voice", true).as_deref(),
            Some("busy")
        );
    }

    #[test]
    fn leaving_a_server_ends_a_call_in_it_from_any_live_state() {
        for state in [
            Connection::Connected,
            Connection::Connecting,
            Connection::Reconnecting,
            Connection::Failed,
            Connection::RequestingAccess,
        ] {
            assert!(
                should_end_on_server_gone(state, Some("gone.chat"), Some("other.chat"), false),
                "{state:?}"
            );
        }
        assert!(!should_end_on_server_gone(
            Connection::Disconnected,
            Some("gone.chat"),
            Some("other.chat"),
            false
        ));
    }

    #[test]
    fn a_server_that_is_still_there_or_still_open_keeps_its_call() {
        assert!(!should_end_on_server_gone(
            Connection::Connected,
            Some("gryt.chat"),
            Some("other.chat"),
            true
        ));
        assert!(!should_end_on_server_gone(
            Connection::Connected,
            Some("gryt.chat"),
            Some("gryt.chat"),
            false
        ));
    }

    #[test]
    fn a_kick_from_one_server_does_not_drop_a_call_on_another() {
        assert!(!server_disconnect_is_ours(Some("other.chat"), Some("gryt.chat")));
        assert!(server_disconnect_is_ours(Some("gryt.chat"), Some("gryt.chat")));
        assert!(server_disconnect_is_ours(None, Some("gryt.chat")));
    }

    #[test]
    fn connected_settles_only_from_a_state_on_the_way_in() {
        assert!(peer_connected_settles(Connection::Connecting));
        assert!(peer_connected_settles(Connection::Reconnecting));
        assert!(peer_connected_settles(Connection::RequestingAccess));
        assert!(!peer_connected_settles(Connection::Connected));
        assert!(!peer_connected_settles(Connection::Disconnected));
    }

    #[test]
    fn connecting_is_never_written_over_a_call_that_is_up() {
        assert!(!connecting_may_be_written(Connection::Connected));
        assert!(connecting_may_be_written(Connection::Reconnecting));
    }
}
