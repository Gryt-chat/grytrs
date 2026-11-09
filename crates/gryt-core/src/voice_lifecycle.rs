//! `useVoiceLifecycle.tsx`, and the bits of `connectionProgress.ts` it leans
//! on.
//!
//! The parts of a voice call that are the app's business rather than the
//! engine's: they need the server list, or a decision about what to say.

/// `SFUConnectionState`.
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

/// Every state a call passes through on the way in. The peer connection
/// reaching "connected" during any of them settles the call.
pub fn opening(state: Connection) -> bool {
    matches!(
        state,
        Connection::RequestingAccess | Connection::Connecting | Connection::Reconnecting
    )
}

/// Nothing reports "connected" a second time, so refusing it here would leave
/// the call in a state it never leaves, with live audio and no indicator.
pub fn peer_connected_settles(prev: Connection) -> bool {
    opening(prev)
}

/// The announce step runs after the offer, so ICE and DTLS can finish while
/// it waits. Writing CONNECTING then would put a call that is already up back
/// a step.
pub fn connecting_may_be_written(prev: Connection) -> bool {
    prev != Connection::Connected
}

/// What `useVoiceLifecycle` keeps across a call, because the engine forgets
/// before the toast runs: giving up clears `serverId` and `roomId` in the
/// same update.
#[derive(Debug, Clone, Default)]
pub struct Lifecycle {
    /// Whether the call is up right now, so the connect sound plays once.
    was_connected: bool,
    /// Whether this call ever came up, which `was_connected` cannot answer.
    /// "It dropped" and "it never connected" are different sentences.
    ever_connected: bool,
    /// Where the call was.
    pub last_host: String,
    pub last_channel: String,
}

impl Lifecycle {
    /// Returns whether the connect sound should play: on the change into
    /// Connected, not on every frame it stays there.
    pub fn saw(&mut self, state: Connection) -> bool {
        // A fresh call is a fresh verdict. Without this, one dropped call
        // makes every later failure in the session read as "it dropped".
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

/// The call dropped and could not be picked back up.
pub const DROPPED: &str =
    "The call dropped and could not be picked back up. Try joining again.";

/// Gryt has no relay, so a network that will not carry a direct path cannot
/// carry a call — a guess that is only fair after every attempt.
pub const NEVER_REACHED: &str = "Could not reach the voice server after several attempts. \
This network may not allow voice traffic through, which is common on mobile data.";

/// What to say when a call ends badly, or `None` for nothing at all.
///
/// Only once the engine has stopped trying: DISCONNECTED, not FAILED, which
/// still has retries left (GRYT-668).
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
    // A refused call room is said by whoever started or answered the call,
    // so this says nothing about it a second time.
    if error != "reconnect-failed" && channel_id.starts_with("dm_") {
        return None;
    }
    if error != "reconnect-failed" {
        return Some(error.to_string());
    }
    Some(if ever_connected { DROPPED } else { NEVER_REACHED }.to_string())
}

/// Leaving a server while in one of its voice channels ends the call.
///
/// Any state but Disconnected, not just Connected: a call waiting on a socket
/// that is never coming back holds the microphone open (GRYT-1322).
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

/// The server hanging up on us. Being kicked from one server should not drop
/// a call on another, so a payload that names a different host is ignored.
pub fn server_disconnect_is_ours(detail_host: Option<&str>, connected_host: Option<&str>) -> bool {
    match (detail_host, connected_host) {
        (Some(detail), Some(connected)) => detail == connected,
        _ => true,
    }
}

/// `deviceAdoption.ts`: what to do with a device the engine reports.
///
/// A stored choice wins, but only once it has been read: before that,
/// "nothing chosen" and "not read yet" both look like `""`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adoption {
    /// Write the engine's report down.
    Write,
    /// The case that was missing: keep the report until the settings arrive.
    Hold,
    /// Something is stored already; leave it alone.
    Keep,
}

pub fn adopt_device(settings_loaded: bool, stored_id: Option<&str>) -> Adoption {
    if !settings_loaded {
        return Adoption::Hold;
    }
    // Recording a fallback over a choice is what let unplugging a headset
    // replace it, so anything already stored is left alone.
    match stored_id {
        Some(id) if !id.is_empty() => Adoption::Keep,
        _ => Adoption::Write,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_report_waits_for_the_stored_choice_to_be_read() {
        // Before the settings land, "nothing chosen" and "not read yet" are
        // the same empty string, so neither is written over.
        assert_eq!(adopt_device(false, None), Adoption::Hold);
        assert_eq!(adopt_device(false, Some("mic-1")), Adoption::Hold);
        // After: a stored choice stands, and nothing stored takes the report.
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
        // Still true: the call that just ended did connect.
        assert!(life.ever_connected());
        // A new attempt clears it, so the next failure is judged on its own.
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
        // FAILED still has retries left.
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
        assert_eq!(dropped.as_deref(), Some(DROPPED));
        assert_eq!(never.as_deref(), Some(NEVER_REACHED));
    }

    #[test]
    fn a_refused_dm_call_is_said_once_by_whoever_rang() {
        assert_eq!(
            failure_message(Some("busy"), Connection::Disconnected, "dm_abc", true),
            None
        );
        // Giving up on the network is still said, even in a DM.
        assert!(
            failure_message(Some("reconnect-failed"), Connection::Disconnected, "dm_abc", true)
                .is_some()
        );
        // A channel that is not a DM says the engine's own words.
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
        // Already out: nothing to end.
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
        // Looking at it is enough, even mid-removal.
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
        // No host in the payload is taken as ours, which is what the old
        // code did and what a server too old to send one still produces.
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
