//! `ServerBansTab`, `ServerAuditTab` and `ServerJoinRequestsTab`: the three
//! short tabs under Moderation and General.
//!
//! All three answer a list event and all three refuse the same two ways
//! before emitting, so the guards and the copy live here once.

/// What `fmt` falls back to. `toLocaleString` on an invalid date gives
/// "Invalid Date", so the raw value is shown instead of a date that isn't
/// one. An empty value stays empty.
pub fn stamp(raw: &str, parsed: Option<String>) -> String {
    match parsed {
        Some(text) => text,
        None => raw.to_string(),
    }
}

pub const NOT_CONNECTED: &str = "Not connected to the server yet.";
pub const JOIN_FIRST: &str = "Join the server first.";
pub const LOADING: &str = "Loading\u{2026}";
pub const REFRESH: &str = "Refresh";

/// Why an emit was refused before it went out, which is the toast the tab
/// shows. `None` means it may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotConnected,
    NotJoined,
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Refusal::NotConnected => NOT_CONNECTED,
            Refusal::NotJoined => JOIN_FIRST,
        }
    }
}

/// The guard every refresh button runs. Connected first: a token is no use
/// without a socket, and the socket is the thing somebody can see is down.
pub fn refusal(connected: bool, access_token: Option<&str>) -> Option<Refusal> {
    if !connected {
        return Some(Refusal::NotConnected);
    }
    match access_token {
        Some(token) if !token.is_empty() => None,
        _ => Some(Refusal::NotJoined),
    }
}

// ── Bans ────────────────────────────────────────────────────────────────

pub const NO_BANS: &str = "Nobody is banned from this server.";
pub const UNBAN: &str = "Unban";
pub const PERMANENT: &str = "permanent";

/// `${bans.length} ${bans.length === 1 ? "ban" : "bans"}`, and `Loading…`
/// until the list has arrived. Zero is "0 bans" rather than the empty line,
/// which is drawn under it.
pub fn ban_count(loaded: bool, count: usize) -> String {
    if !loaded {
        return LOADING.to_string();
    }
    format!("{count} {}", if count == 1 { "ban" } else { "bans" })
}

/// A ban with no end is permanent, which is drawn in danger rather than
/// warning: the two are not the same answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BanLength {
    Permanent,
    Until(String),
}

pub fn ban_length(expires_at: Option<&str>) -> BanLength {
    match expires_at {
        Some(when) if !when.is_empty() => BanLength::Until(format!("until {when}")),
        _ => BanLength::Permanent,
    }
}

/// The footer under a name: when it happened, and who did it.
pub fn by_line(when: &str, actor: &str) -> String {
    format!("{when} \u{b7} by {actor}")
}

// ── Audit log ───────────────────────────────────────────────────────────

pub const NO_AUDIT: &str = "No audit entries.";

/// `server:audit:list` asks for this many. The tab has no paging, so the
/// list is the last hundred rather than all of it.
pub const AUDIT_LIMIT: i64 = 100;

/// The action, and the thing it was done to when there was one.
pub fn audit_title(action: &str, target: Option<&str>) -> String {
    match target {
        Some(target) if !target.is_empty() => format!("{action} \u{b7} {target}"),
        _ => action.to_string(),
    }
}

/// `meta` is a string on some rows and an object on others. A string is
/// shown as it came; an object is pretty-printed at two spaces, and the
/// element keeps its newlines.
pub fn audit_meta(meta: Option<&serde_json::Value>) -> Option<String> {
    match meta? {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => (!text.is_empty()).then(|| text.clone()),
        other => serde_json::to_string_pretty(other).ok(),
    }
}

// ── Join requests ───────────────────────────────────────────────────────

pub const NOBODY_WAITING: &str = "Nobody is waiting.";
pub const TURN_DOWN: &str = "Turn down";
pub const LET_IN: &str = "Let in";

/// Why the queue can be empty for a reason that isn't moderation, and what
/// approving somebody does not do.
pub const REQUESTS_NOTE_BEFORE: &str = "Only fills up while ";
pub const REQUESTS_NOTE_BOLD: &str = "Who can join";
pub const REQUESTS_NOTE_AFTER: &str =
    " is set to asking first. Approving somebody does not pull them in \u{2014} they get in the next time they try.";

pub fn requests_note() -> String {
    format!("{REQUESTS_NOTE_BEFORE}{REQUESTS_NOTE_BOLD}{REQUESTS_NOTE_AFTER}")
}

/// "1 person waiting", "2 people waiting", and `Loading…` until the list
/// has arrived.
pub fn waiting_count(loaded: bool, count: usize) -> String {
    if !loaded {
        return LOADING.to_string();
    }
    format!("{count} {}", if count == 1 { "person waiting" } else { "people waiting" })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Denied,
}

impl Decision {
    /// What the server calls it in `server:joinRequests:decide`.
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Approved => "approved",
            Decision::Denied => "denied",
        }
    }

    pub fn parse(raw: &str) -> Self {
        // Anything that is not the word "approved" is a refusal, which is
        // the safe way round for a toast about letting somebody in.
        if raw == "approved" { Decision::Approved } else { Decision::Denied }
    }

    pub fn toast(self) -> &'static str {
        match self {
            Decision::Approved => "Let in.",
            Decision::Denied => "Turned down.",
        }
    }
}

