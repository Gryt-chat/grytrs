//! `ProfileSettings`: what it says, and the nickname rule.

pub const TITLE: &str = "Profile";
pub const ALL_SERVERS: &str = "All Servers";
pub const APPLIES_TO_ALL: &str = "Changes apply to all servers";
/// Past this many servers the tabs become a select.
pub const SERVERS_BEFORE_DROPDOWN: usize = 5;
pub const NICKNAME: &str = "Nickname";
pub const NICKNAME_PLACEHOLDER: &str = "Enter a nickname";
pub const NICKNAME_MAX: usize = 20;
pub const MAIN_IDENTITY: &str = "This is your main identity. It follows the first server in your sidebar, and servers you join get it. Use Sync to apply it to servers you're already on.";
pub const SYNC: &str = "Sync to all servers";
pub const SYNCING: &str = "Syncing...";
pub const REMOVE_AVATAR: &str = "Remove avatar";
pub const ACTIVITY: &str = "What you are doing";
pub const ACTIVITY_TEXT: &str = "Shown under your name on every server you are on. Leave it empty for nothing.";
pub const ACTIVITY_PLACEHOLDER: &str = "What are you up to?";
/// The server caps at 96 and cuts the rest, so the box stops there.
pub const ACTIVITY_MAX: usize = 96;
pub const COPY_ID: &str = "Copy User ID";
/// `getDeviceId` when nothing can be stored, which is this port.
pub const EPHEMERAL_DEVICE_ID: &str = "device:ephemeral";

/// `avatarHint`.
pub fn avatar_hint(uploading: bool, removing: bool) -> &'static str {
    if uploading {
        "Uploading..."
    } else if removing {
        "Removing..."
    } else {
        "Click to change avatar"
    }
}

/// The line under Nickname on a server's own tab.
pub fn seen_on(server: &str) -> String {
    format!("This is how other people on {server} see you.")
}

/// `handleSave`: trimmed, cut to 20 UTF-16 units the way `substring` cuts,
/// and only when it's something new.
pub fn nickname_to_save(draft: &str, current: &str) -> Option<String> {
    let mut units = 0;
    let cut: String = draft
        .trim()
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= NICKNAME_MAX
        })
        .collect();
    (!cut.is_empty() && cut != current).then_some(cut)
}

/// `ActivityField`'s save: trimmed, and only when it changed.
pub fn activity_to_save(draft: &str, current: &str) -> Option<String> {
    let trimmed = draft.trim();
    (trimmed != current).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nickname_rule() {
        assert_eq!(nickname_to_save("  Sivert  ", "Sivert"), None);
        assert_eq!(nickname_to_save("   ", "Sivert"), None);
        assert_eq!(nickname_to_save("Kari", "Sivert"), Some("Kari".into()));
        assert_eq!(nickname_to_save("abcdefghijklmnopqrstuvwxyz", "x"), Some("abcdefghijklmnopqrst".into()));
        // An emoji is two UTF-16 units, so 10 of them fill the 20.
        let owls = "\u{1f989}".repeat(11);
        assert_eq!(nickname_to_save(&owls, "x").unwrap().chars().count(), 10);
    }

    #[test]
    fn activity_rule() {
        assert_eq!(activity_to_save(" coding ", "coding"), None);
        assert_eq!(activity_to_save("", "coding"), Some(String::new()));
        assert_eq!(avatar_hint(false, true), "Removing...");
    }
}
