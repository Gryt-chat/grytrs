use crate::lang::{Msg, msg, tr};
use crate::trf;

pub fn stamp(raw: &str, parsed: Option<String>) -> String {
    match parsed {
        Some(text) => text,
        None => raw.to_string(),
    }
}

pub const NOT_CONNECTED: Msg = msg("Not connected to the server yet.");
pub const JOIN_FIRST: Msg = msg("Join the server first.");
pub const LOADING: Msg = msg("Loading\u{2026}");
pub const REFRESH: Msg = msg("Refresh");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotConnected,
    NotJoined,
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Refusal::NotConnected => tr(NOT_CONNECTED),
            Refusal::NotJoined => tr(JOIN_FIRST),
        }
    }
}

pub fn refusal(connected: bool, access_token: Option<&str>) -> Option<Refusal> {
    if !connected {
        return Some(Refusal::NotConnected);
    }
    match access_token {
        Some(token) if !token.is_empty() => None,
        _ => Some(Refusal::NotJoined),
    }
}

pub const NO_BANS: Msg = msg("Nobody is banned from this server.");
pub const UNBAN: Msg = msg("Unban");
pub const PERMANENT: &str = "permanent";

pub fn ban_count(loaded: bool, count: usize) -> String {
    if !loaded {
        return tr(LOADING).to_string();
    }
    format!("{count} {}", if count == 1 { "ban" } else { "bans" })
}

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

pub fn by_line(when: &str, actor: &str) -> String {
    trf!("{when} \u{b7} by {actor}", when, actor)
}

pub const NO_AUDIT: Msg = msg("No audit entries.");

pub const AUDIT_LIMIT: i64 = 100;

pub fn audit_title(action: &str, target: Option<&str>) -> String {
    match target {
        Some(target) if !target.is_empty() => format!("{action} \u{b7} {target}"),
        _ => action.to_string(),
    }
}

pub fn audit_meta(meta: Option<&serde_json::Value>) -> Option<String> {
    match meta? {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => (!text.is_empty()).then(|| text.clone()),
        other => serde_json::to_string_pretty(other).ok(),
    }
}

pub const NOBODY_WAITING: Msg = msg("Nobody is waiting.");
pub const TURN_DOWN: Msg = msg("Turn down");
pub const LET_IN: Msg = msg("Let in");

pub const REQUESTS_NOTE_BEFORE: Msg = msg("Only fills up while ");
pub const REQUESTS_NOTE_BOLD: Msg = msg("Who can join");
pub const REQUESTS_NOTE_AFTER: Msg =
    msg(" is set to asking first. Approving somebody does not pull them in \u{2014} they get in the next time they try.");

pub fn requests_note() -> String {
    format!("{}{}{}", tr(REQUESTS_NOTE_BEFORE), tr(REQUESTS_NOTE_BOLD), tr(REQUESTS_NOTE_AFTER))
}

pub fn waiting_count(loaded: bool, count: usize) -> String {
    if !loaded {
        return tr(LOADING).to_string();
    }
    format!("{count} {}", if count == 1 { "person waiting" } else { "people waiting" })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Denied,
}

impl Decision {
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Approved => "approved",
            Decision::Denied => "denied",
        }
    }

    pub fn parse(raw: &str) -> Self {
        if raw == "approved" { Decision::Approved } else { Decision::Denied }
    }

    pub fn toast(self) -> &'static str {
        match self {
            Decision::Approved => tr("Let in."),
            Decision::Denied => tr("Turned down."),
        }
    }
}

pub fn row_is_waiting(deciding: Option<&str>, gryt_user_id: &str) -> bool {
    deciding == Some(gryt_user_id)
}

pub const ASK_AGAIN_AFTER: [&str; 2] = ["server:unban:success", "server:joinRequest:decided"];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_socket_is_the_first_thing_refused() {
        assert_eq!(refusal(false, Some("t")), Some(Refusal::NotConnected));
        assert_eq!(refusal(false, None), Some(Refusal::NotConnected));
        assert_eq!(refusal(true, None), Some(Refusal::NotJoined));
        assert_eq!(refusal(true, Some("")), Some(Refusal::NotJoined));
        assert_eq!(refusal(true, Some("t")), None);
    }

    #[test]
    fn the_refusals_say_what_to_do() {
        assert_eq!(Refusal::NotConnected.text(), tr(NOT_CONNECTED));
        assert_eq!(Refusal::NotJoined.text(), tr(tr(JOIN_FIRST)));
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
        assert_eq!(ban_count(false, 7), tr(LOADING));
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
        assert_eq!(waiting_count(false, 3), tr(LOADING));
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