/// Both buttons on one row go dead while that row is being decided, and no
/// other row is touched: two moderators can be in the same queue, and the
/// one you are waiting on is not the one somebody else clicked.
pub fn row_is_waiting(deciding: Option<&str>, gryt_user_id: &str) -> bool {
    deciding == Some(gryt_user_id)
}

/// A decision and an unban are both answered on their own event rather than
/// with a fresh list, so the tab asks for one instead of dropping the row
/// and hoping. Two people can be working the same queue.
pub const ASK_AGAIN_AFTER: [&str; 2] = ["server:unban:success", "server:joinRequest:decided"];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_socket_is_the_first_thing_refused() {
        // A token is no use without a socket, and the socket is the thing
        // somebody can see is down.
        assert_eq!(refusal(false, Some("t")), Some(Refusal::NotConnected));
        assert_eq!(refusal(false, None), Some(Refusal::NotConnected));
        assert_eq!(refusal(true, None), Some(Refusal::NotJoined));
        assert_eq!(refusal(true, Some("")), Some(Refusal::NotJoined));
        assert_eq!(refusal(true, Some("t")), None);
    }

    #[test]
    fn the_refusals_say_what_to_do() {
        assert_eq!(Refusal::NotConnected.text(), NOT_CONNECTED);
        assert_eq!(Refusal::NotJoined.text(), JOIN_FIRST);
    }

    #[test]
    fn a_date_that_will_not_parse_is_shown_raw() {
        assert_eq!(stamp("whenever", None), "whenever");
        assert_eq!(stamp("2026-11-09T09:00:00Z", Some("9 Nov 2026".into())), "9 Nov 2026");
        assert_eq!(stamp("", None), "");
    }

    #[test]
    fn one_ban_is_singular() {
        assert_eq!(ban_count(true, 1), "1 ban");
        assert_eq!(ban_count(true, 0), "0 bans");
        assert_eq!(ban_count(true, 7), "7 bans");
        assert_eq!(ban_count(false, 7), LOADING);
    }

    #[test]
    fn a_ban_with_no_end_is_permanent() {
        assert_eq!(ban_length(None), BanLength::Permanent);
        assert_eq!(ban_length(Some("")), BanLength::Permanent);
        assert_eq!(
            ban_length(Some("9 Nov 2026")),
            BanLength::Until("until 9 Nov 2026".into())
        );
    }

    #[test]
    fn the_footer_names_who_did_it() {
        assert_eq!(by_line("9 Nov 2026", "Sivert"), "9 Nov 2026 \u{b7} by Sivert");
        assert_eq!(
            by_line("9 Nov 2026", crate::actor::THE_SERVER),
            "9 Nov 2026 \u{b7} by the server"
        );
    }

    #[test]
    fn an_audit_title_carries_the_target_when_there_is_one() {
        assert_eq!(audit_title("ban", Some("u-1")), "ban \u{b7} u-1");
        assert_eq!(audit_title("ban", None), "ban");
        assert_eq!(audit_title("ban", Some("")), "ban");
    }

    #[test]
    fn audit_meta_takes_a_string_as_it_came() {
        assert_eq!(audit_meta(Some(&json!("spam"))).as_deref(), Some("spam"));
        assert_eq!(audit_meta(Some(&json!(""))), None);
    }

    #[test]
    fn audit_meta_pretty_prints_an_object() {
        let out = audit_meta(Some(&json!({ "reason": "spam" }))).expect("some");
        // Two spaces and a newline, which is why the element keeps them.
        assert!(out.contains('\n'), "{out}");
        assert!(out.contains("  \"reason\": \"spam\""), "{out}");
    }

    #[test]
    fn audit_meta_is_nothing_when_the_row_has_none() {
        assert_eq!(audit_meta(None), None);
        assert_eq!(audit_meta(Some(&json!(null))), None);
    }

    #[test]
    fn one_person_waiting_is_singular() {
        assert_eq!(waiting_count(true, 1), "1 person waiting");
        assert_eq!(waiting_count(true, 0), "0 people waiting");
        assert_eq!(waiting_count(true, 3), "3 people waiting");
        assert_eq!(waiting_count(false, 3), LOADING);
    }

    #[test]
    fn the_note_reads_as_one_sentence() {
        let note = requests_note();
        assert!(note.starts_with("Only fills up while Who can join is set to"), "{note}");
        assert!(note.ends_with("the next time they try."), "{note}");
    }

    #[test]
    fn a_decision_is_two_words_each_way() {
        assert_eq!(Decision::Approved.as_str(), "approved");
        assert_eq!(Decision::Denied.as_str(), "denied");
        assert_eq!(Decision::Approved.toast(), "Let in.");
        assert_eq!(Decision::Denied.toast(), "Turned down.");
    }

    #[test]
    fn anything_but_approved_reads_as_turned_down() {
        assert_eq!(Decision::parse("approved"), Decision::Approved);
        assert_eq!(Decision::parse("denied"), Decision::Denied);
        assert_eq!(Decision::parse(""), Decision::Denied);
        assert_eq!(Decision::parse("Approved"), Decision::Denied);
    }

    #[test]
    fn only_the_row_being_decided_goes_dead() {
        assert!(row_is_waiting(Some("u-1"), "u-1"));
        assert!(!row_is_waiting(Some("u-1"), "u-2"));
        assert!(!row_is_waiting(None, "u-1"));
    }
}
