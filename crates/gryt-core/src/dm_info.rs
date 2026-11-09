//! `DmInfoPanel.tsx`: the two panels beside an open conversation, and the
//! copy and counting they share.
//!
//! Board D1 is a person — their card as one row, the options bare under it,
//! then what the conversation holds. Board 3 is a group — its face and name,
//! who is in it, then the same files section.
//!
//! Both read the files out of this device's own archive rather than asking
//! the server for a list, which is why the count says so and why a device
//! with no archive reads as holding nothing rather than as an error.

/// `THUMBS`: how many of the newest files get a thumbnail. The rest are
/// counted and not drawn.
pub const THUMBS: usize = 6;

/// `list.slice(0, 5)`: a long pin list is a list, not a panel section.
pub const PINNED_SHOWN: usize = 5;

/// The status label and the game, with the separator only where both are
/// there. `.filter(Boolean)` is what stops a trailing " · " on somebody who
/// is online and playing nothing.
pub fn where_line(status_label: Option<&str>, activity: Option<&str>) -> String {
    [status_label, activity]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// "N on this device", not "N shared": the count is what the archive here
/// holds, and another device of the same account holds its own.
pub fn shared_files_detail(count: usize) -> String {
    format!("{count} on this device")
}

pub const NO_FILES: &str = "Nothing shared that this device has.";

/// "N with you". `members` is everybody but you, so the panel adds you back
/// rather than the server counting you twice.
pub fn members_detail(members: usize) -> String {
    format!("{} with you", members + 1)
}

/// A pin with no text is an attachment, and the button has to say something.
pub fn pinned_text(text: Option<&str>) -> &str {
    match text {
        Some(t) if !t.trim().is_empty() => t,
        _ => "Attachment",
    }
}

/// A missing mime is not an image. `(f.key.mime ?? "").startsWith("image/")`
/// there, and a sealed attachment written by an older client has none.
pub fn is_image(mime: Option<&str>) -> bool {
    mime.is_some_and(|m| m.starts_with("image/"))
}

pub fn encrypting_detail(done: usize, total: usize) -> String {
    format!("{done} of {total}")
}

pub const SEARCH_LABEL: &str = "Search in this chat";
pub const IMPORT_LABEL: &str = "Import from Discord";
pub const ENCRYPTING_LABEL: &str = "Encrypting older messages";
pub const HIDE_LABEL: &str = "Hide conversation";
pub const FULL_CARD_LABEL: &str = "Full card";
pub const SHOW_LESS_LABEL: &str = "Show less";

pub const GROUP_NOTE: &str = "Anybody here can rename it or add people.";
pub const EDIT_GROUP_LABEL: &str = "Edit group";
pub const ADD_LABEL: &str = "Add someone";
pub const LEAVE_LABEL: &str = "Leave group";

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
    fn the_file_count_says_which_device_it_counted() {
        assert_eq!(shared_files_detail(0), "0 on this device");
        assert_eq!(shared_files_detail(41), "41 on this device");
    }

    #[test]
    fn the_member_count_adds_you_back() {
        // `members` is everybody but you, so a 1:1 group of two reads as two.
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
