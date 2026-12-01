#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Member {
    pub server_user_id: String,
    pub nickname: String,
}

pub const MAX_SHOWN: usize = 12;

pub fn filter<'a>(members: &'a [Member], query: &str) -> Vec<&'a Member> {
    if query.is_empty() {
        return members.iter().take(MAX_SHOWN).collect();
    }
    let q = query.to_lowercase();
    members
        .iter()
        .filter(|m| {
            m.nickname.to_lowercase().contains(&q) || m.server_user_id.to_lowercase().contains(&q)
        })
        .take(MAX_SHOWN)
        .collect()
}

pub fn display_value<'a>(value: &'a str, members: &'a [Member]) -> &'a str {
    members
        .iter()
        .find(|m| m.server_user_id == value)
        .map(|m| m.nickname.as_str())
        .unwrap_or(value)
}

pub fn holds_server_user_id(value: &str, members: &[Member]) -> bool {
    members.iter().any(|m| m.server_user_id == value.trim())
}

pub fn refusal(connected: bool, token: &str, target: &str, new_id: &str, members: &[Member]) -> Option<&'static str> {
    if !connected {
        return Some(crate::moderation::NOT_CONNECTED);
    }
    if token.is_empty() {
        return Some(crate::moderation::JOIN_FIRST);
    }
    if target.is_empty() {
        return Some(SELECT_USER);
    }
    if new_id.trim().is_empty() {
        return Some(ENTER_NEW_ID);
    }
    if holds_server_user_id(new_id, members) {
        return Some(SERVER_ID);
    }
    None
}

pub fn can_submit(submitting: bool, target: &str, new_id: &str) -> bool {
    !submitting && !target.is_empty() && !new_id.trim().is_empty()
}

pub fn button_label(submitting: bool) -> &'static str {
    if submitting { REPLACING } else { REPLACE }
}

pub const SUBMIT_TIMEOUT_MS: i64 = 10_000;

pub fn still_submitting(since_ms: Option<i64>, now_ms: i64) -> bool {
    since_ms.is_some_and(|since| now_ms - since < SUBMIT_TIMEOUT_MS)
}

pub fn success_toast(target: &str, owner_updated: bool) -> String {
    format!(
        "Replaced identity for {target}.{}",
        if owner_updated { " Server ownership was transferred." } else { "" }
    )
}

pub const CONFIRM_BEFORE: &str = "This will permanently re-bind ";
pub const CONFIRM_AFTER: &str = "\u{2019}s server identity to a new Keycloak account. The old account will lose access and any active sessions will be revoked.";

pub fn confirm_name<'a>(target: &'a str, members: &'a [Member]) -> &'a str {
    display_value(target, members)
}

pub const INTRO: &str = "Re-map a user\u{2019}s Keycloak identity (gryt_user_id) while keeping their server user ID, messages, roles, and all other data intact. This is useful when a user re-registers and gets a new Keycloak account.";
pub const OLD_USER: &str = "Old user (current member)";
pub const OLD_PLACEHOLDER: &str = "Search by name or ID\u{2026}";
pub const NEW_ID: &str = "New Gryt User ID";
pub const NEW_PLACEHOLDER: &str = "Paste ID or search for a member\u{2026}";
pub const NEW_HINT: &str =
    "The Keycloak subject ID from the new account, or select an existing member.";
pub const REPLACE: &str = "Replace identity";
pub const REPLACING: &str = "Replacing\u{2026}";
pub const CONFIRM_TITLE: &str = "Replace user identity?";
pub const MENU_ITEM: &str = "Replace with another account";

