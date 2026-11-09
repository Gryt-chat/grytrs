//! `ReportUserDialog.tsx` and `useReportUser.ts`: reporting a person rather
//! than a message, and `useBlocks.ts`, the list the dialog's block offer reads.

use serde::Deserialize;
use std::collections::HashMap;

/// `REPORT_REASON_MAX`. Counted the way JS counts `length`, in UTF-16 units.
pub const REASON_MAX: usize = 1000;
/// `NO_ANSWER_MS`: a server that predates `user:report` never answers.
pub const NO_ANSWER_MS: i64 = 6_000;

pub const FIELD_LABEL: &str = "What happened?";
pub const PLACEHOLDER: &str =
    "Following me between channels and repeating it after I asked them to stop";
pub const CONFIRM: &str = "Report";
pub const BLOCK_LABEL: &str =
    "Block them as well, so they cannot reach you while this is looked at";

pub const SENT: &str = "Report sent to the moderators";
pub const ALREADY: &str = "You already have an open report about them";
pub const TOO_OLD: &str = "This server is too old to take reports about a person";

pub fn title(nickname: &str) -> String {
    format!("Report {nickname}?")
}

pub fn description(nickname: &str) -> String {
    format!(
        "This goes to the moderators of this server, who can see that it came from you. {nickname} is told nothing."
    )
}

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `{trimmed.length}/{REPORT_REASON_MAX}`.
pub fn counter(reason: &str) -> String {
    format!("{}/{REASON_MAX}", units(reason.trim()))
}

pub fn can_submit(reason: &str) -> bool {
    let n = units(reason.trim());
    n > 0 && n <= REASON_MAX
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub server_user_id: String,
    pub nickname: String,
}

/// The dialog while it's open. The offer to block starts ticked unless they
/// are blocked already, and then it isn't drawn at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub target: Target,
    pub also_block: bool,
}

impl Draft {
    pub fn open(target: Target, already_blocked: bool) -> Self {
        Self { target, also_block: !already_blocked }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submit {
    pub server_user_id: String,
    pub reason: String,
    pub also_block: bool,
}

/// What Report sends, or nothing when the reason is empty or too long.
pub fn submit(draft: &Draft, reason: &str, already_blocked: bool) -> Option<Submit> {
    if !can_submit(reason) {
        return None;
    }
    Some(Submit {
        server_user_id: draft.target.server_user_id.clone(),
        reason: reason.trim().to_string(),
        also_block: draft.also_block && !already_blocked,
    })
}

/// Reports waiting on an answer, keyed by who they're about, with the time
/// the "too old" toast is due.
#[derive(Debug, Default, Clone)]
pub struct Waiting(HashMap<String, i64>);

impl Waiting {
    /// A second report about the same person restarts the clock.
    pub fn start(&mut self, server_user_id: &str, now: i64) {
        self.0.insert(server_user_id.to_string(), now + NO_ANSWER_MS);
    }

    /// True when this answer belongs to a report still waiting. A late answer
    /// after the toast has fired, or one nobody asked for, says nothing.
    pub fn settle(&mut self, server_user_id: &str) -> bool {
        self.0.remove(server_user_id).is_some()
    }

    /// Who has gone unanswered by `now`, removed as they're returned.
    pub fn expired(&mut self, now: i64) -> Vec<String> {
        let due: Vec<String> =
            self.0.iter().filter(|(_, at)| **at <= now).map(|(id, _)| id.clone()).collect();
        for id in &due {
            self.0.remove(id);
        }
        due
    }

    /// A disconnect isn't evidence the server is too old, so everything is
    /// dropped without a toast.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// `BlockedPerson`. Keyed on the account, so `server_user_id` is null once
/// they have left.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedPerson {
    pub gryt_user_id: String,
    #[serde(default)]
    pub server_user_id: Option<String>,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

pub fn is_blocked(list: &[BlockedPerson], server_user_id: &str) -> bool {
    !server_user_id.is_empty()
        && list.iter().any(|b| b.server_user_id.as_deref() == Some(server_user_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target { server_user_id: "su_2".into(), nickname: "linkbot".into() }
    }

    #[test]
    fn copy_names_the_person() {
        assert_eq!(title("linkbot"), "Report linkbot?");
        assert!(description("linkbot").ends_with("linkbot is told nothing."));
    }

    #[test]
    fn the_reason_is_required_and_trimmed() {
        assert!(!can_submit(""));
        assert!(!can_submit("   \n "));
        assert!(can_submit(" spam "));
        assert_eq!(counter("  spam  "), "4/1000");
    }

    #[test]
    fn the_limit_counts_utf16_units_like_js() {
        let emoji = "\u{1F600}".repeat(500);
        assert_eq!(counter(&emoji), "1000/1000");
        assert!(can_submit(&emoji));
        assert!(!can_submit(&format!("{emoji}a")));
    }

    #[test]
    fn the_block_offer_starts_ticked_unless_already_blocked() {
        assert!(Draft::open(target(), false).also_block);
        assert!(!Draft::open(target(), true).also_block);
    }

    #[test]
    fn submit_sends_the_trimmed_reason() {
        let d = Draft::open(target(), false);
        let s = submit(&d, "  following me  ", false).unwrap();
        assert_eq!(s.reason, "following me");
        assert_eq!(s.server_user_id, "su_2");
        assert!(s.also_block);
        assert!(submit(&d, " ", false).is_none());
    }

    #[test]
    fn somebody_blocked_meanwhile_is_not_blocked_twice() {
        let d = Draft::open(target(), false);
        assert!(!submit(&d, "x", true).unwrap().also_block);
    }

    #[test]
    fn an_answer_settles_once_and_silence_expires() {
        let mut w = Waiting::default();
        w.start("su_2", 1_000);
        assert!(w.expired(6_999).is_empty());
        assert!(w.settle("su_2"));
        assert!(!w.settle("su_2"));
        w.start("su_3", 1_000);
        assert_eq!(w.expired(7_000), vec!["su_3".to_string()]);
        assert!(w.is_empty());
    }

    #[test]
    fn reporting_again_restarts_the_clock() {
        let mut w = Waiting::default();
        w.start("su_2", 0);
        w.start("su_2", 5_000);
        assert!(w.expired(6_000).is_empty());
        assert_eq!(w.expired(11_000).len(), 1);
    }

    #[test]
    fn a_block_that_outlived_the_member_matches_nobody() {
        let list: Vec<BlockedPerson> = serde_json::from_value(serde_json::json!([
            { "grytUserId": "g1", "serverUserId": "su_2", "nickname": "linkbot", "createdAt": "x" },
            { "grytUserId": "g2", "serverUserId": null, "nickname": null, "createdAt": "y" }
        ]))
        .unwrap();
        assert!(is_blocked(&list, "su_2"));
        assert!(!is_blocked(&list, "su_3"));
        assert!(!is_blocked(&list, ""));
    }
}
