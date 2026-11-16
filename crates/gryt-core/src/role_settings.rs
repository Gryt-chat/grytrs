//! The rest of `ServerRoleEditorTab.tsx`'s panel: whether anyone can mention
//! the role, whether an invite may hand it out, when it's given out
//! automatically, the "Create role" button, and the "When somebody joins"
//! defaults under the grid.
//!
//! Editing an existing role commits as you go. Creating one keeps a button,
//! because a role's id is minted from its name and can't change afterwards.

/// `mentionable` is only drawn when the server sent it.
pub fn shows_mention(mentionable: Option<bool>) -> bool {
    mentionable.is_some()
}

pub fn mention_note(name: &str) -> String {
    let who = if name.is_empty() { "this role" } else { name };
    format!(
        "Anyone who can post in a channel can ping @{who} there. When it\u{2019}s off, only people with Mention everyone can, and anyone else\u{2019}s mention goes out as plain text."
    )
}

/// The invite flag and the auto-grant fields are only drawn for a role that
/// isn't built in.
pub fn shows_invite_and_auto(is_system: bool) -> bool {
    !is_system
}

/// The invite note. It has a sentence for a built-in role too, which never
/// shows, because the whole block is hidden for one.
pub fn invite_note(is_system: bool) -> String {
    let tail = if is_system { INVITE_BUILT_IN } else { INVITE_NEVER };
    format!("{INVITE_NOTE} {tail}")
}

/// A number field's value. Blank is none, which means that half of the
/// auto-grant isn't being asked for. `<input type="number">` gives an empty
/// string for anything it can't read, so blank covers that too.
pub fn parse_count(typed: &str) -> Option<i64> {
    let t = typed.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().map(|n| n as i64)
}

/// What the field draws for a value.
pub fn count_text(value: Option<i64>) -> String {
    value.map(|n| n.to_string()).unwrap_or_default()
}

/// The line beside "Create role".
pub fn create_hint(name: &str) -> &'static str {
    if crate::role_order::slugify(name).is_empty() { NAME_FIRST } else { SAVES_AS_YOU_GO }
}

pub fn can_create(name: &str, saving: bool) -> bool {
    !saving && !crate::role_order::slugify(name).is_empty()
}

/// A new role whose id would clash with one that exists. The id is the slug,
/// so "Trial Mod" clashes with an existing `trial-mod`.
pub fn create_refusal(name: &str, existing_ids: &[String]) -> Option<String> {
    let id = crate::role_order::slugify(name);
    existing_ids
        .iter()
        .any(|e| *e == id)
        .then(|| format!("There is already a role called \"{name}\"."))
}

/// Which role a new member starts in, split by how they proved who they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct Defaults {
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub local: String,
}

/// Only claimed when the server said which tiers it takes. No list isn't a
/// no, and guessing would call a live setting dead.
pub fn guests_refused(identity_tiers: Option<&[String]>) -> bool {
    identity_tiers.is_some_and(|tiers| !tiers.iter().any(|t| t == "local"))
}

/// The footnote about guests is only for a server that didn't say. Where
/// it did, the answer replaces the note.
pub fn shows_tier_note(identity_tiers: Option<&[String]>) -> bool {
    identity_tiers.is_none()
}

/// What `server:roles:defaults:set` is sent for one side.
pub fn defaults_payload(account: bool, role_id: &str) -> serde_json::Value {
    if account {
        serde_json::json!({ "accountRoleId": role_id })
    } else {
        serde_json::json!({ "localRoleId": role_id })
    }
}

