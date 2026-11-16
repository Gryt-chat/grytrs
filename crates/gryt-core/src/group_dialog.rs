//! `GroupDialog.tsx`: a group's settings, and the picture-and-name fields
//! the new-message dialog shares with it.
//!
//! There is no owner. Anybody in a group can rename it, add somebody or
//! leave, and nobody can remove anybody else. Starting one is
//! `NewMessageDialog`.

/// `maxLength={80}` on the name field.
pub const MAX_NAME: usize = 80;

pub const TITLE: &str = "Group settings";
pub const NAME_LABEL: &str = "Name";
pub const NAME_HINT: &str = "Leave it empty and the group is named after whoever is in it.";
pub const ADD_LABEL: &str = "Add people";
pub const ALREADY_IN: &str = "Already in";
pub const LEAVE: &str = "Leave group";
pub const DONE: &str = "Done";
pub const CHOOSE_PICTURE: &str = "Choose a picture";
pub const UPLOADING: &str = "Uploading\u{2026}";
pub const USE_THE_EGG: &str = "Use the egg";
pub const YOUR_PICTURE: &str = "Your picture";
pub const FROM_THE_NAME: &str = "Drawn from the name";
pub const UPLOAD_FAILED: &str = "Could not upload that";

/// The description says what you can do here, which depends on
/// `create_groups`. Renaming never asks for it; adding somebody does.
pub fn description(can_add: bool) -> &'static str {
    if can_add {
        "Anybody here can rename it or add people. Nobody can remove anybody else."
    } else {
        "Anybody here can rename it. Nobody can remove anybody else."
    }
}

pub fn picture_caption(has_icon: bool) -> &'static str {
    if has_icon { YOUR_PICTURE } else { FROM_THE_NAME }
}

/// Somebody who could be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub server_user_id: String,
    pub nickname: String,
    /// Already a member, so their row is ticked and locked.
    pub already_in: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Member {
    pub server_user_id: String,
    pub nickname: String,
    pub is_bot: bool,
}

/// Everybody who could be added: not you, not a bot, and nobody who would
/// refuse you (GRYT-1815).
///
/// Somebody already in the group stays listed whatever `reachable` says. A
/// contact rule they turned on after joining would otherwise drop them out
/// of their own group's member list.
pub fn candidates(
    members: &[Member],
    self_id: Option<&str>,
    reachable: Option<&std::collections::BTreeSet<String>>,
    already_in: &std::collections::BTreeSet<String>,
) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = members
        .iter()
        .filter(|m| Some(m.server_user_id.as_str()) != self_id && !m.is_bot)
        .filter(|m| match reachable {
            None => true,
            Some(set) => {
                set.contains(&m.server_user_id) || already_in.contains(&m.server_user_id)
            }
        })
        .map(|m| Candidate {
            server_user_id: m.server_user_id.clone(),
            nickname: m.nickname.clone(),
            already_in: already_in.contains(&m.server_user_id),
        })
        .collect();
    out.sort_by_key(|c| c.nickname.to_lowercase());
    out
}

/// Adding is one way once picked: there is no Save to cancel out of, so a
/// click goes straight to the server (GRYT-1350). Somebody already in, or
/// already picked this session, cannot be clicked again.
pub fn can_add(already_in: &std::collections::BTreeSet<String>, picked: &[String], id: &str) -> bool {
    !already_in.contains(id) && !picked.iter().any(|p| p == id)
}

/// Whether the name is worth sending. Trimmed, and empty means "unname it"
/// rather than "no change".
pub fn name_change(existing: Option<&str>, typed: &str) -> Option<Option<String>> {
    let trimmed = typed.trim();
    if existing.unwrap_or_default() == trimmed {
        return None;
    }
    Some((!trimmed.is_empty()).then(|| trimmed.to_string()))
}

/// The same question for the picture, where `None` is the egg.
pub fn icon_change(existing: Option<&str>, picked: Option<&str>) -> Option<Option<String>> {
    if existing == picked {
        return None;
    }
    Some(picked.map(str::to_string))
}

