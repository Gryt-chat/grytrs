use crate::lang::{Msg, msg};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstServerProfile {
    pub host: String,
    pub nickname: Option<String>,
    pub avatar_file_id: Option<String>,
    pub avatar_video: bool,
    pub avatar_worn: Option<Option<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalProfile {
    pub nickname: String,
    pub worn: Option<String>,
    pub mirrored_avatar: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    pub nickname: Option<String>,
    pub worn: Option<Option<String>>,
    pub avatar: Option<String>,
}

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

pub const CLAIM_TITLE: Msg = msg("Were you here as a guest before?");
pub const CLAIM_MOVE: Msg = msg("You can move that guest to your account. Your account then gets the guest\u{2019}s name, picture, roles and messages on this server. If the guest owns the server, your account will own it instead.");
pub const CLAIM_WARN: Msg = msg("Only say yes if that guest was you. On a shared computer, it might have been someone else. You can\u{2019}t undo this, and the server will know the guest was you.");
pub const CLAIM_LATER_NOTE: Msg = msg("If you say no, the guest and your account stay separate. You can still move it later by right-clicking the server and picking \u{201c}I\u{2019}ve used this server before\u{201d}.");
pub const CLAIM_POSTPONE: Msg = msg("Ask me later");
pub const CLAIM_NO: Msg = msg("No, keep them separate");
pub const CLAIM_YES: Msg = msg("Yes, move it to my account");

pub fn format_last_used(at_ms: i64, now_ms: i64) -> String {
    use crate::lang::{dates::Moment, tr};
    let at = Moment::utc(at_ms);
    at.show(if at.year == Moment::utc(now_ms).year { tr("{day} {month}") } else { tr("{day} {month} {year}") })
}

pub fn claim_description(server: &str, last_used: Option<i64>, now_ms: i64) -> (String, Vec<std::ops::Range<usize>>) {
    match last_used {
        Some(at) => crate::spans!("This device joined {server} as a guest, without an account, last on {date}.", server, date = format_last_used(at, now_ms)),
        None => crate::spans!("This device joined {server} as a guest, without an account.", server),
    }
}

pub fn should_ask_claim(signed_in: bool, visited: bool, decided: bool, postponed: bool) -> bool {
    signed_in && visited && !decided && !postponed
}

pub fn short_date(ms: i64) -> String {
    crate::lang::dates::Moment::utc(ms).show(crate::lang::tr("{month_number}/{day}/{year}"))
}

pub const WORDS_LOCKED_TITLE: Msg = msg("Your private messages are locked");
pub const WORDS_TITLE: Msg = msg("Your 24 words");
pub const WORDS_INTRO: Msg = msg("Gryt made a key for you on this device. Only your devices can open your DMs, not us and not the server. Your other devices get the key when you approve them.");
pub const WORDS_STEP: Msg = msg("One more step: save your 24 words. They\u{2019}re the only way back if you ever lose every device.");
pub const WORDS_SAVE: Msg = msg("Save my 24 words");
pub const WORDS_LATER: Msg = msg("Remind me tomorrow");
pub const WORDS_NOTE: Msg = msg("This is your key, written out. Anyone with these words can read your messages, so keep them somewhere private.");
pub const WORDS_DONE: Msg = msg("I\u{2019}ve saved them");
pub const WORDS_WHERE: Msg = msg("You can find them again any time in Settings, under Your devices.");
pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;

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
        let (text, at) = claim_description("Bokhylla", None, NOV_9_2026);
        assert_eq!((text.as_str(), &text[at[0].clone()]), ("This device joined Bokhylla as a guest, without an account.", "Bokhylla"));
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
    fn remind_me_tomorrow_snoozes_a_day() {
        assert!(should_ask_words(true, true, None, 0));
        assert!(!should_ask_words(true, true, Some(DAY_MS), 10));
        assert!(should_ask_words(true, true, Some(DAY_MS), DAY_MS));
        assert!(!should_ask_words(true, false, None, 0));
    }
}
