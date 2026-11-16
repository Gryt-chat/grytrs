//! `ServerSettingsModal.tsx`: which tabs exist, who sees them, and what the
//! rail groups them under.
//!
//! Every tab needs one permission and the modal opens if any of them do. The
//! old "owner or admin" gate kept a purpose-built role off the screen it
//! lives on, so the gate is the union of what the tabs ask for.

pub const TITLE: &str = "Server settings";
pub const LOADING_PERMISSIONS: &str = "Loading permissions\u{2026}";
pub const NO_PERMISSIONS: &str =
    "Your role does not include any of the permissions these settings need.";

/// `min(1320px, calc(100vw - 4rem))` by `min(860px, calc(100vh - 4rem))`.
///
/// 1040x700 was chosen for a column of fields and then inherited by the role
/// editor, which is a table of every role against every permission. The
/// widest thing in here decides the size, so these are its numbers.
pub const MAX_WIDTH: f32 = 1320.0;
pub const MAX_HEIGHT: f32 = 860.0;
/// `4rem` of viewport on each axis, which both dimensions give way to before
/// they clip.
pub const VIEWPORT_MARGIN: f32 = 64.0;

pub fn width(viewport: f32) -> f32 {
    MAX_WIDTH.min(viewport - VIEWPORT_MARGIN)
}

pub fn height(viewport: f32) -> f32 {
    MAX_HEIGHT.min(viewport - VIEWPORT_MARGIN)
}

/// The rail's headings, in order. A tab names the one it sits under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    General,
    People,
    Channels,
    Moderation,
    Integrations,
    Hosting,
}

pub const GROUPS: [Group; 6] = [
    Group::General,
    Group::People,
    Group::Channels,
    Group::Moderation,
    Group::Integrations,
    Group::Hosting,
];

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::General => "General",
            Group::People => "People",
            Group::Channels => "Channels",
            Group::Moderation => "Moderation",
            Group::Integrations => "Integrations",
            Group::Hosting => "Hosting",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tab {
    pub value: &'static str,
    pub label: &'static str,
    pub group: Group,
    /// Any one of these is enough. Empty means everybody who got this far.
    pub needs: &'static [&'static str],
}

/// Every tab the modal knows, in the order it declares them. The rail sorts
/// by group; within a group the declaration order stands.
pub const ALL: &[Tab] = &[
    Tab { value: "overview", label: "Overview", group: Group::General, needs: &[] },
    Tab {
        value: "invites",
        label: "Invites",
        group: Group::General,
        needs: &["create_invite", "manage_invites"],
    },
    Tab {
        value: "requests",
        label: "Requests",
        group: Group::General,
        needs: &["manage_join_requests"],
    },
    Tab { value: "roles", label: "Members", group: Group::People, needs: &["manage_roles"] },
    Tab {
        value: "role-editor",
        label: "Role editor",
        group: Group::People,
        needs: &["manage_roles"],
    },
    Tab {
        value: "permission-templates",
        label: "Channel permissions",
        group: Group::Channels,
        needs: &["manage_roles"],
    },
    Tab { value: "emojis", label: "Emojis", group: Group::General, needs: &["manage_emojis"] },
    Tab { value: "reports", label: "Reports", group: Group::Moderation, needs: &["view_reports"] },
    Tab {
        value: "bans",
        label: "Bans",
        group: Group::Moderation,
        needs: &["view_bans", "ban_members"],
    },
    Tab {
        value: "audit",
        label: "Audit Log",
        group: Group::Moderation,
        needs: &["view_audit_log"],
    },
    Tab { value: "bots", label: "Bots", group: Group::Integrations, needs: &["manage_bots"] },
    Tab {
        value: "webhooks",
        label: "Webhooks",
        group: Group::Integrations,
        needs: &["manage_webhooks"],
    },
    Tab {
        value: "replace-user",
        label: "Replace User",
        group: Group::People,
        // Was owner-only by role name. It has its own permission now, which
        // the owner still holds alone unless somebody deliberately grants it.
        needs: &["replace_identity"],
    },
];

/// The one tab that is not about a permission: it exists where this machine
/// is running the server.
pub const HOSTING: Tab =
    Tab { value: "hosting", label: "This machine", group: Group::Hosting, needs: &[] };

/// What `canManage` checks. The union of everything a tab asks for, so a
/// role built for one job reaches the screen that job lives on.
pub const ANY_OF: &[&str] = &[
    "manage_server",
    "create_invite",
    "manage_invites",
    "manage_join_requests",
    "manage_roles",
    "manage_emojis",
    "ban_members",
    "view_bans",
    "view_audit_log",
    "manage_webhooks",
    "manage_sidebar",
    "replace_identity",
    "manage_bots",
    "view_reports",
];

/// Whether the modal shows its tabs at all. A server that predates
/// permissions sends no list, and `known` false lets everything through
/// rather than locking somebody out of their own server.
pub fn can_manage(known: bool, has: impl Fn(&str) -> bool, hosted_here: bool) -> bool {
    !known || ANY_OF.iter().any(|p| has(p)) || hosted_here
}

/// A tab whose events the server would refuse is not shown.
pub fn visible(known: bool, has: impl Fn(&str) -> bool, hosted_here: bool) -> Vec<Tab> {
    let mut out: Vec<Tab> = ALL
        .iter()
        .copied()
        .filter(|t| !known || t.needs.is_empty() || t.needs.iter().any(|p| has(p)))
        .collect();
    if hosted_here {
        out.push(HOSTING);
    }
    // `sort` there, which is stable, so the declaration order stands inside
    // a group.
    out.sort_by_key(|t| t.group);
    out
}

