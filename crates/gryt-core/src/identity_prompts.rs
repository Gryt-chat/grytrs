//! `MainIdentity` with `lib/mainIdentity.ts`, and the copy and choices in
//! `identityClaimPrompt`, `keyResetDialog` and `saveWordsDialog`.

use std::collections::HashSet;

/* ── MainIdentity ───────────────────────────────────────────────────── */

/// The first server in the sidebar's profile of you.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstServerProfile {
    pub host: String,
    pub nickname: Option<String>,
    pub avatar_file_id: Option<String>,
    pub avatar_video: bool,
    /// `undefined` there means the server didn't say, which changes nothing.
    pub avatar_worn: Option<Option<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalProfile {
    pub nickname: String,
    pub worn: Option<String>,
    /// `host:fileId` of the picture last copied in.
    pub mirrored_avatar: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    pub nickname: Option<String>,
    pub worn: Option<Option<String>>,
    pub avatar: Option<String>,
}

/// `mainIdentityChanges`: what this device has to change to match the first
/// server. A video avatar isn't copied in.
pub fn main_identity_changes(first: Option<&FirstServerProfile>, local: &LocalProfile) -> Changes {
    let Some(first) = first else { return Changes::default() };
    let mut out = Changes::default();
    if let Some(n) = first.nickname.as_deref().filter(|n| !n.is_empty() && *n != local.nickname) {
        out.nickname = Some(n.to_string());
    }
    if let Some(worn) = &first.avatar_worn {
        if *worn != local.worn {
            out.worn = Some(worn.clone());
        }
    }
    let key = first
        .avatar_file_id
        .as_deref()
        .filter(|id| !id.is_empty() && !first.avatar_video)
        .map(|id| format!("{}:{id}", first.host));
    if key.is_some() && key != local.mirrored_avatar {
        out.avatar = key;
    }
    out
}

/* ── identityClaimPrompt ────────────────────────────────────────────── */

pub const CLAIM_TITLE: &str = "Were you here as a guest before?";
pub const CLAIM_MOVE: &str = "You can move that guest to your account. Your account then gets the guest\u{2019}s name, picture, roles and messages on this server. If the guest owns the server, your account will own it instead.";
pub const CLAIM_WARN: &str = "Only say yes if that guest was you. On a shared computer, it might have been someone else. You can\u{2019}t undo this, and the server will know the guest was you.";
pub const CLAIM_LATER_NOTE: &str = "If you say no, the guest and your account stay separate. You can still move it later by right-clicking the server and picking \u{201c}I\u{2019}ve used this server before\u{201d}.";
pub const CLAIM_POSTPONE: &str = "Ask me later";
pub const CLAIM_NO: &str = "No, keep them separate";
pub const CLAIM_YES: &str = "Yes, move it to my account";

const MONTHS_LONG: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
    "November", "December",
];

/// `formatLastUsed`: en-GB, with the year only when it isn't this one.
pub fn format_last_used(at_ms: i64, now_ms: i64) -> String {
    let (y, m, d) = crate::discord_import::ymd(at_ms);
    let (now_y, ..) = crate::discord_import::ymd(now_ms);
    if y == now_y {
        format!("{d} {}", MONTHS_LONG[m - 1])
    } else {
        format!("{d} {} {y}", MONTHS_LONG[m - 1])
    }
}

/// The description: before the server's name, the name, and what follows.
pub fn claim_description(server: &str, last_used: Option<i64>, now_ms: i64) -> (String, String, String) {
    let tail = match last_used {
        Some(at) => format!(" as a guest, without an account, last on {}.", format_last_used(at, now_ms)),
        None => " as a guest, without an account.".into(),
    };
    ("This device joined ".into(), server.to_string(), tail)
}

/// Whether to ask: signed in, been a guest here, no answer stored, and not
/// waved off this session.
pub fn should_ask_claim(signed_in: bool, visited: bool, decided: bool, postponed: bool) -> bool {
    signed_in && visited && !decided && !postponed
}

/* ── keyResetDialog ─────────────────────────────────────────────────── */

pub const RESET_TITLE: &str = "Someone asked to reset your key";
pub const RESET_STOP: &str = "It wasn\u{2019}t me, stop it";
pub const RESET_ME: &str = "It was me";
pub const RESET_STOPPED: &str = "Stopped. Your key stays as it is.";
pub const RESET_FAILED: &str = "That didn't go through. Try again in a moment.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyReset {
    pub host: String,
    pub at: i64,
    pub holds_current_key: bool,
}

/// `toLocaleDateString()`, in en-US's numeric form.
pub fn short_date(ms: i64) -> String {
    let (y, m, d) = crate::discord_import::ymd(ms);
    format!("{m}/{d}/{y}")
}

pub fn reset_body(host: &str, at: i64) -> String {
    format!(
        "On {host}, a device asked to replace your key. It takes over on {} unless you stop it. If it wasn\u{2019}t you, stop it and change your password.",
        short_date(at)
    )
}

pub fn seen_key(r: &KeyReset) -> String {
    format!("{}:{}", r.host, r.at)
}

/// The reset to ask about: this device holds the key, no handover ask from
/// one of your devices covers it, and it hasn't been closed already.
pub fn pending<'a>(resets: &'a [KeyReset], asking: &HashSet<String>, seen: &HashSet<String>) -> Option<&'a KeyReset> {
    resets
        .iter()
        .find(|r| r.holds_current_key && !asking.contains(&r.host) && !seen.contains(&seen_key(r)))
}

