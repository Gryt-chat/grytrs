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
pub const USE_EVERYWHERE: &str = "Use this avatar everywhere";
pub const COPYING: &str = "Copying...";
pub const NAME_STAYS: &str = "Your name on each server stays as it is.";
pub const NOTHING_TO_COPY: &str = "Nothing to copy: this server has no avatar of its own yet.";
pub const WHICH_SERVER: &str = "Which server";

pub fn copy_failed(why: &str) -> String {
    format!("Could not copy that avatar: {why}")
}
pub const SYNCING: &str = "Syncing...";
pub const REMOVE_AVATAR: &str = "Remove avatar";
pub const ACTIVITY: &str = "What you are doing";
pub const ACTIVITY_TEXT: &str = "Shown under your name on every server you are on. Leave it empty for nothing.";
pub const ACTIVITY_PLACEHOLDER: &str = "What are you up to?";
/// The server caps at 96 and cuts the rest, so the box stops there.
pub const ACTIVITY_MAX: usize = 96;
pub const COPY_ID: &str = "Copy User ID";
/// `getDeviceId` when nothing can be stored, which is this port.
pub const COPY_USER_ID: &str = "Copy User ID";
pub const COPIED_TIP: &str = "Copied!";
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

/// `getAvatarMaxBytes`: the smallest limit the servers state, under 5 MB.
pub const DEFAULT_AVATAR_MAX: u64 = 5 * 1024 * 1024;

pub fn avatar_max_bytes(limits: &[Option<f64>]) -> u64 {
    limits
        .iter()
        .flatten()
        .filter(|v| v.is_finite() && **v > 0.0)
        .fold(DEFAULT_AVATAR_MAX as f64, |min, v| min.min(*v)) as u64
}

/// `processAndUpload` turns away anything bigger, picture or video.
pub const MAX_AVATAR_FILE: u64 = 25 * 1024 * 1024;
pub const AVATAR_TOO_LARGE: &str = "Avatar file too large (max 25MB).";
pub const NOT_AN_AVATAR: &str = "That isn't a picture or video Gryt can use.";
pub const VIDEO_NEEDS_A_SERVER: &str = "A video avatar lives on a server, so connect to one first.";
pub const VIDEO_UPLOADED: &str = "Your video is uploaded. It shows on your card once the server has converted it.";
pub const NOWHERE_TO_COPY: &str = "That server is the only one you're on, so there's nowhere to copy it to.";

pub fn no_video_taken(hosts: usize) -> &'static str {
    if hosts == 1 {
        "This server doesn't take video avatars. Pick a picture instead."
    } else {
        "None of these servers take video avatars. Pick a picture instead."
    }
}

pub fn video_goes_to(takes: usize, of: usize) -> String {
    format!("Your video goes to the {takes} of {of} servers that take one. The others keep your current avatar.")
}

/// `VIDEO_AVATAR_TYPES`, told apart by their first bytes: WebM's EBML header, or an ISO `ftyp` box.
pub fn video_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return Some("video/webm");
    }
    match bytes.get(4..12)? {
        [b'f', b't', b'y', b'p', b'q', b't', b' ', b' '] => Some("video/quicktime"),
        [b'f', b't', b'y', b'p', ..] => Some("video/mp4"),
        _ => None,
    }
}

/// `mayUploadPicture`. The catalogue tells an old server from a withheld permission.
pub fn may_upload_picture(catalogue: &[String], permissions: Option<&[String]>) -> bool {
    if !catalogue.is_empty() && !catalogue.iter().any(|p| p == "upload_avatar_image") {
        return true;
    }
    permissions.is_none_or(|list| list.iter().any(|p| p == "upload_avatar_image"))
}

/// `uploadError`: the server's message, then its error, then the body, then the status.
pub fn upload_error(body: &[u8], status: u16) -> String {
    let raw = String::from_utf8_lossy(body);
    let data: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    ["message", "error"]
        .iter()
        .find_map(|k| data.get(k).and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string))
        .unwrap_or_else(|| if raw.trim().is_empty() { format!("HTTP {status}") } else { raw.trim().to_string() })
}

pub fn no_picture_allowed(hosts: usize) -> &'static str {
    if hosts == 1 {
        "This server does not let you upload a picture. Designing an owl still works."
    } else {
        "None of these servers let you upload a picture. Designing an owl still works."
    }
}

pub const AVATAR_UPDATED: &str = "Avatar updated";
pub const AVATAR_PROCESSING: &str = "Your avatar has been uploaded. It's being processed by the server \u{2014} once done, your avatar will be animated.";
pub const AVATAR_REMOVED: &str = "Avatar removed";
pub const REMOVE_FAILED: &str = "Your avatar couldn't be removed. Try again in a moment.";

