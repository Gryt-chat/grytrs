use crate::lang::{Msg, msg, tr};
use crate::trf;
use serde_json::json;

use crate::chat_error::{rate_limit_toast, RecentToasts};
use crate::protocol::Refusal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Error,
    Plain,
    Info,
    Clock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub id: Option<String>,
    pub text: String,
    pub look: Look,
    pub after_ms: i64,
    pub for_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub hints: Vec<Hint>,
    pub drop_invite: bool,
}

pub const TOAST_MS: i64 = 4_000;
pub const REAPPLY: Msg = msg("You can re-apply to join this server or remove it from your list. Check the server settings for more options.");
pub const REMOVE: Msg = msg("You can remove this server from your list if you no longer need access.");

const MODERATION: [&str; 8] = ["forbidden", "not_found", "kick_failed", "ban_failed", "unban_failed", "mute_failed", "deafen_failed", "bans_failed"];

// The code and the text of a refusal, for a log. Another server wrote it, so it's kept short and on one line.
pub fn brief(error: &serde_json::Value) -> String {
    let short = |v: &serde_json::Value| v.as_str().map(|s| s.chars().take(200).collect::<String>());
    match (short(&error["error"]).or_else(|| short(&error["code"])), short(&error["message"]).or_else(|| short(error))) {
        (Some(code), Some(text)) => format!("{code:?} {text:?}"),
        (Some(one), None) | (None, Some(one)) => format!("{one:?}"),
        (None, None) => "without a reason".into(),
    }
}

fn hint(look: Look, text: String, for_ms: i64) -> Hint {
    Hint { id: None, text, look, after_ms: 0, for_ms }
}

pub fn hints(r: &Refusal, host: &str, recent: &mut RecentToasts, now: f64) -> Shown {
    let message = r.message.clone().filter(|m| !m.is_empty());
    let or = |fallback: &str| message.clone().unwrap_or_else(|| fallback.to_string());
    let error = |fallback: &str, for_ms| hint(Look::Error, or(fallback), for_ms);
    let code = if r.plain { "" } else { r.error.as_deref().unwrap_or_default() };
    let hints = match code {
        "rate_limited" if message.is_some() => {
            let raw = json!({ "error": code, "message": message, "retryAfterMs": r.retry_after_ms });
            rate_limit_toast(&raw, tr("Server connection"), recent, now)
                .map(|t| Hint { id: t.id, ..hint(Look::Error, t.text, TOAST_MS) })
                .into_iter()
                .collect()
        }
        "invalid_invite" => {
            let hints = vec![error(tr("Invalid invite code."), 6_000), hint(Look::Plain, trf!("Open a fresh invite link to re-join {host}.", host), 8_000)];
            return Shown { hints, drop_invite: true };
        }
        "invite_rate_limited" => vec![error(tr("Too many incorrect invite attempts. Please wait."), 6_000)],
        "approval_pending" => vec![hint(Look::Clock, or(tr("This server admits people by request. Yours is with the moderators.")), 8_000)],
        "invite_required" => vec![error(tr("This server is invite-only."), 6_000), hint(Look::Plain, trf!("Open an invite link to join {host}.", host), 8_000)],
        "user_not_authorized" | "join_token_invalid" | "join_verification_failed" => {
            let next = if r.can_reapply == Some(true) { hint(Look::Info, tr(REAPPLY).into(), 8_000) } else { hint(Look::Info, tr(REMOVE).into(), 6_000) };
            vec![error(tr("You are not authorized to join this server."), 6_000), Hint { after_ms: 2_000, ..next }]
        }
        "owner_cannot_leave" | "leave_failed" | "not_registered" => vec![error(tr("Could not leave this server."), 8_000)],
        c if MODERATION.contains(&c) => vec![error(tr("That action was refused."), TOAST_MS)],
        "identity_tier_refused" => vec![error(tr("This server requires a Gryt account to join."), 6_000)],
        "join_refused" | "banned" | "membership_required" => vec![error(&trf!("Sorry, you can't join {host}.", host), TOAST_MS)],
        _ => vec![error(&trf!("Couldn't join {host}. Try again in a moment.", host), TOAST_MS)],
    };
    Shown { hints, drop_invite: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(v: serde_json::Value) -> Refusal {
        Refusal::from_value(&v)
    }

    fn texts(v: serde_json::Value) -> Vec<(String, Look, i64, i64)> {
        hints(&refusal(v), "chat.example", &mut RecentToasts::default(), 0.0).hints.into_iter().map(|h| (h.text, h.look, h.after_ms, h.for_ms)).collect()
    }

    #[test]
    fn a_refusal_is_logged_with_its_code_and_text_on_one_line() {
        assert_eq!(brief(&json!("Message not found")), r#""Message not found""#);
        assert_eq!(brief(&json!({ "error": "forbidden", "message": "No.\nReally" })), r#""forbidden" "No.\nReally""#);
        assert_eq!((brief(&json!({ "error": "x" })), brief(&json!(5))), (r#""x""#.into(), "without a reason".into()));
    }

    #[test]
    fn an_invalid_invite_says_what_to_do_and_drops_the_code() {
        let shown = hints(&refusal(json!({ "error": "invalid_invite" })), "chat.example", &mut RecentToasts::default(), 0.0);
        assert!(shown.drop_invite);
        assert_eq!(shown.hints[0].text, "Invalid invite code.");
        assert_eq!(shown.hints[1].text, "Open a fresh invite link to re-join chat.example.");
        assert_eq!((shown.hints[1].look, shown.hints[1].for_ms), (Look::Plain, 8_000));
    }

    #[test]
    fn the_servers_own_words_win_over_the_fallback() {
        assert_eq!(texts(json!({ "error": "invite_required", "message": "Ask Kari." }))[0].0, "Ask Kari.");
        assert_eq!(texts(json!({ "error": "invite_required" }))[1].0, "Open an invite link to join chat.example.");
        assert_eq!(texts(json!({ "error": "forbidden" }))[0].0, "That action was refused.");
        assert_eq!(texts(json!({ "error": "banned" }))[0].0, "Sorry, you can't join chat.example.");
        assert_eq!(texts(json!("Failed to get server details"))[0].0, "Couldn't join chat.example. Try again in a moment.");
    }

    #[test]
    fn a_refusal_points_at_reapplying_two_seconds_later() {
        let again = texts(json!({ "error": "user_not_authorized", "canReapply": true }));
        assert_eq!(again[1], (tr(REAPPLY).to_string(), Look::Info, 2_000, 8_000));
        let gone = texts(json!({ "error": "join_token_invalid" }));
        assert_eq!(gone[1], (tr(REMOVE).to_string(), Look::Info, 2_000, 6_000));
    }

    #[test]
    fn waiting_for_approval_is_not_an_error() {
        let shown = texts(json!({ "error": "approval_pending" }));
        assert_eq!(shown, vec![("This server admits people by request. Yours is with the moderators.".into(), Look::Clock, 0, 8_000)]);
    }

    #[test]
    fn a_rate_limit_says_how_long_and_only_once() {
        let mut recent = RecentToasts::default();
        let r = refusal(json!({ "error": "rate_limited", "message": "Slow down.", "retryAfterMs": 5000 }));
        assert_eq!(hints(&r, "h", &mut recent, 0.0).hints[0].text, "Slow down. Please wait 5 seconds before trying again.");
        assert!(hints(&r, "h", &mut recent, 500.0).hints.is_empty());
    }
}