/* ── saveWordsDialog ────────────────────────────────────────────────── */

pub const WORDS_LOCKED_TITLE: &str = "Your private messages are locked";
pub const WORDS_TITLE: &str = "Your 24 words";
pub const WORDS_INTRO: &str = "Gryt made a key for you on this device. Only your devices can open your DMs, not us and not the server. Your other devices get the key when you approve them.";
pub const WORDS_STEP: &str = "One more step: save your 24 words. They\u{2019}re the only way back if you ever lose every device.";
pub const WORDS_SAVE: &str = "Save my 24 words";
pub const WORDS_LATER: &str = "Remind me tomorrow";
pub const WORDS_NOTE: &str = "This is your key, written out. Anyone with these words can read your messages, so keep them somewhere private.";
pub const WORDS_DONE: &str = "I\u{2019}ve saved them";
pub const WORDS_WHERE: &str = "You can find them again any time in Settings, under Your devices.";
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Whether to open: signed in, the words still need saving, and no snooze
/// still running.
pub fn should_ask_words(signed_in: bool, need_saving: bool, remind_after: Option<i64>, now_ms: i64) -> bool {
    signed_in && need_saving && remind_after.is_none_or(|at| at <= now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOV_9_2026: i64 = 1_794_233_100_000;

    fn first() -> FirstServerProfile {
        FirstServerProfile { host: "a".into(), nickname: Some("Kari".into()), ..Default::default() }
    }

    #[test]
    fn the_first_server_wins_the_name() {
        let local = LocalProfile { nickname: "Sivert".into(), ..Default::default() };
        assert_eq!(main_identity_changes(Some(&first()), &local).nickname.as_deref(), Some("Kari"));
        let same = LocalProfile { nickname: "Kari".into(), ..Default::default() };
        assert_eq!(main_identity_changes(Some(&first()), &same), Changes::default());
        assert_eq!(main_identity_changes(None, &local), Changes::default());
    }

    #[test]
    fn worn_changes_only_when_the_server_says() {
        let local = LocalProfile { nickname: "Kari".into(), worn: Some("frame".into()), ..Default::default() };
        assert_eq!(main_identity_changes(Some(&first()), &local).worn, None);
        let cleared = FirstServerProfile { avatar_worn: Some(None), ..first() };
        assert_eq!(main_identity_changes(Some(&cleared), &local).worn, Some(None));
    }

    #[test]
    fn a_still_avatar_is_copied_once_and_a_video_never() {
        let local = LocalProfile { nickname: "Kari".into(), ..Default::default() };
        let pic = FirstServerProfile { avatar_file_id: Some("f1".into()), ..first() };
        assert_eq!(main_identity_changes(Some(&pic), &local).avatar.as_deref(), Some("a:f1"));
        let copied = LocalProfile { mirrored_avatar: Some("a:f1".into()), ..local.clone() };
        assert_eq!(main_identity_changes(Some(&pic), &copied).avatar, None);
        let video = FirstServerProfile { avatar_video: true, ..pic };
        assert_eq!(main_identity_changes(Some(&video), &local).avatar, None);
    }

    #[test]
    fn last_used_drops_the_year_when_it_is_this_one() {
        assert_eq!(format_last_used(NOV_9_2026, NOV_9_2026), "9 November");
        assert_eq!(format_last_used(NOV_9_2026 - 365 * DAY_MS, NOV_9_2026), "9 November 2025");
        let (a, b, c) = claim_description("Bokhylla", None, NOV_9_2026);
        assert_eq!(format!("{a}{b}{c}"), "This device joined Bokhylla as a guest, without an account.");
    }

    #[test]
    fn the_claim_is_asked_once_per_launch() {
        assert!(should_ask_claim(true, true, false, false));
        assert!(!should_ask_claim(false, true, false, false));
        assert!(!should_ask_claim(true, false, false, false));
        assert!(!should_ask_claim(true, true, true, false));
        assert!(!should_ask_claim(true, true, false, true));
    }

    #[test]
    fn a_reset_is_asked_on_the_device_holding_the_key_unless_covered() {
        let r = |host: &str, holds| KeyReset { host: host.into(), at: NOV_9_2026, holds_current_key: holds };
        let resets = [r("a", false), r("b", true), r("c", true)];
        let none = HashSet::new();
        assert_eq!(pending(&resets, &none, &none).unwrap().host, "b");
        let asking: HashSet<String> = ["b".to_string()].into();
        assert_eq!(pending(&resets, &asking, &none).unwrap().host, "c");
        let seen: HashSet<String> = [seen_key(&resets[2])].into();
        assert!(pending(&resets, &asking, &seen).is_none());
        assert!(reset_body("b", NOV_9_2026).contains("takes over on 11/9/2026"));
    }

    #[test]
    fn remind_me_tomorrow_snoozes_a_day() {
        assert!(should_ask_words(true, true, None, 0));
        assert!(!should_ask_words(true, true, Some(DAY_MS), 10));
        assert!(should_ask_words(true, true, Some(DAY_MS), DAY_MS));
        assert!(!should_ask_words(true, false, None, 0));
    }
}
