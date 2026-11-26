//! `ServerRolesTab.tsx`: who holds which role.
//!
//! Somebody can hold several and the roles add up, so what they may do is
//! the union. Rank decides who may be acted on; permissions decide what the
//! action is, and the server enforces both again.

use crate::member_facts::{rank_of, RoleSummary};

/// Ownership is the server's, not a role to hand out, so it is never
/// offered and its chip has no remove.
pub const OWNER_ROLE: &str = "owner";

pub const HEADING: &str = "Who holds which role. Somebody can hold several, and the roles add up. They can do anything any of their roles allows. What each role can do is on the Role editor tab. You can only give a role to somebody you outrank. And only roles below your own rank.";

pub const REFRESH: &str = "Refresh";
pub const GIVE_A_ROLE: &str = "Give a role";
/// Not an error. Somebody with no role falls back to what the server gives a
/// new arrival, so "none" would be wrong.
pub const NO_ROLE: &str = "Same as a new member";
pub const NO_MEMBERS: &str = "No members found.";

pub fn search_placeholder(count: usize) -> String {
    format!("Search {count} {}", if count == 1 { "member" } else { "members" })
}

pub fn no_match(query: &str) -> String {
    format!("Nobody here matches \"{}\".", query.trim())
}

/// "Member and Moderator", the way somebody would read a list out loud.
pub fn list_names(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

/// By nickname, and by id for somebody working from a log line. Searching is
/// what stops the mistake of acting on the row above the right person.
pub fn matches(nickname: &str, server_user_id: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || nickname.to_lowercase().contains(&q)
        || server_user_id.to_lowercase().contains(&q)
}

/// The highest role they hold, not the first. Ranking by whichever the
/// server listed first would let a moderator ban an admin.
pub fn their_rank(roles: &[RoleSummary], held: &[String]) -> i64 {
    held.iter()
        .map(|r| rank_of(roles, Some(r)))
        .max()
        .unwrap_or(-1)
}

/// Rank decides who may be acted on.
pub fn outranked(roles: &[RoleSummary], my_role: Option<&str>, held: &[String]) -> bool {
    rank_of(roles, my_role) > their_rank(roles, held)
}

/// Only what they do not already hold. Offering a role somebody has is
/// offering a click that changes nothing.
pub fn available(roles: &[RoleSummary], held: &[String]) -> Vec<RoleSummary> {
    roles
        .iter()
        .filter(|r| r.id != OWNER_ROLE && !held.iter().any(|h| h == &r.id))
        .cloned()
        .collect()
}

/// The owner's chip has no remove: ownership lives in the server's
/// configuration rather than in this list.
pub fn can_remove(role_id: &str, submitting: bool) -> bool {
    role_id != OWNER_ROLE && !submitting
}

/// The role picker is absent for an owner and where there is nothing left
/// to give.
pub fn shows_picker(held: &[String], available: &[RoleSummary]) -> bool {
    !held.iter().any(|r| r == OWNER_ROLE) && !available.is_empty()
}

pub const NOT_CONNECTED: &str = "Not connected to the server yet.";
pub const JOIN_FIRST: &str = "Join the server first.";

/// The toast once `server:role:updated` lands, with the role names rather than ids.
pub fn updated(names: &[String]) -> String {
    if names.is_empty() {
        "No roles now.".to_string()
    } else {
        format!("Now {}.", list_names(names))
    }
}

/// `has` rather than `can`, which is optimistic about a permission the
/// server has not mentioned: a refused request is worse than not asking.
pub const KICK: &str = "kick_members";
pub const BAN: &str = "ban_members";
pub const INVITES: &str = "manage_invites";

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: &str, name: &str, rank: i64) -> RoleSummary {
        RoleSummary { id: id.into(), name: name.into(), rank }
    }

    fn held(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn roles() -> Vec<RoleSummary> {
        vec![
            role("owner", "Owner", 100),
            role("admin", "Admin", 80),
            role("mod", "Moderator", 60),
            role("member", "Member", 40),
        ]
    }

    #[test]
    fn the_update_toast_reads_the_roles_out_loud() {
        assert_eq!(updated(&[]), "No roles now.");
        assert_eq!(updated(&held(&["Moderator"])), "Now Moderator.");
        assert_eq!(updated(&held(&["Member", "Moderator"])), "Now Member and Moderator.");
    }

    #[test]
    fn somebodys_rank_is_the_highest_role_they_hold() {
        let r = roles();
        // The server listed member first, and ranking by that would let a
        // moderator act on this person.
        assert_eq!(their_rank(&r, &held(&["member", "admin"])), 80);
        assert_eq!(their_rank(&r, &held(&["admin", "member"])), 80);
        assert_eq!(their_rank(&r, &held(&[])), -1);
    }

    #[test]
    fn a_moderator_cannot_act_on_somebody_who_also_holds_admin() {
        let r = roles();
        assert!(!outranked(&r, Some("mod"), &held(&["member", "admin"])));
        // Nor on another moderator.
        assert!(!outranked(&r, Some("mod"), &held(&["mod"])));
        // But on a plain member, yes.
        assert!(outranked(&r, Some("mod"), &held(&["member"])));
    }

    #[test]
    fn somebody_with_no_role_at_all_is_outranked_by_anybody_with_one() {
        let r = roles();
        assert!(outranked(&r, Some("member"), &held(&[])));
        // And nobody acts without a role of their own.
        assert!(!outranked(&r, None, &held(&["member"])));
    }

    #[test]
    fn owner_is_never_offered() {
        let r = roles();
        let offered = available(&r, &held(&[]));
        assert!(!offered.iter().any(|o| o.id == OWNER_ROLE));
        assert_eq!(offered.len(), 3);
    }

    #[test]
    fn a_role_already_held_is_not_offered_again() {
        let r = roles();
        let offered = available(&r, &held(&["mod"]));
        let ids: Vec<&str> = offered.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, vec!["admin", "member"]);
    }

    #[test]
    fn an_owner_gets_no_picker_however_much_is_left_to_give() {
        let r = roles();
        let offered = available(&r, &held(&["owner"]));
        assert_eq!(offered.len(), 3);
        assert!(!shows_picker(&held(&["owner"]), &offered));
        // And nobody gets one with nothing left.
        assert!(!shows_picker(&held(&["admin", "mod", "member"]), &[]));
        assert!(shows_picker(&held(&["member"]), &offered));
    }

    #[test]
    fn the_owners_chip_has_no_remove() {
        assert!(!can_remove(OWNER_ROLE, false));
        assert!(can_remove("mod", false));
        // Nor has anything while a change is out.
        assert!(!can_remove("mod", true));
    }

    #[test]
    fn the_search_finds_an_id_as_well_as_a_name() {
        assert!(matches("Kari", "user_abc123", ""));
        assert!(matches("Kari", "user_abc123", "kar"));
        assert!(matches("Kari", "user_abc123", "ABC"));
        assert!(!matches("Kari", "user_abc123", "jonas"));
    }

    #[test]
    fn a_role_list_reads_the_way_somebody_would_say_it() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(list_names(&names(&[])), "");
        assert_eq!(list_names(&names(&["Member"])), "Member");
        assert_eq!(list_names(&names(&["Member", "Moderator"])), "Member and Moderator");
        assert_eq!(
            list_names(&names(&["Member", "Moderator", "Admin"])),
            "Member, Moderator and Admin"
        );
    }

    #[test]
    fn the_search_line_counts_in_words() {
        assert_eq!(search_placeholder(1), "Search 1 member");
        assert_eq!(search_placeholder(0), "Search 0 members");
        assert_eq!(search_placeholder(21), "Search 21 members");
    }
}