/// The rail's sections, with an empty one dropped rather than drawn.
pub fn groups(visible: &[Tab]) -> Vec<(Group, Vec<Tab>)> {
    GROUPS
        .iter()
        .map(|g| (*g, visible.iter().copied().filter(|t| t.group == *g).collect::<Vec<_>>()))
        .filter(|(_, tabs)| !tabs.is_empty())
        .collect()
}

/// `tab` is a request, not an instruction. Which tabs exist depends on
/// permissions, so a value that is not one of them falls back to the first
/// visible tab — the list arrives with the server details, so the first
/// render can be missing it.
pub fn settle<'a>(visible: &'a [Tab], asked: &str) -> Option<&'a Tab> {
    visible
        .iter()
        .find(|t| t.value == asked)
        .or_else(|| visible.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> bool {
        false
    }

    fn only(wanted: &'static str) -> impl Fn(&str) -> bool {
        move |p: &str| p == wanted
    }

    #[test]
    fn a_server_that_predates_permissions_shows_everything() {
        // It sends no list, so `known` is false and nothing is filtered.
        let tabs = visible(false, none, false);
        assert_eq!(tabs.len(), ALL.len());
        assert!(can_manage(false, none, false));
    }

    #[test]
    fn somebody_with_nothing_sees_only_the_tab_that_asks_for_nothing() {
        let tabs = visible(true, none, false);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].value, "overview");
        // And the modal refuses to show its tabs at all.
        assert!(!can_manage(true, none, false));
    }

    #[test]
    fn a_purpose_built_role_reaches_the_screen_its_job_lives_on() {
        // The old gate was "owner or admin", which kept this off the screen.
        assert!(can_manage(true, only("view_reports"), false));
        assert!(can_manage(true, only("manage_emojis"), false));
        assert!(can_manage(true, only("view_audit_log"), false));
    }

    #[test]
    fn any_one_of_a_tabs_permissions_is_enough() {
        let bans = |p: &str| p == "view_bans";
        let banning = |p: &str| p == "ban_members";
        for has in [&bans as &dyn Fn(&str) -> bool, &banning] {
            let tabs = visible(true, has, false);
            assert!(tabs.iter().any(|t| t.value == "bans"));
        }
    }

    #[test]
    fn manage_roles_opens_three_tabs_in_two_groups() {
        let tabs = visible(true, only("manage_roles"), false);
        let values: Vec<&str> = tabs.iter().map(|t| t.value).collect();
        assert!(values.contains(&"roles"));
        assert!(values.contains(&"role-editor"));
        assert!(values.contains(&"permission-templates"));
        let sections = groups(&tabs);
        let labels: Vec<&str> = sections.iter().map(|(g, _)| g.label()).collect();
        assert_eq!(labels, vec!["General", "People", "Channels"]);
    }

    #[test]
    fn hosting_is_the_one_tab_that_is_not_about_a_permission() {
        let tabs = visible(true, none, true);
        assert!(tabs.iter().any(|t| t.value == "hosting"));
        // And it is enough on its own to open the modal.
        assert!(can_manage(true, none, true));
        // Without it, nothing of the sort.
        assert!(!visible(true, none, false).iter().any(|t| t.value == "hosting"));
    }

    #[test]
    fn the_rail_sorts_by_group_and_drops_the_empty_ones() {
        let tabs = visible(false, none, true);
        let sections = groups(&tabs);
        let labels: Vec<&str> = sections.iter().map(|(g, _)| g.label()).collect();
        assert_eq!(
            labels,
            vec!["General", "People", "Channels", "Moderation", "Integrations", "Hosting"]
        );
        // Every tab lands in exactly one section.
        assert_eq!(
            sections.iter().map(|(_, t)| t.len()).sum::<usize>(),
            tabs.len()
        );
    }

    #[test]
    fn the_declaration_order_stands_inside_a_group() {
        let tabs = visible(false, none, false);
        let general: Vec<&str> = tabs
            .iter()
            .filter(|t| t.group == Group::General)
            .map(|t| t.value)
            .collect();
        // Emojis is declared after reports but belongs to General, so it
        // lands at the end of it rather than in the middle.
        assert_eq!(general, vec!["overview", "invites", "requests", "emojis"]);
    }

    #[test]
    fn an_unknown_tab_falls_back_to_the_first_visible_one() {
        let tabs = visible(true, only("manage_emojis"), false);
        assert_eq!(settle(&tabs, "overview").unwrap().value, "overview");
        assert_eq!(settle(&tabs, "emojis").unwrap().value, "emojis");
        // A tab this role cannot see is a request the modal does not grant.
        assert_eq!(settle(&tabs, "audit").unwrap().value, "overview");
        assert_eq!(settle(&tabs, "nonsense").unwrap().value, "overview");
    }

    #[test]
    fn nothing_visible_settles_on_nothing_rather_than_panicking() {
        assert!(settle(&[], "overview").is_none());
    }

    #[test]
    fn the_dialog_gives_way_to_the_viewport_before_it_clips() {
        // Room to spare, so it takes its own size.
        assert_eq!(width(1920.0), MAX_WIDTH);
        assert_eq!(height(1200.0), MAX_HEIGHT);
        // Tighter than that, and it keeps 4rem of margin.
        assert_eq!(width(1280.0), 1280.0 - VIEWPORT_MARGIN);
        assert_eq!(height(800.0), 800.0 - VIEWPORT_MARGIN);
    }
}
