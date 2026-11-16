//! `ReportsPanel.tsx`: the Reports page of server settings (GRYT-1768). One
//! card per reported person and one per reported message, with every open
//! report about it folded in.

use serde::Deserialize;

use crate::protocol::Attachment;

/// Why one person reported somebody. The name is snapshotted on the server,
/// so it survives the reporter leaving.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Reason {
    #[serde(rename = "reporterServerUserId", default)]
    pub reporter_server_user_id: String,
    #[serde(rename = "reporterNickname", default)]
    pub reporter_nickname: Option<String>,
    #[serde(default)]
    pub reason: String,
    #[serde(rename = "createdAt", default)]
    pub created_at: String,
}

/// A person somebody reported, with every open report about them.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct UserReport {
    #[serde(rename = "reportedServerUserId", default)]
    pub reported_server_user_id: String,
    #[serde(rename = "reportedNickname", default)]
    pub reported_nickname: Option<String>,
    #[serde(rename = "reportCount", default)]
    pub report_count: i64,
    #[serde(default)]
    pub reporters: Vec<String>,
    #[serde(default)]
    pub reasons: Vec<Reason>,
    #[serde(rename = "firstReportedAt", default)]
    pub first_reported_at: String,
    #[serde(rename = "reportIds", default)]
    pub report_ids: Vec<String>,
}

/// A reported message. Reporters come as ids only, with no snapshot of
/// their names.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct MessageReport {
    #[serde(rename = "messageId", default)]
    pub message_id: String,
    #[serde(rename = "conversationId", default)]
    pub conversation_id: String,
    #[serde(rename = "messageText", default)]
    pub message_text: Option<String>,
    #[serde(default)]
    pub attachments: Option<Vec<String>>,
    #[serde(rename = "enrichedAttachments", default)]
    pub enriched_attachments: Option<Vec<Option<Attachment>>>,
    #[serde(rename = "senderServerUserId", default)]
    pub sender_server_user_id: String,
    #[serde(rename = "senderNickname", default)]
    pub sender_nickname: Option<String>,
    #[serde(rename = "reportCount", default)]
    pub report_count: i64,
    #[serde(default)]
    pub reporters: Vec<String>,
    #[serde(rename = "firstReportedAt", default)]
    pub first_reported_at: String,
    #[serde(rename = "reportIds", default)]
    pub report_ids: Vec<String>,
    /// From an encrypted DM: the reporter's own copy, which the server never
    /// had and can't check.
    #[serde(default)]
    pub unverified: bool,
}

/// `getNickname`'s fallback when the member list doesn't hold them: the
/// first eight characters of the id and three full stops.
pub fn short_id(server_user_id: &str) -> String {
    let head: String = server_user_id.chars().take(8).collect();
    format!("{head}...")
}

/// A name for an id, from the live member list or the short id.
pub fn live_name(server_user_id: &str, members: &[(String, String)]) -> String {
    members
        .iter()
        .find(|(id, _)| id == server_user_id)
        .map(|(_, name)| name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| short_id(server_user_id))
}

/// The snapshot first, then the live list. Reporters leaving is the
/// ordinary case, and the live list no longer holds them.
pub fn reporter_name(snapshot: Option<&str>, server_user_id: &str, members: &[(String, String)]) -> String {
    match snapshot.filter(|s| !s.is_empty()) {
        Some(name) => name.to_string(),
        None => live_name(server_user_id, members),
    }
}

/// "Reported by: …" on a message card. It only has ids, so somebody who
/// has left reads as a short id.
pub fn reported_by(reporters: &[String], members: &[(String, String)]) -> String {
    let names: Vec<String> = reporters.iter().map(|r| live_name(r, members)).collect();
    format!("Reported by: {}", names.join(", "))
}

pub fn count_chip(n: i64) -> String {
    format!("{n} {}", if n == 1 { "report" } else { "reports" })
}