/// What the egg is drawn from, live, so it changes as the name is typed.
pub fn seed<'a>(typed: &'a str, title: &'a str) -> &'a str {
    let trimmed = typed.trim();
    if trimmed.is_empty() { title } else { trimmed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn ids(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn member(id: &str, nickname: &str) -> Member {
        Member {
            server_user_id: id.into(),
            nickname: nickname.into(),
            is_bot: false,
        }
    }

    #[test]
    fn you_and_the_bots_are_never_offered() {
        let mut bot = member("bot", "Helper");
        bot.is_bot = true;
        let members = vec![member("me", "Me"), bot, member("them", "Them")];
        let out = candidates(&members, Some("me"), None, &BTreeSet::new());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].server_user_id, "them");
    }

    #[test]
    fn somebody_already_in_stays_listed_whatever_their_contact_rule_says() {
        // GRYT-1815: a rule turned on after joining would otherwise drop them
        // out of their own group's list.
        let members = vec![member("in", "In"), member("out", "Out")];
        let reachable = ids(&[]);
        let out = candidates(&members, Some("me"), Some(&reachable), &ids(&["in"]));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].server_user_id, "in");
        assert!(out[0].already_in);
    }

    #[test]
    fn a_server_that_has_not_answered_reachable_offers_everybody() {
        let members = vec![member("a", "A"), member("b", "B")];
        assert_eq!(candidates(&members, None, None, &BTreeSet::new()).len(), 2);
        // An answered empty set offers nobody new.
        let none = ids(&[]);
        assert!(candidates(&members, None, Some(&none), &BTreeSet::new()).is_empty());
    }

    #[test]
    fn candidates_sort_by_name_without_case_splitting_them() {
        let members = vec![member("a", "ole"), member("b", "Kari"), member("c", "Ole")];
        let out = candidates(&members, None, None, &BTreeSet::new());
        assert_eq!(
            out.iter().map(|c| c.nickname.as_str()).collect::<Vec<_>>(),
            vec!["Kari", "ole", "Ole"]
        );
    }

    #[test]
    fn adding_is_one_way_once_picked() {
        let already = ids(&["in"]);
        let picked = vec!["just-added".to_string()];
        assert!(can_add(&already, &picked, "new"));
        // Already a member.
        assert!(!can_add(&already, &picked, "in"));
        // Picked this session, so the server has it and there is no undo.
        assert!(!can_add(&already, &picked, "just-added"));
    }

    #[test]
    fn a_name_is_only_sent_when_it_differs() {
        assert_eq!(name_change(Some("Raid"), "Raid"), None);
        assert_eq!(name_change(Some("Raid"), "  Raid  "), None);
        assert_eq!(name_change(None, ""), None);
        assert_eq!(name_change(None, "   "), None);
    }

    #[test]
    fn emptying_the_name_unnames_the_group_rather_than_doing_nothing() {
        // `{ name: trimmed || null }` there: null is "go back to the member
        // names", not "leave it alone".
        assert_eq!(name_change(Some("Raid"), ""), Some(None));
        assert_eq!(name_change(Some("Raid"), "   "), Some(None));
        assert_eq!(name_change(None, "Raid"), Some(Some("Raid".into())));
        assert_eq!(name_change(Some("Raid"), " Saturday "), Some(Some("Saturday".into())));
    }

    #[test]
    fn the_picture_asks_the_same_question_with_the_egg_as_none() {
        assert_eq!(icon_change(Some("f1"), Some("f1")), None);
        assert_eq!(icon_change(None, None), None);
        assert_eq!(icon_change(Some("f1"), None), Some(None));
        assert_eq!(icon_change(None, Some("f1")), Some(Some("f1".into())));
    }

    #[test]
    fn the_egg_is_drawn_from_what_is_typed_and_falls_back_to_the_title() {
        assert_eq!(seed("Saturday raid", "Al, Carlo"), "Saturday raid");
        assert_eq!(seed("  ", "Al, Carlo"), "Al, Carlo");
        assert_eq!(seed("", "Al, Carlo"), "Al, Carlo");
        assert_eq!(seed("  Raid  ", "Al, Carlo"), "Raid");
    }

    #[test]
    fn the_description_only_mentions_adding_where_you_may() {
        assert!(description(true).contains("add people"));
        assert!(!description(false).contains("add people"));
        // Both say the same thing about removing, which nobody may do.
        assert!(description(true).ends_with("Nobody can remove anybody else."));
        assert!(description(false).ends_with("Nobody can remove anybody else."));
    }

    #[test]
    fn the_caption_says_where_the_picture_came_from() {
        assert_eq!(picture_caption(true), "Your picture");
        assert_eq!(picture_caption(false), "Drawn from the name");
    }
}
