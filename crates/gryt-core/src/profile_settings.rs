use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;

pub const TITLE: Msg = msg("Profile");
pub const ALL_SERVERS: Msg = msg("All Servers");
pub const APPLIES_TO_ALL: Msg = msg("Changes apply to all servers");
pub const SERVERS_BEFORE_DROPDOWN: usize = 5;
pub const NICKNAME: Msg = msg("Nickname");
pub const NICKNAME_PLACEHOLDER: Msg = msg("Enter a nickname");
pub const NICKNAME_MAX: usize = 20;
pub const MAIN_IDENTITY: Msg = msg("This is your main identity. It follows the first server in your sidebar, and servers you join get it. Use Sync to apply it to servers you're already on.");
pub const SYNC: Msg = msg("Sync to all servers");
pub const USE_EVERYWHERE: Msg = msg("Use this avatar everywhere");
pub const COPYING: &str = "Copying...";
pub const NAME_STAYS: Msg = msg("Your name on each server stays as it is.");
pub const NOTHING_TO_COPY: Msg = msg("Nothing to copy: this server has no avatar of its own yet.");
pub const WHICH_SERVER: Msg = msg("Which server");

pub fn copy_failed(why: &str) -> String {
    trf!("Could not copy that avatar: {why}", why)
}
pub const SYNCING: &str = "Syncing...";
pub const REMOVE_AVATAR: Msg = msg("Remove avatar");
pub const ACTIVITY: Msg = msg("What you are doing");
pub const ACTIVITY_TEXT: Msg = msg("Shown under your name on every server you are on. Leave it empty for nothing.");
pub const ACTIVITY_PLACEHOLDER: Msg = msg("What are you up to?");
pub const ACTIVITY_MAX: usize = 96;
pub const COPY_ID: Msg = msg("Copy User ID");
pub const COPY_USER_ID: Msg = msg("Copy User ID");
pub const COPIED_TIP: Msg = msg("Copied!");
pub const EPHEMERAL_DEVICE_ID: &str = "device:ephemeral";

pub fn avatar_hint(uploading: bool, removing: bool) -> &'static str {
    if uploading {
        "Uploading..."
    } else if removing {
        "Removing..."
    } else {
        tr("Click to change avatar")
    }
}

pub const DEFAULT_AVATAR_MAX: u64 = 5 * 1024 * 1024;

pub fn avatar_max_bytes(limits: &[Option<f64>]) -> u64 {
    limits
        .iter()
        .flatten()
        .filter(|v| v.is_finite() && **v > 0.0)
        .fold(DEFAULT_AVATAR_MAX as f64, |min, v| min.min(*v)) as u64
}

pub const MAX_AVATAR_FILE: u64 = 25 * 1024 * 1024;
pub const AVATAR_TOO_LARGE: Msg = msg("Avatar file too large (max 25MB).");
pub const NOT_AN_AVATAR: Msg = msg("That isn't a picture or video Gryt can use.");
pub const VIDEO_NEEDS_A_SERVER: Msg = msg("A video avatar lives on a server, so connect to one first.");
pub const VIDEO_UPLOADED: Msg = msg("Your video is uploaded. It shows on your card once the server has converted it.");
pub const NOWHERE_TO_COPY: Msg = msg("That server is the only one you're on, so there's nowhere to copy it to.");

pub fn no_video_taken(hosts: usize) -> &'static str {
    if hosts == 1 {
        tr("This server doesn't take video avatars. Pick a picture instead.")
    } else {
        tr("None of these servers take video avatars. Pick a picture instead.")
    }
}

pub fn video_goes_to(takes: usize, of: usize) -> String {
    trf!("Your video goes to the {some} of {total} servers that take one. The others keep your current avatar.", some = takes, total = of)
}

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

pub fn may_upload_picture(catalogue: &[String], permissions: Option<&[String]>) -> bool {
    if !catalogue.is_empty() && !catalogue.iter().any(|p| p == "upload_avatar_image") {
        return true;
    }
    permissions.is_none_or(|list| list.iter().any(|p| p == "upload_avatar_image"))
}

pub fn upload_error(body: &[u8], status: u16) -> String {
    let raw = String::from_utf8_lossy(body);
    let data: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
    ["message", "error"]
        .iter()
        .find_map(|k| data.get(k).and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()).map(crate::lang::server))
        .unwrap_or_else(|| if raw.trim().is_empty() { format!("HTTP {status}") } else { raw.trim().to_string() })
}

pub fn no_picture_allowed(hosts: usize) -> &'static str {
    if hosts == 1 {
        tr("This server does not let you upload a picture. Designing an owl still works.")
    } else {
        tr("None of these servers let you upload a picture. Designing an owl still works.")
    }
}

pub const AVATAR_UPDATED: Msg = msg("Avatar updated");
pub const AVATAR_PROCESSING: Msg = msg("Your avatar has been uploaded. It's being processed by the server \u{2014} once done, your avatar will be animated.");
pub const AVATAR_REMOVED: Msg = msg("Avatar removed");
pub const REMOVE_FAILED: Msg = msg("Your avatar couldn't be removed. Try again in a moment.");

pub fn upload_failed(failed: usize, of: usize) -> String {
    if of == 1 {
        tr("Your avatar didn't upload. Try again in a moment.").into()
    } else {
        trf!("Your avatar didn't upload to {failed} of your {total} servers. Try again in a moment.", failed, total = of)
    }
}

pub const REMOVED_FOR_LATER: Msg = msg("Avatar removed. Your servers catch up next time you connect.");
pub const REMOVE_TITLE: Msg = msg("Remove avatar?");
pub const REMOVE: Msg = msg("Remove");
pub const PLAYING_TEXT: Msg = msg("Two ways to show it: games that report it themselves, and programs you add by hand.");
pub const BEST_SIZE: Msg = msg("Best at 256 \u{d7} 256 px or bigger.");

pub fn remove_description(server: Option<&str>) -> String {
    server.map_or_else(|| tr("Your avatar will be removed. This action cannot be undone.").into(), |server| trf!("Your avatar will be removed from {server}. This action cannot be undone.", server))
}

pub fn synced(n: usize) -> String {
    trn!(n, "Profile synced to {count} server", "Profile synced to {count} servers")
}

pub fn sync_failed(picture: bool, failed: usize, of: usize) -> String {
    if picture {
        trn!(of, "Synced, but avatar failed on {failed}/{count} server", "Synced, but avatar failed on {failed}/{count} servers", failed)
    } else {
        trn!(of, "Synced, but the avatar could not be cleared on {failed}/{count} server", "Synced, but the avatar could not be cleared on {failed}/{count} servers", failed)
    }
}

pub fn removed_with_failures(failed: usize, of: usize) -> String {
    trf!("Avatar removed, but {failed} of your {total} servers still show the old one.", failed, total = of)
}

pub fn seen_on(server: &str) -> String {
    trf!("This is how other people on {server} see you.", server)
}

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
