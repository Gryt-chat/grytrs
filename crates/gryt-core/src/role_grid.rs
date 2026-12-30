use crate::trf;
use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::permission_labels::{describe, GROUPS};
use crate::role_order::{ONLY_OWNERS, OWNER_ROLE, owner_only};

pub const PERMISSION_COLUMN: f32 = 220.0;
pub const ROLE_COLUMN: f32 = 76.0;
pub const GUTTER: f32 = 16.0;
pub const MIN_ROLE_COLUMNS: usize = 3;

pub fn has_room_for_matrix(container_width: f32, role_count: usize) -> bool {
    if role_count < MIN_ROLE_COLUMNS {
        return false;
    }
    let needed =
        PERMISSION_COLUMN + role_count.min(MIN_ROLE_COLUMNS) as f32 * ROLE_COLUMN + GUTTER;
    container_width >= needed
}

pub fn preferred_width(role_count: usize) -> f32 {
    PERMISSION_COLUMN + role_count as f32 * ROLE_COLUMN + GUTTER
}

pub const DESTRUCTIVE: [&str; 5] =
    ["replace_identity", "manage_roles", "manage_server", "ban_members", "manage_bots"];

pub fn is_destructive(id: &str) -> bool {
    DESTRUCTIVE.contains(&id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub id: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub description: String,
    pub permissions: Vec<Meta>,
}

pub const NEWER_TITLE: Msg = msg("Newer than this client");
pub const NEWER_DESCRIPTION: Msg =
    msg("This server knows about these and this build does not. They still save.");

// What only owners can do, as a last group that nobody can switch on for another role.
pub fn owner_group(roles: &mut [GridRole], several_owners: bool) -> Group {
    let permissions: Vec<Meta> = owner_only(several_owners).iter().enumerate().map(|(i, line)| Meta { id: format!("owner-only-{i}"), label: tr(*line).into(), description: String::new() }).collect();
    for r in roles.iter_mut().filter(|r| r.id == OWNER_ROLE) {
        r.permissions.extend(permissions.iter().map(|p| p.id.clone()));
    }
    Group { title: tr(ONLY_OWNERS).into(), description: String::new(), permissions }
}

pub fn group_permissions(available: &[String]) -> Vec<Group> {
    let mut groups: Vec<Group> = GROUPS
        .iter()
        .map(|(title, description, ids)| Group {
            title: tr(*title).to_string(),
            description: tr(*description).to_string(),
            permissions: ids
                .iter()
                .filter(|id| available.iter().any(|a| a == *id))
                .map(|id| {
                    let (label, about) = describe(id);
                    Meta { id: (*id).to_string(), label: label.to_string(), description: about.to_string() }
                })
                .collect(),
        })
        .filter(|g| !g.permissions.is_empty())
        .collect();

    let unknown: Vec<Meta> = available
        .iter()
        .filter(|a| !GROUPS.iter().any(|(_, _, ids)| ids.contains(&a.as_str())))
        .map(|id| Meta { id: id.clone(), label: id.clone(), description: String::new() })
        .collect();
    if !unknown.is_empty() {
        groups.push(Group {
            title: tr(NEWER_TITLE).to_string(),
            description: tr(NEWER_DESCRIPTION).to_string(),
            permissions: unknown,
        });
    }
    groups
}

pub fn matches(permission: &Meta, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_lowercase();
    permission.label.to_lowercase().contains(&q)
        || permission.id.to_lowercase().contains(&q)
        || permission.description.to_lowercase().contains(&q)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridRole {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub rank: i64,
    pub permissions: Vec<String>,
}

pub fn default_pair(roles: &[GridRole], read_only: &[&str]) -> Option<(String, String)> {
    let mut editable: Vec<&GridRole> =
        roles.iter().filter(|r| !read_only.contains(&r.id.as_str())).collect();
    editable.sort_by_key(|r| r.rank);
    if editable.len() < 2 {
        return None;
    }
    let mut best = 0;
    for i in 1..editable.len() - 1 {
        if editable[i + 1].rank - editable[i].rank < editable[best + 1].rank - editable[best].rank {
            best = i;
        }
    }
    Some((editable[best].id.clone(), editable[best + 1].id.clone()))
}

fn holds(roles: &[GridRole], role_id: &str, permission: &str) -> bool {
    roles
        .iter()
        .find(|r| r.id == role_id)
        .is_some_and(|r| r.permissions.iter().any(|p| p == permission))
}

pub fn visible(
    groups: &[Group],
    query: &str,
    roles: &[GridRole],
    compare: Option<(&str, &str)>,
) -> Vec<Group> {
    groups
        .iter()
        .map(|g| Group {
            permissions: g
                .permissions
                .iter()
                .filter(|p| matches(p, query))
                .filter(|p| match compare {
                    Some((left, right)) => holds(roles, left, &p.id) != holds(roles, right, &p.id),
                    None => true,
                })
                .cloned()
                .collect(),
            ..g.clone()
        })
        .filter(|g| !g.permissions.is_empty())
        .collect()
}

pub fn shown(groups: &[Group]) -> usize {
    groups.iter().map(|g| g.permissions.len()).sum()
}

pub fn count_line(comparing: bool, shown: usize, total: usize) -> String {
    if comparing { trn!(shown, "{count} differs", "{count} differ") } else { trf!("{done} of {total}", done = shown, total) }
}

pub fn empty_line(comparing: bool) -> &'static str {
    if comparing { tr(SAME) } else { tr(NO_MATCH) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub role: GridRole,
    pub below: Option<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

pub fn ladder(roles: &[GridRole], visible_ids: &[String]) -> Vec<Step> {
    let mut ordered = roles.to_vec();
    ordered.sort_by_key(|r| r.rank);
    let shows = |p: &String| visible_ids.contains(p);
    let mut out = Vec::new();
    for (i, role) in ordered.iter().enumerate() {
        let below = if i > 0 { Some(&ordered[i - 1]) } else { None };
        let theirs: Vec<String> = below.map(|b| b.permissions.clone()).unwrap_or_default();
        let added = role
            .permissions
            .iter()
            .filter(|p| shows(p) && !theirs.contains(p))
            .cloned()
            .collect();
        let removed = match below {
            Some(_) => theirs
                .iter()
                .filter(|p| shows(p) && !role.permissions.contains(p))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        out.push(Step { role: role.clone(), below: below.map(|b| b.name.clone()), added, removed });
    }
    out
}

pub fn with_permission(list: &[String], permission: &str, on: bool) -> Vec<String> {
    let mut out: Vec<String> = list.iter().filter(|p| *p != permission).cloned().collect();
    if on {
        out.push(permission.to_string());
    }
    out
}

pub fn save_payload(role: &crate::invites::Definition, permissions: &[String]) -> serde_json::Value {
    let mut out = serde_json::json!({
        "roleId": role.id,
        "name": role.name,
        "color": role.color,
        "rank": role.rank,
        "permissions": permissions,
        "autoGrantAfterDays": role.auto_grant_after_days,
        "autoGrantAfterMessages": role.auto_grant_after_messages,
        "grantableByInvite": role.grantable_by_invite,
    });
    if let (Some(m), Some(map)) = (role.mentionable, out.as_object_mut()) {
        map.insert("mentionable".into(), m.into());
    }
    out
}

pub fn rung_line(step: &Step) -> Option<(String, Vec<std::ops::Range<usize>>)> {
    let role = step.below.clone()?;
    Some(if step.added.is_empty() { crate::spans!("Everything {role} has \u{2014} and nothing more.", role) } else { crate::spans!("Everything {role} has, and:", role) })
}

pub fn permission_count(n: usize) -> String {
    trn!(n, "{count} permission", "{count} permissions")
}

pub const FILTER_PLACEHOLDER: Msg = msg("Filter permissions");
pub const ONLY_WHERE: Msg = msg("Only where");
pub const DIFFERS_FROM: Msg = msg("differs from");
pub const SAME: Msg = msg("Those two roles have exactly the same permissions.");
pub const NO_MATCH: Msg = msg("No permission matches that.");
pub const PERMISSION_HEADER: Msg = msg("Permission");
pub const FLOOR: Msg = msg("The floor. Somebody with no role at all.");
pub const TAKES_AWAY: Msg = msg("Takes away: {permissions}");
pub const SECTION_TITLE: Msg = msg("What each role may do");
pub const SECTION_NOTE: Msg = msg("Every role at once. A column is a role, a row is a permission, and rank orders the columns. On a narrow window this becomes one role at a time, each showing what it adds to the rank below it.");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_owner_has_the_last_group() {
        assert!(owner_only(true).last().unwrap().english().contains("owners") && owner_only(false).len() + 1 == owner_only(true).len());
        let mut roles = vec![role("owner", 100, &["speak"]), role("admin", 80, &["speak"])];
        let group = owner_group(&mut roles, true);
        assert!(group.permissions.iter().all(|p| roles[0].permissions.contains(&p.id) && !roles[1].permissions.contains(&p.id)));
        assert_eq!((group.permissions.len(), roles[1].permissions.len()), (owner_only(true).len(), 1));
    }

    fn role(id: &str, rank: i64, perms: &[&str]) -> GridRole {
        GridRole {
            id: id.into(),
            name: id.to_uppercase(),
            color: None,
            rank,
            permissions: perms.iter().map(|p| (*p).to_string()).collect(),
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn two_roles_always_get_the_ladder() {
        assert!(!has_room_for_matrix(5000.0, 2));
        assert!(has_room_for_matrix(5000.0, 3));
    }

    #[test]
    fn only_three_role_columns_have_to_fit() {
        assert!(has_room_for_matrix(464.0, 3));
        assert!(!has_room_for_matrix(463.0, 3));
        assert!(has_room_for_matrix(464.0, 9));
        assert_eq!(preferred_width(9), 220.0 + 9.0 * 76.0 + 16.0);
    }

    #[test]
    fn grouping_keeps_the_catalogue_order_and_drops_empty_groups() {
        let groups = group_permissions(&strings(&["speak", "read_messages", "join_voice"]));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].title, "Text");
        assert_eq!(groups[1].title, "Voice");
        let voice: Vec<&str> = groups[1].permissions.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(voice, ["join_voice", "speak"]);
    }

    #[test]
    fn a_permission_newer_than_the_client_still_shows() {
        let groups = group_permissions(&strings(&["read_messages", "time_travel"]));
        let last = groups.last().unwrap();
        assert_eq!(last.title, tr(NEWER_TITLE));
        assert_eq!(last.permissions[0].id, "time_travel");
        assert_eq!(last.permissions[0].label, "time_travel");
    }

    #[test]
    fn the_filter_reads_label_id_and_description() {
        let groups = group_permissions(&strings(&["read_messages", "send_messages"]));
        let read = &groups[0].permissions[0];
        assert!(matches(read, "READ"));
        assert!(matches(read, "read_mess"));
        assert!(matches(read, "history"));
        assert!(!matches(read, "voice"));
        assert!(matches(read, ""));
    }

    #[test]
    fn the_comparison_starts_on_the_closest_ranks() {
        let roles = vec![
            role("owner", 100, &[]),
            role("guest", 10, &[]),
            role("member", 40, &[]),
            role("trusted", 45, &[]),
            role("mod", 60, &[]),
        ];
        assert_eq!(
            default_pair(&roles, &["owner"]),
            Some(("member".into(), "trusted".into()))
        );
    }

    #[test]
    fn the_first_close_pair_wins_a_tie() {
        let roles = vec![role("a", 10, &[]), role("b", 20, &[]), role("c", 30, &[])];
        assert_eq!(default_pair(&roles, &[]), Some(("a".into(), "b".into())));
    }

    #[test]
    fn fewer_than_two_editable_roles_compare_nothing() {
        let roles = vec![role("owner", 100, &[]), role("member", 40, &[])];
        assert_eq!(default_pair(&roles, &["owner"]), None);
    }

    #[test]
    fn comparing_leaves_only_the_rows_that_differ() {
        let roles = vec![
            role("member", 40, &["read_messages", "send_messages"]),
            role("mod", 60, &["read_messages", "send_messages", "manage_messages"]),
        ];
        let groups =
            group_permissions(&strings(&["read_messages", "send_messages", "manage_messages"]));
        let left = visible(&groups, "", &roles, Some(("member", "mod")));
        assert_eq!(shown(&left), 1);
        assert_eq!(left[0].permissions[0].id, "manage_messages");
        assert_eq!(shown(&visible(&groups, "", &roles, None)), 3);
    }

    #[test]
    fn the_count_and_empty_lines_follow_the_mode() {
        assert_eq!(count_line(false, 12, 45), "12 of 45");
        assert_eq!(count_line(true, 3, 45), "3 differ");
        assert_eq!(empty_line(true), tr(SAME));
        assert_eq!(empty_line(false), tr(NO_MATCH));
    }

    #[test]
    fn the_ladder_shows_what_each_rank_adds() {
        let roles = vec![
            role("mod", 60, &["read_messages", "send_messages", "manage_messages"]),
            role("guest", 10, &["read_messages"]),
            role("member", 40, &["read_messages", "send_messages"]),
        ];
        let ids = strings(&["read_messages", "send_messages", "manage_messages"]);
        let steps = ladder(&roles, &ids);
        assert_eq!(steps[0].role.id, "guest");
        assert_eq!(steps[0].below, None);
        assert_eq!(steps[0].added, strings(&["read_messages"]));
        assert_eq!(steps[1].added, strings(&["send_messages"]));
        assert_eq!(steps[2].added, strings(&["manage_messages"]));
        assert!(steps[2].removed.is_empty());
    }

    #[test]
    fn a_rank_that_drops_something_says_so() {
        let roles = vec![
            role("member", 40, &["read_messages", "send_messages"]),
            role("muted", 50, &["read_messages"]),
        ];
        let steps = ladder(&roles, &strings(&["read_messages", "send_messages"]));
        assert_eq!(steps[1].removed, strings(&["send_messages"]));
        assert!(steps[1].added.is_empty());
        let (line, at) = rung_line(&steps[1]).unwrap();
        assert_eq!(&line[at[0].clone()], "MEMBER");
        assert!(line.contains("nothing more"));
        assert_eq!(rung_line(&steps[0]), None);
    }

    #[test]
    fn the_ladder_counts_only_what_the_filter_shows() {
        let roles = vec![role("guest", 10, &[]), role("member", 40, &["read_messages", "speak"])];
        let steps = ladder(&roles, &strings(&["speak"]));
        assert_eq!(steps[1].added, strings(&["speak"]));
    }

    #[test]
    fn turning_a_permission_on_adds_it_once() {
        let list = strings(&["a", "b"]);
        assert_eq!(with_permission(&list, "c", true), strings(&["a", "b", "c"]));
        assert_eq!(with_permission(&list, "a", true), strings(&["b", "a"]));
        assert_eq!(with_permission(&list, "a", false), strings(&["b"]));
    }

    #[test]
    fn a_tick_keeps_every_other_field_of_the_role() {
        let def = crate::invites::Definition {
            id: "trusted".into(),
            name: "Trusted".into(),
            rank: 45,
            permissions: strings(&["read_messages"]),
            color: Some("#4ea954".into()),
            auto_grant_after_days: Some(7),
            auto_grant_after_messages: Some(50),
            mentionable: Some(true),
            grantable_by_invite: true,
        };
        let p = save_payload(&def, &strings(&["read_messages", "speak"]));
        assert_eq!(p["roleId"], "trusted");
        assert_eq!(p["permissions"], serde_json::json!(["read_messages", "speak"]));
        assert_eq!(p["grantableByInvite"], true);
        assert_eq!(p["autoGrantAfterDays"], 7);
        assert_eq!(p["autoGrantAfterMessages"], 50);
        assert_eq!(p["mentionable"], true);
        assert_eq!(p["color"], "#4ea954");
    }

    #[test]
    fn mentionable_is_left_out_when_the_server_never_sent_it() {
        let def = crate::invites::Definition { id: "r".into(), ..Default::default() };
        assert!(save_payload(&def, &[]).get("mentionable").is_none());
    }

    #[test]
    fn destructive_permissions_are_the_five_that_take_away() {
        assert!(is_destructive("ban_members"));
        assert!(is_destructive("replace_identity"));
        assert!(!is_destructive("kick_members"));
        assert_eq!(permission_count(1), "1 permission");
        assert_eq!(permission_count(4), "4 permissions");
    }
}
