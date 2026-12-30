use crate::trf;
use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::member_facts::{rank_of, RoleSummary};

pub const OWNER_ROLE: &str = "owner";

pub const HEADING: Msg = msg("Who holds which role. Somebody can hold several, and the roles add up. They can do anything any of their roles allows. What each role can do is on the Role editor tab. You can only give a role to somebody you outrank. And only roles below your own rank. Only the main owner can add or remove owners.");

pub const REFRESH: Msg = msg("Refresh");
pub const GIVE_A_ROLE: Msg = msg("Give a role");
pub const NO_ROLE: Msg = msg("Same as a new member");
pub const NO_MEMBERS: Msg = msg("No members found.");

pub fn search_placeholder(count: usize) -> String {
    trn!(count, "Search {count} member", "Search {count} members")
}

pub fn no_match(query: &str) -> String {
    trf!("Nobody here matches \"{query}\".", query = query.trim())
}

pub fn list_names(names: &[String]) -> String {
    crate::lang::list(names)
}

pub fn matches(nickname: &str, server_user_id: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || nickname.to_lowercase().contains(&q)
        || server_user_id.to_lowercase().contains(&q)
}

pub fn their_rank(roles: &[RoleSummary], held: &[String]) -> i64 {
    held.iter()
        .map(|r| rank_of(roles, Some(r)))
        .max()
        .unwrap_or(-1)
}

pub fn outranked(roles: &[RoleSummary], my_role: Option<&str>, held: &[String]) -> bool {
    rank_of(roles, my_role) > their_rank(roles, held)
}

pub fn available(roles: &[RoleSummary], held: &[String], main_owner: bool) -> Vec<RoleSummary> {
    roles
        .iter()
        .filter(|r| (main_owner || r.id != OWNER_ROLE) && !held.iter().any(|h| h == &r.id))
        .cloned()
        .collect()
}

// Only roles below your own, highest first: the server refuses the rest.
pub fn assignable(roles: &[RoleSummary], my_role: Option<&str>, main_owner: bool) -> Vec<RoleSummary> {
    let mine = rank_of(roles, my_role);
    let mut out: Vec<RoleSummary> = roles.iter().filter(|r| if r.id == OWNER_ROLE { main_owner } else { r.rank < mine }).cloned().collect();
    out.sort_by(|a, b| b.rank.cmp(&a.rank));
    out
}

pub fn can_remove(role_id: &str, main_owner: bool) -> bool {
    main_owner || role_id != OWNER_ROLE
}

pub fn shows_picker(held: &[String], available: &[RoleSummary], main_owner: bool) -> bool {
    (main_owner || !held.iter().any(|r| r == OWNER_ROLE)) && !available.is_empty()
}

pub const NOT_CONNECTED: Msg = msg("Not connected to the server yet.");
pub const JOIN_FIRST: Msg = msg("Join the server first.");

pub fn updated(names: &[String]) -> String {
    if names.is_empty() {
        tr("No roles now.").to_string()
    } else {
        trf!("Now {roles}.", roles = list_names(names))
    }
}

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
    fn only_roles_below_your_own_can_be_given() {
        let mut shuffled = roles();
        shuffled.reverse();
        let ids = |v: Vec<RoleSummary>| v.into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(ids(assignable(&shuffled, Some("owner"), false)), ["admin", "mod", "member"]);
        assert_eq!(ids(assignable(&shuffled, Some("owner"), true)), ["owner", "admin", "mod", "member"]);
        assert_eq!(ids(assignable(&shuffled, Some("mod"), false)), ["member"]);
        assert!(assignable(&shuffled, None, false).is_empty());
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
        assert_eq!(their_rank(&r, &held(&["member", "admin"])), 80);
        assert_eq!(their_rank(&r, &held(&["admin", "member"])), 80);
        assert_eq!(their_rank(&r, &held(&[])), -1);
    }

    #[test]
    fn a_moderator_cannot_act_on_somebody_who_also_holds_admin() {
        let r = roles();
        assert!(!outranked(&r, Some("mod"), &held(&["member", "admin"])));
        assert!(!outranked(&r, Some("mod"), &held(&["mod"])));
        assert!(outranked(&r, Some("mod"), &held(&["member"])));
    }

    #[test]
    fn somebody_with_no_role_at_all_is_outranked_by_anybody_with_one() {
        let r = roles();
        assert!(outranked(&r, Some("member"), &held(&[])));
        assert!(!outranked(&r, None, &held(&["member"])));
    }

    #[test]
    fn owner_is_only_offered_by_the_main_owner() {
        let r = roles();
        assert!(available(&r, &held(&[]), true).iter().any(|o| o.id == OWNER_ROLE));
        let offered = available(&r, &held(&[]), false);
        assert!(!offered.iter().any(|o| o.id == OWNER_ROLE));
        assert_eq!(offered.len(), 3);
    }

    #[test]
    fn a_role_already_held_is_not_offered_again() {
        let r = roles();
        let offered = available(&r, &held(&["mod"]), false);
        let ids: Vec<&str> = offered.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, vec!["admin", "member"]);
    }

    #[test]
    fn an_owner_gets_no_picker_however_much_is_left_to_give() {
        let r = roles();
        let offered = available(&r, &held(&["owner"]), false);
        assert_eq!(offered.len(), 3);
        assert!(!shows_picker(&held(&["owner"]), &offered, false));
        assert!(!shows_picker(&held(&["admin", "mod", "member"]), &[], true));
        assert!(shows_picker(&held(&["member"]), &offered, false));
    }

    #[test]
    fn only_the_main_owner_removes_an_owner() {
        assert!(!can_remove(OWNER_ROLE, false) && can_remove(OWNER_ROLE, true));
        assert!(can_remove("mod", false));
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