/// "People — 2", "Messages — 5".
pub fn section_label(people: bool, n: usize) -> String {
    format!("{} \u{2014} {n}", if people { "People" } else { "Messages" })
}

/// What a message card's quote shows when there is nothing in it.
pub fn is_empty_message(report: &MessageReport) -> bool {
    report.message_text.as_deref().unwrap_or_default().is_empty()
        && report.attachments.as_ref().is_none_or(|a| a.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageAction {
    Approve,
    Delete,
    DeleteAllAndBan,
}

impl MessageAction {
    pub fn as_str(self) -> &'static str {
        match self {
            MessageAction::Approve => "approve",
            MessageAction::Delete => "delete",
            MessageAction::DeleteAllAndBan => "delete_all_and_ban",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "approve" => Some(MessageAction::Approve),
            "delete" => Some(MessageAction::Delete),
            "delete_all_and_ban" => Some(MessageAction::DeleteAllAndBan),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserAction {
    Dismiss,
    Kick,
    Ban,
}

impl UserAction {
    pub fn as_str(self) -> &'static str {
        match self {
            UserAction::Dismiss => "dismiss",
            UserAction::Kick => "kick",
            UserAction::Ban => "ban",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "dismiss" => Some(UserAction::Dismiss),
            "kick" => Some(UserAction::Kick),
            "ban" => Some(UserAction::Ban),
            _ => None,
        }
    }

    pub fn toast(self) -> &'static str {
        match self {
            UserAction::Dismiss => "Report dismissed",
            UserAction::Kick => "User kicked",
            UserAction::Ban => "User banned",
        }
    }
}

/// What `reports:resolve` is sent. A ban sends the sender too, so the
/// server can delete every message of theirs.
pub fn resolve_payload(report: &MessageReport, action: MessageAction) -> serde_json::Value {
    let mut out = serde_json::json!({
        "messageId": report.message_id,
        "conversationId": report.conversation_id,
        "action": action.as_str(),
    });
    if action == MessageAction::DeleteAllAndBan
        && let Some(map) = out.as_object_mut()
    {
        map.insert("senderServerUserId".into(), report.sender_server_user_id.clone().into());
    }
    out
}

pub fn resolve_user_payload(reported: &str, action: UserAction) -> serde_json::Value {
    serde_json::json!({ "reportedServerUserId": reported, "action": action.as_str() })
}

/// `reports:resolved`, applied to the list. A ban takes every card from
/// that sender. Anything else takes the one card.
pub fn apply_resolved(list: &mut Vec<MessageReport>, message_id: &str, action: Option<MessageAction>) {
    if action == Some(MessageAction::DeleteAllAndBan)
        && let Some(sender) = list
            .iter()
            .find(|r| r.message_id == message_id)
            .map(|r| r.sender_server_user_id.clone())
    {
        list.retain(|r| r.sender_server_user_id != sender);
        return;
    }
    list.retain(|r| r.message_id != message_id);
}

/// The toast for a resolved message. An unverified one can't be deleted
/// from anywhere the server can reach, so it reads as closed.
pub fn resolved_toast(action: Option<MessageAction>, was_unverified: bool, deleted: i64) -> Option<String> {
    match action? {
        MessageAction::DeleteAllAndBan => Some(format!("User banned & {deleted} messages deleted")),
        MessageAction::Approve => Some("Report dismissed".to_string()),
        MessageAction::Delete => Some(if was_unverified { "Report closed" } else { "Message deleted" }.to_string()),
    }
}

/// Which confirmation a message action opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Ban,
    Close,
    Delete,
}

pub fn confirm_kind(action: MessageAction, unverified: bool) -> Confirm {
    match action {
        MessageAction::DeleteAllAndBan => Confirm::Ban,
        _ if unverified => Confirm::Close,
        _ => Confirm::Delete,
    }
}

impl Confirm {
    pub fn title(self) -> &'static str {
        match self {
            Confirm::Ban => "Delete all messages & ban user?",
            Confirm::Close => "Close this report?",
            Confirm::Delete => "Delete this message?",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Confirm::Ban => "Delete All & Ban",
            Confirm::Close => "Close Report",
            Confirm::Delete => "Delete Message",
        }
    }

    /// The ban's sentence is built around two bold stretches instead.
    pub fn description(self) -> &'static str {
        match self {
            Confirm::Ban => "",
            Confirm::Close => "This closes the report. The message itself stays untouched. It's end-to-end encrypted, so only the people in that conversation have a copy.",
            Confirm::Delete => "This will permanently delete this reported message. This cannot be undone.",
        }
    }
}