pub fn dialog_title(nickname: &str) -> String {
    format!("Replace {nickname}\u{2019}s account")
}
pub const CONFIRM_LABEL: &str = "Confirm replace";
pub const SELECT_USER: &str = "Select a user to replace.";
pub const ENTER_NEW_ID: &str = "Enter the new Gryt User ID.";
pub const SERVER_ID: &str = "That\u{2019}s a member\u{2019}s server ID, not a Gryt User ID. Paste the ID from the new account.";
pub const UNKNOWN_JOINED: &str = "Unknown";

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, name: &str) -> Member {
        Member { server_user_id: id.into(), nickname: name.into() }
    }

    fn names(list: &[&Member]) -> Vec<String> {
        list.iter().map(|m| m.nickname.clone()).collect()
    }

    #[test]
    fn nothing_typed_shows_the_first_twelve() {
        let many: Vec<Member> = (0..20).map(|i| m(&format!("u{i}"), &format!("n{i}"))).collect();
        assert_eq!(filter(&many, "").len(), MAX_SHOWN);
        assert_eq!(filter(&many, "")[0].nickname, "n0");
    }

    #[test]
    fn a_query_matches_name_or_id_ignoring_case() {
        let list = vec![m("u-kari", "Kari"), m("u-jonas", "Jonas"), m("abc-KAR", "Sivert")];
        assert_eq!(names(&filter(&list, "kar")), vec!["Kari", "Sivert"]);
        assert_eq!(names(&filter(&list, "JONAS")), vec!["Jonas"]);
        assert!(filter(&list, "zzz").is_empty());
    }

    #[test]
    fn a_query_still_stops_at_twelve() {
        let many: Vec<Member> = (0..20).map(|i| m(&format!("u{i}"), "Kari")).collect();
        assert_eq!(filter(&many, "kari").len(), MAX_SHOWN);
    }

    #[test]
    fn a_picked_member_shows_by_name() {
        let list = vec![m("u-kari", "Kari")];
        assert_eq!(display_value("u-kari", &list), "Kari");
        assert_eq!(display_value("kc-1234", &list), "kc-1234");
        assert_eq!(display_value("", &list), "");
    }

    #[test]
    fn picking_in_the_new_id_field_puts_a_server_user_id_there() {
        let list = vec![m("u-kari", "Kari")];
        assert!(holds_server_user_id("u-kari", &list));
        assert!(holds_server_user_id("  u-kari ", &list));
        assert!(!holds_server_user_id("9f2c1e44-0b7d-4f1a-a2d3-5c6b7e8f9a01", &list));
    }

    #[test]
    fn the_guard_checks_in_order() {
        let list = vec![m("u-kari", "Kari")];
        assert_eq!(refusal(false, "t", "u", "n", &list), Some(crate::moderation::NOT_CONNECTED));
        assert_eq!(refusal(true, "", "u", "n", &list), Some(crate::moderation::JOIN_FIRST));
        assert_eq!(refusal(true, "t", "", "n", &list), Some(SELECT_USER));
        assert_eq!(refusal(true, "t", "u", "   ", &list), Some(ENTER_NEW_ID));
        assert_eq!(refusal(true, "t", "u", " u-kari", &list), Some(SERVER_ID));
        assert_eq!(refusal(true, "t", "u", "n", &list), None);
    }

    #[test]
    fn the_button_needs_both_fields_and_no_replace_out() {
        assert!(can_submit(false, "u", "n"));
        assert!(!can_submit(true, "u", "n"));
        assert!(!can_submit(false, "", "n"));
        assert!(!can_submit(false, "u", "  "));
        assert_eq!(button_label(true), REPLACING);
        assert_eq!(button_label(false), REPLACE);
    }

    #[test]
    fn replacing_gives_up_after_ten_seconds() {
        assert!(still_submitting(Some(0), 9_999));
        assert!(!still_submitting(Some(0), 10_000));
        assert!(!still_submitting(None, 0));
    }

    #[test]
    fn the_toast_says_when_ownership_moved() {
        assert_eq!(success_toast("u-kari", false), "Replaced identity for u-kari.");
        assert_eq!(
            success_toast("u-kari", true),
            "Replaced identity for u-kari. Server ownership was transferred."
        );
    }

    #[test]
    fn the_confirmation_names_the_member_when_it_can() {
        let list = vec![m("u-kari", "Kari")];
        assert_eq!(confirm_name("u-kari", &list), "Kari");
        assert_eq!(confirm_name("u-gone", &list), "u-gone");
    }
}