pub const MENTION_LABEL: &str = "Anyone can mention this role";
pub const INVITE_LABEL: &str = "Can be given out by an invite";
pub const INVITE_NOTE: &str = "Off unless you turn it on, for every role. With it on, an invite can be bound to this role and whoever joins on that link arrives holding it \u{2014} which is only as private as the link is.";
pub const INVITE_BUILT_IN: &str = "Built-in roles cannot be given out this way.";
pub const INVITE_NEVER: &str = "Admin and owner can never be given out this way, and neither can a role that can hand out permissions. Those are given by hand.";
pub const AUTO_TITLE: &str = "Given out automatically";
/// Around the emphasised "and".
pub const AUTO_NOTE_BEFORE: &str = "Leave both blank and this role is only ever handed out by hand. Fill both in and somebody gets it once they have been here that long ";
pub const AUTO_NOTE_AND: &str = "and";
pub const AUTO_NOTE_AFTER: &str = " posted that many messages \u{2014} both, not either, because time on its own is something a patient stranger also has.";
pub const AFTER_DAYS: &str = "After days";
pub const AFTER_MESSAGES: &str = "After messages";
pub const COUNT_PLACEHOLDER: &str = "\u{2014}";
pub const AUTO_PROMOTES: &str = "It only ever promotes. Nobody is moved down for going quiet, and anyone already holding a higher role is left where they are. Checked when somebody joins and after they post, so a role earned while they were away arrives the next time they turn up.";
pub const CREATE: &str = "Create role";
pub const SAVES_AS_YOU_GO: &str = "Everything after this saves as you edit it.";
pub const NAME_FIRST: &str = "Give it a name first.";
pub const JOINS_TITLE: &str = "When somebody joins";
pub const JOINS_NOTE: &str = "Split by how they proved who they are. An account is a durable identity a certificate authority vouched for; a guest is a key generated in the browser, which anybody can throw away and mint again. Only new members are affected \u{2014} changing this never re-sorts the people already here.";
pub const WITH_ACCOUNT: &str = "With an account";
pub const AS_GUEST: &str = "As a guest";
pub const NO_GUESTS: &str = "No guests are allowed on this server, so this is never used.";
pub const TIER_NOTE: &str = "Guests only reach this server at all if it accepts self-signed identities \u{2014} GRYT_IDENTITY_TIERS on the server. Where it does not, the guest default is never used.";

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn mention_only_shows_when_the_server_sent_it() {
        assert!(shows_mention(Some(false)));
        assert!(shows_mention(Some(true)));
        assert!(!shows_mention(None));
    }

    #[test]
    fn the_mention_note_names_the_role() {
        assert!(mention_note("Moderators").contains("ping @Moderators there"));
        assert!(mention_note("").contains("ping @this role there"));
    }

    #[test]
    fn a_built_in_role_has_no_invite_or_auto_grant_block() {
        assert!(shows_invite_and_auto(false));
        assert!(!shows_invite_and_auto(true));
    }

    #[test]
    fn the_invite_note_ends_by_role_kind() {
        assert!(invite_note(false).ends_with(INVITE_NEVER));
        // Never drawn: the block is hidden for a built-in role.
        assert!(invite_note(true).ends_with(INVITE_BUILT_IN));
    }

    #[test]
    fn a_blank_count_is_none() {
        assert_eq!(parse_count(""), None);
        assert_eq!(parse_count("  "), None);
        assert_eq!(parse_count("0"), Some(0));
        assert_eq!(parse_count("14"), Some(14));
        assert_eq!(count_text(None), "");
        assert_eq!(count_text(Some(7)), "7");
    }

    #[test]
    fn creating_needs_a_name_that_makes_an_id() {
        assert_eq!(create_hint(""), NAME_FIRST);
        assert_eq!(create_hint("!!!"), NAME_FIRST);
        assert_eq!(create_hint("Trial Mod"), SAVES_AS_YOU_GO);
        assert!(!can_create("!!!", false));
        assert!(!can_create("Trial Mod", true));
        assert!(can_create("Trial Mod", false));
    }

    #[test]
    fn a_name_whose_id_exists_is_refused() {
        let ids = strings(&["member", "trial-mod"]);
        assert_eq!(
            create_refusal("Trial Mod", &ids).as_deref(),
            Some("There is already a role called \"Trial Mod\".")
        );
        assert_eq!(create_refusal("Helpers", &ids), None);
    }

    #[test]
    fn guests_are_only_refused_when_the_server_said_so() {
        assert!(guests_refused(Some(&strings(&["account"]))));
        assert!(!guests_refused(Some(&strings(&["account", "local"]))));
        // No list is not a no.
        assert!(!guests_refused(None));
    }

    #[test]
    fn the_tier_note_is_only_for_a_server_that_did_not_say() {
        assert!(shows_tier_note(None));
        assert!(!shows_tier_note(Some(&strings(&["account"]))));
    }

    #[test]
    fn a_default_is_set_one_side_at_a_time() {
        assert_eq!(defaults_payload(true, "member")["accountRoleId"], "member");
        assert!(defaults_payload(true, "member").get("localRoleId").is_none());
        assert_eq!(defaults_payload(false, "guest")["localRoleId"], "guest");
    }
}