/// The ban confirmation's sentence, as four runs: plain, bold, plain, bold
/// name, and the tail.
pub fn ban_description(sender: Option<&str>) -> [String; 5] {
    [
        "This will permanently delete ".to_string(),
        "all messages".to_string(),
        " from ".to_string(),
        sender.filter(|s| !s.is_empty()).unwrap_or("this user").to_string(),
        " across every channel and ban them from the server. This cannot be undone.".to_string(),
    ]
}

pub fn user_confirm_title(action: UserAction, name: &str) -> String {
    format!("{} {name}?", if action == UserAction::Ban { "Ban" } else { "Kick" })
}

pub fn user_confirm_description(action: UserAction) -> String {
    let first = if action == UserAction::Ban {
        "They are removed and cannot rejoin. Their messages stay where they are \u{2014} delete those from the message queue or their profile if they should go too."
    } else {
        "They are removed now and can rejoin. Their messages stay where they are."
    };
    format!("{first} Every open report about them is closed either way.")
}

pub fn delete_tooltip(unverified: bool) -> &'static str {
    if unverified { "Close this report" } else { "Delete this message" }
}

pub const TITLE: &str = "Reports";
pub const INTRO: &str =
    "Reported messages, and people reported for something with no single message behind it.";
pub const NONE_PENDING: &str = "No pending reports";
pub const TRY_AGAIN: &str = "Try again";
pub const NOT_CONNECTED: &str = "Not connected to this server.";
pub const JOIN_AGAIN: &str = "Join this server again to see its reports.";
pub const LOAD_FAILED: &str = "Couldn't load the reports.";
pub const LOST: &str = "Lost the connection to this server.";
pub const EMPTY_MESSAGE: &str = "(empty message)";
pub const UNVERIFIED_CHIP: &str = "Reporter\u{2019}s copy, unverified";
pub const UNVERIFIED_TIP: &str = "This came from an encrypted DM, so the server never had a copy. It's what the reporter's app says the message was.";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn members() -> Vec<(String, String)> {
        vec![("u-kari".into(), "Kari".into())]
    }

    fn message(id: &str, sender: &str) -> MessageReport {
        MessageReport {
            message_id: id.into(),
            conversation_id: "c".into(),
            sender_server_user_id: sender.into(),
            message_text: Some("hi".into()),
            ..Default::default()
        }
    }

    #[test]
    fn the_wire_shape_reads() {
        let r: MessageReport = serde_json::from_value(json!({
            "messageId": "m1",
            "conversationId": "general",
            "messageText": "buy now",
            "attachments": ["f1"],
            "enrichedAttachments": [{ "file_id": "f1", "mime": "image/png", "original_name": "a.png" }],
            "senderServerUserId": "u-spam",
            "reportCount": 3,
            "reporters": ["u-kari"],
            "unverified": true
        }))
        .unwrap();
        assert!(r.unverified);
        assert_eq!(r.enriched_attachments.unwrap()[0].as_ref().unwrap().mime.as_deref(), Some("image/png"));
    }

    #[test]
    fn a_name_falls_back_to_a_short_id() {
        assert_eq!(live_name("u-kari", &members()), "Kari");
        assert_eq!(live_name("u-1234567890", &members()), "u-123456...");
    }

    #[test]
    fn a_person_card_prefers_the_snapshot() {
        assert_eq!(reporter_name(Some("Old name"), "u-kari", &members()), "Old name");
        assert_eq!(reporter_name(None, "u-kari", &members()), "Kari");
        // Somebody who has left, with no snapshot, is a short id.
        assert_eq!(reporter_name(None, "u-gone-forever", &members()), "u-gone-f...");
    }

    #[test]
    fn a_message_card_only_has_ids() {
        let line = reported_by(&["u-kari".into(), "u-gone-forever".into()], &members());
        assert_eq!(line, "Reported by: Kari, u-gone-f...");
    }

    #[test]
    fn counts_and_sections_read_right() {
        assert_eq!(count_chip(1), "1 report");
        assert_eq!(count_chip(6), "6 reports");
        assert_eq!(section_label(true, 2), "People \u{2014} 2");
        assert_eq!(section_label(false, 5), "Messages \u{2014} 5");
    }

    #[test]
    fn an_empty_message_has_no_text_and_no_files() {
        let mut r = message("m", "u");
        r.message_text = None;
        assert!(is_empty_message(&r));
        r.attachments = Some(vec!["f1".into()]);
        assert!(!is_empty_message(&r));
    }

    #[test]
    fn a_ban_sends_the_sender() {
        let r = message("m1", "u-spam");
        assert_eq!(resolve_payload(&r, MessageAction::DeleteAllAndBan)["senderServerUserId"], "u-spam");
        assert!(resolve_payload(&r, MessageAction::Delete).get("senderServerUserId").is_none());
        assert_eq!(resolve_user_payload("u-x", UserAction::Kick)["action"], "kick");
    }

    #[test]
    fn a_ban_clears_every_card_from_that_sender() {
        let mut list = vec![message("m1", "u-spam"), message("m2", "u-spam"), message("m3", "u-kari")];
        apply_resolved(&mut list, "m1", Some(MessageAction::DeleteAllAndBan));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].message_id, "m3");
    }

    #[test]
    fn anything_else_clears_one_card() {
        let mut list = vec![message("m1", "u-spam"), message("m2", "u-spam")];
        apply_resolved(&mut list, "m1", Some(MessageAction::Delete));
        assert_eq!(list.len(), 1);
        // A ban for a card that isn't here still drops that id, and only it.
        apply_resolved(&mut list, "m9", Some(MessageAction::DeleteAllAndBan));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn an_unverified_report_is_closed_not_deleted() {
        assert_eq!(resolved_toast(Some(MessageAction::Delete), true, 0).as_deref(), Some("Report closed"));
        assert_eq!(resolved_toast(Some(MessageAction::Delete), false, 0).as_deref(), Some("Message deleted"));
        assert_eq!(confirm_kind(MessageAction::Delete, true), Confirm::Close);
        assert_eq!(confirm_kind(MessageAction::Delete, false), Confirm::Delete);
        assert_eq!(delete_tooltip(true), "Close this report");
    }

    #[test]
    fn the_ban_toast_counts_what_went() {
        assert_eq!(
            resolved_toast(Some(MessageAction::DeleteAllAndBan), false, 12).as_deref(),
            Some("User banned & 12 messages deleted")
        );
        assert_eq!(resolved_toast(None, false, 0), None);
    }

    #[test]
    fn the_ban_confirmation_names_the_sender() {
        let parts = ban_description(Some("spammer"));
        assert_eq!(parts[1], "all messages");
        assert_eq!(parts[3], "spammer");
        assert_eq!(ban_description(None)[3], "this user");
    }

    #[test]
    fn a_person_confirmation_says_what_happens_to_their_messages() {
        assert_eq!(user_confirm_title(UserAction::Ban, "Kari"), "Ban Kari?");
        assert_eq!(user_confirm_title(UserAction::Kick, "Kari"), "Kick Kari?");
        assert!(user_confirm_description(UserAction::Ban).contains("cannot rejoin"));
        assert!(user_confirm_description(UserAction::Kick).contains("can rejoin"));
        assert!(user_confirm_description(UserAction::Kick).ends_with("closed either way."));
    }
}