pub fn upload_failed(failed: usize, of: usize) -> String {
    if of == 1 {
        "Your avatar didn't upload. Try again in a moment.".into()
    } else {
        format!("Your avatar didn't upload to {failed} of your {of} servers. Try again in a moment.")
    }
}

pub const REMOVED_FOR_LATER: &str = "Avatar removed. Your servers catch up next time you connect.";
pub const REMOVE_TITLE: &str = "Remove avatar?";
pub const REMOVE: &str = "Remove";
pub const PLAYING_TEXT: &str = "Two ways to show it: games that report it themselves, and programs you add by hand.";
/// `bestSize(AVATAR_SHAPE)`, the avatar's tooltip.
pub const BEST_SIZE: &str = "Best at 256 \u{d7} 256 px or bigger.";

/// The confirm's line: from the server on its own tab, from nowhere in particular on All Servers.
pub fn remove_description(server: Option<&str>) -> String {
    format!("Your avatar will be removed{}. This action cannot be undone.", server.map(|s| format!(" from {s}")).unwrap_or_default())
}

fn servers(n: usize) -> &'static str {
    if n > 1 { "servers" } else { "server" }
}

pub fn synced(n: usize) -> String {
    format!("Profile synced to {n} {}", servers(n))
}

/// Sync's toast when some servers didn't take the picture, or didn't drop it.
pub fn sync_failed(picture: bool, failed: usize, of: usize) -> String {
    if picture {
        format!("Synced, but avatar failed on {failed}/{of} {}", servers(of))
    } else {
        format!("Synced, but the avatar could not be cleared on {failed}/{of} {}", servers(of))
    }
}

pub fn removed_with_failures(failed: usize, of: usize) -> String {
    format!("Avatar removed, but {failed} of your {of} servers still show the old one.")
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
    fn a_video_is_known_by_its_first_bytes() {
        assert_eq!(video_mime(b"\0\0\0\x20ftypisom\0\0"), Some("video/mp4"));
        assert_eq!(video_mime(b"\0\0\0\x14ftypqt  \0\0"), Some("video/quicktime"));
        assert_eq!(video_mime(&[0x1a, 0x45, 0xdf, 0xa3, 1]), Some("video/webm"));
        assert_eq!(video_mime(b"\x89PNG\r\n\x1a\n\0\0\0\0"), None);
        assert_eq!(video_mime(b"ftyp"), None);
    }

    #[test]
    fn the_avatar_limit_is_the_smallest_a_server_states() {
        assert_eq!(avatar_max_bytes(&[]), DEFAULT_AVATAR_MAX);
        assert_eq!(avatar_max_bytes(&[None, Some(2_000_000.0), Some(9e9), Some(0.0), Some(f64::NAN)]), 2_000_000);
    }

    #[test]
    fn a_picture_is_allowed_unless_the_permission_is_known_and_withheld() {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(may_upload_picture(&[], None));
        assert!(may_upload_picture(&v(&["send_messages"]), Some(&[])));
        assert!(!may_upload_picture(&v(&["upload_avatar_image"]), Some(&[])));
        assert!(may_upload_picture(&v(&["upload_avatar_image"]), Some(&v(&["upload_avatar_image"]))));
    }

    #[test]
    fn an_upload_error_takes_the_servers_words_first() {
        assert_eq!(upload_error(br#"{"message":"Too big","error":"x"}"#, 413), "Too big");
        assert_eq!(upload_error(br#"{"error":"bad_type"}"#, 400), "bad_type");
        assert_eq!(upload_error(b"nope", 500), "nope");
        assert_eq!(upload_error(b"", 502), "HTTP 502");
    }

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
    fn sync_and_remove_lines() {
        assert_eq!(synced(1), "Profile synced to 1 server");
        assert_eq!(synced(3), "Profile synced to 3 servers");
        assert_eq!(sync_failed(true, 1, 2), "Synced, but avatar failed on 1/2 servers");
        assert_eq!(sync_failed(false, 1, 1), "Synced, but the avatar could not be cleared on 1/1 server");
        assert_eq!(remove_description(Some("Bokhylla")), "Your avatar will be removed from Bokhylla. This action cannot be undone.");
        assert_eq!(remove_description(None), "Your avatar will be removed. This action cannot be undone.");
    }

    #[test]
    fn activity_rule() {
        assert_eq!(activity_to_save(" coding ", "coding"), None);
        assert_eq!(activity_to_save("", "coding"), Some(String::new()));
        assert_eq!(avatar_hint(false, true), "Removing...");
    }
}
