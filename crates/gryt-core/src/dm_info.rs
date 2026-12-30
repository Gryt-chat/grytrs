use crate::trn;
use crate::lang::{Msg, msg, tr};

pub const THUMBS: usize = 6;

pub const PINNED_SHOWN: usize = 5;

pub fn where_line(status_label: Option<&str>, activity: Option<&str>) -> String {
    [status_label, activity]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn shared_files_detail(count: usize) -> String {
    trn!(count, "{count} on this device", "{count} on this device")
}

pub fn shared_files(messages: &[crate::protocol::Message]) -> Vec<crate::protocol::Attachment> {
    messages.iter().rev().flat_map(|m| m.files().to_vec()).collect()
}

pub const NO_FILES: Msg = msg("Nothing shared that this device has.");

pub fn members_detail(members: usize) -> String {
    trn!(members + 1, "{count} with you", "{count} with you")
}

pub fn pinned_text(text: Option<&str>) -> &str {
    match text {
        Some(t) if !t.trim().is_empty() => t,
        _ => tr("Attachment"),
    }
}

pub fn is_image(mime: Option<&str>) -> bool {
    mime.is_some_and(|m| m.starts_with("image/"))
}

pub fn encrypting_detail(done: usize, total: usize) -> String {
    format!("{done} of {total}")
}

pub const SEARCH_LABEL: Msg = msg("Search in this chat");
pub const CODES_LABEL: Msg = msg("Compare codes");
pub const CODES_COMPARED: Msg = msg("Compared");
pub const IMPORT_LABEL: Msg = msg("Import from Discord");
pub const ENCRYPTING_LABEL: Msg = msg("Encrypting older messages");
pub const HIDE_LABEL: Msg = msg("Hide conversation");
pub const FULL_CARD_LABEL: Msg = msg("Full card");
pub const SHOW_LESS_LABEL: Msg = msg("Show less");

pub const GROUP_NOTE: Msg = msg("Anybody here can rename it or add people.");
pub const EDIT_GROUP_LABEL: Msg = msg("Edit group");
pub const ADD_LABEL: Msg = msg("Add someone");
pub const LEAVE_LABEL: Msg = msg("Leave group");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_line_carries_a_separator_only_where_both_halves_are_there() {
        assert_eq!(where_line(Some("Online"), Some("Factorio")), "Online · Factorio");
        assert_eq!(where_line(Some("Online"), None), "Online");
        assert_eq!(where_line(None, Some("Factorio")), "Factorio");
        assert_eq!(where_line(None, None), "");
    }

    #[test]
    fn an_empty_activity_is_dropped_rather_than_separated() {
        assert_eq!(where_line(Some("AFK"), Some("")), "AFK");
        assert_eq!(where_line(Some("AFK"), Some("   ")), "AFK");
        assert_eq!(where_line(Some(""), Some("")), "");
    }

    #[test]
    fn shared_files_run_newest_first_and_skip_messages_without_any() {
        let msg = |id: &str, files: &[&str]| -> crate::protocol::Message {
            let rows: Vec<_> = files.iter().map(|f| serde_json::json!({ "file_id": f })).collect();
            serde_json::from_value(serde_json::json!({ "messageId": id, "conversationId": "c", "text": "", "enriched_attachments": rows })).unwrap()
        };
        let list = [msg("1", &["a"]), msg("2", &[]), msg("3", &["b", "c"])];
        let ids: Vec<String> = shared_files(&list).into_iter().map(|f| f.file_id).collect();
        assert_eq!(ids, ["b", "c", "a"]);
    }

    #[test]
    fn the_file_count_says_which_device_it_counted() {
        assert_eq!(shared_files_detail(0), "0 on this device");
        assert_eq!(shared_files_detail(41), "41 on this device");
    }

    #[test]
    fn the_member_count_adds_you_back() {
        assert_eq!(members_detail(1), "2 with you");
        assert_eq!(members_detail(0), "1 with you");
        assert_eq!(members_detail(7), "8 with you");
    }

    #[test]
    fn a_pin_with_no_text_is_an_attachment() {
        assert_eq!(pinned_text(Some("look at this")), "look at this");
        assert_eq!(pinned_text(None), "Attachment");
        assert_eq!(pinned_text(Some("")), "Attachment");
        assert_eq!(pinned_text(Some("  ")), "Attachment");
    }

    #[test]
    fn a_missing_mime_is_not_an_image() {
        assert!(is_image(Some("image/png")));
        assert!(is_image(Some("image/svg+xml")));
        assert!(!is_image(Some("video/mp4")));
        assert!(!is_image(Some("")));
        assert!(!is_image(None));
    }

    #[test]
    fn the_reencrypt_detail_counts_both_ways() {
        assert_eq!(encrypting_detail(0, 912), "0 of 912");
        assert_eq!(encrypting_detail(912, 912), "912 of 912");
    }
}
