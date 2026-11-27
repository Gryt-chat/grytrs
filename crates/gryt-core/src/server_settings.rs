//! `ServerSettingsModal.tsx`: which tabs exist, who sees them, and the pages
//! inside each.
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

/// One page of a tab. `shows` names the page this crate draws for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub value: &'static str,
    pub label: &'static str,
    /// Any one of these is enough. Empty means everybody who reached the tab.
    pub needs: &'static [&'static str],
    pub shows: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tab {
    pub value: &'static str,
    pub label: &'static str,
    /// Any one of these is enough. Empty means everybody who got this far.
    pub needs: &'static [&'static str],
    /// A tab with one page has no sub-pages in the rail.
    pub pages: &'static [Page],
}

/// A tab that is one page.
macro_rules! one {
    ($value:literal, $label:literal, $needs:expr, $shows:literal) => {
        Tab { value: $value, label: $label, needs: $needs, pages: &[Page { value: "", label: $label, needs: &[], shows: $shows }] }
    };
}

/// Not a permission: the owner of a server that offers the Discord bridge, like the bridge's routes.
/// The caller's `has` answers it.
pub const DISCORD_OWNER: &str = "owner:discord_bridge";

/// Every tab the modal knows, in the order the rail draws them.
pub const ALL: &[Tab] = &[
    one!("overview", "Overview", &[], "home"),
    Tab {
        value: "settings",
        label: "Settings",
        needs: &[],
        pages: &[
            Page { value: "profile", label: "Profile", needs: &[], shows: "settings-profile" },
            Page { value: "uploads", label: "Uploads", needs: &[], shows: "settings-uploads" },
            Page { value: "chat", label: "Chat", needs: &[], shows: "settings-chat" },
            Page { value: "joining", label: "Joining", needs: &[], shows: "settings-joining" },
        ],
    },
    Tab {
        value: "members",
        label: "Members",
        needs: &["manage_roles", "manage_join_requests", "replace_identity"],
        pages: &[
            Page { value: "everyone", label: "Everyone", needs: &["manage_roles"], shows: "roles" },
            Page { value: "waiting", label: "Waiting", needs: &["manage_join_requests"], shows: "requests" },
            // shortcut: Gryt moved this into each member's menu, which isn't ported; drop the page when it is.
            Page { value: "replace", label: "Replace user", needs: &["replace_identity"], shows: "replace-user" },
        ],
    },
    one!("invites", "Invites", &["create_invite", "manage_invites"], "invites"),
    Tab {
        value: "roles",
        label: "Roles",
        needs: &["manage_roles"],
        pages: &[
            Page { value: "roles", label: "Roles", needs: &[], shows: "role-editor" },
            Page { value: "channels", label: "Channel permissions", needs: &[], shows: "permission-templates" },
        ],
    },
    one!("emoji", "Emoji", &["manage_emojis"], "emojis"),
    Tab {
        value: "moderation",
        label: "Moderation",
        needs: &["view_reports", "view_bans", "ban_members", "view_audit_log"],
        pages: &[
            Page { value: "reports", label: "Reports", needs: &["view_reports"], shows: "reports" },
            Page { value: "bans", label: "Bans", needs: &["view_bans", "ban_members"], shows: "bans" },
            Page { value: "audit", label: "Audit log", needs: &["view_audit_log"], shows: "audit" },
        ],
    },
    Tab {
        value: "integrations",
        label: "Integrations",
        needs: &["manage_bots", "manage_webhooks", DISCORD_OWNER],
        pages: &[
            Page { value: "bots", label: "Bots", needs: &["manage_bots"], shows: "bots" },
            Page { value: "webhooks", label: "Webhooks", needs: &["manage_webhooks"], shows: "webhooks" },
            Page { value: "discord", label: "Discord", needs: &[DISCORD_OWNER], shows: "discord" },
        ],
    },
];

/// Storage, for `manage_server`. It also shows where this machine runs the
/// server, whatever the role.
pub const HOSTING: Tab = one!("hosting", "Hosting", &[], "storage");

/// `MOVED_TABS`: old tab names still land somewhere, since other screens and older links ask for them.
pub fn moved(asked: &str) -> (&str, &str) {
    let (tab, page) = asked.split_once('/').unwrap_or((asked, ""));
    match tab {
        "requests" => ("members", "waiting"),
        "replace-user" => ("members", "replace"),
        "role-editor" => ("roles", "roles"),
        "permission-templates" => ("roles", "channels"),
        "emojis" => ("emoji", ""),
        "reports" | "bans" | "audit" => ("moderation", tab),
        "bots" | "webhooks" | "discord" => ("integrations", tab),
        "storage" | "cloud" => ("hosting", ""),
        "" => ("overview", ""),
        _ => (tab, page),
    }
}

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

/// The pages of a tab this role may open.
pub fn pages(known: bool, has: &dyn Fn(&str) -> bool, tab: &Tab) -> Vec<Page> {
    tab.pages.iter().copied().filter(|p| !known || p.needs.is_empty() || p.needs.iter().any(|n| has(n))).collect()
}

/// A tab whose events the server would refuse is not shown, nor one left with no pages.
pub fn visible(known: bool, has: &dyn Fn(&str) -> bool, hosted_here: bool) -> Vec<Tab> {
    let mut out: Vec<Tab> = ALL
        .iter()
        .copied()
        .filter(|t| !known || t.needs.is_empty() || t.needs.iter().any(|p| has(p)))
        .collect();
    if hosted_here || !known || has("manage_server") {
        out.push(HOSTING);
    }
    out.retain(|t| !pages(known, has, t).is_empty());
    out
}

/// `tab` is a request, not an instruction. A value that is not visible falls
/// back to the first tab, since the list arrives with the server details. A
/// page that isn't there is the tab's first.
pub fn settle(visible: &[Tab], tab: &str, page: &str, known: bool, has: &dyn Fn(&str) -> bool) -> Option<(Tab, Page)> {
    let tab = *visible.iter().find(|t| t.value == tab).or_else(|| visible.first())?;
    let shown = pages(known, has, &tab);
    let page = shown.iter().find(|p| p.value == page).or(shown.first()).copied()?;
    Some((tab, page))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> bool {
        false
    }

    fn values(tabs: &[Tab]) -> Vec<&'static str> {
        tabs.iter().map(|t| t.value).collect()
    }

    #[test]
    fn a_server_that_predates_permissions_shows_everything() {
        assert_eq!(visible(false, &none, false).len(), ALL.len() + 1);
        assert!(can_manage(false, none, false));
    }

    #[test]
    fn somebody_with_nothing_sees_overview_and_settings() {
        assert_eq!(values(&visible(true, &none, false)), vec!["overview", "settings"]);
        assert!(!can_manage(true, none, false));
    }

    #[test]
    fn a_purpose_built_role_reaches_the_screen_its_job_lives_on() {
        assert!(can_manage(true, |p| p == "view_reports", false));
        assert!(can_manage(true, |p| p == "view_audit_log", false));
    }

    #[test]
    fn a_tab_shows_only_the_pages_its_holder_may_open() {
        let bans = |p: &str| p == "view_bans";
        let tabs = visible(true, &bans, false);
        let (tab, page) = settle(&tabs, "moderation", "audit", true, &bans).unwrap();
        assert_eq!((tab.value, page.value, page.shows), ("moderation", "bans", "bans"));
        assert_eq!(pages(true, &bans, &tab).len(), 1);
    }

    #[test]
    fn the_rail_follows_the_new_layout() {
        assert_eq!(
            values(&visible(false, &none, true)),
            vec!["overview", "settings", "members", "invites", "roles", "emoji", "moderation", "integrations", "hosting"]
        );
        assert!(!values(&visible(true, &none, false)).contains(&"hosting"));
        assert!(values(&visible(true, &|p| p == "manage_server", false)).contains(&"hosting"));
    }

    #[test]
    fn discord_is_the_bridge_owners() {
        let hooks = |p: &str| p == "manage_webhooks";
        let tabs = visible(true, &hooks, false);
        let integrations = tabs.iter().find(|t| t.value == "integrations").unwrap();
        assert!(!pages(true, &hooks, integrations).iter().any(|p| p.value == "discord"));
        let owner = |p: &str| p == DISCORD_OWNER;
        let (tab, page) = settle(&visible(true, &owner, false), "integrations", "discord", true, &owner).unwrap();
        assert_eq!((tab.value, page.shows), ("integrations", "discord"));
    }

    #[test]
    fn old_tab_names_still_land_somewhere() {
        assert_eq!(moved("requests"), ("members", "waiting"));
        assert_eq!(moved("role-editor"), ("roles", "roles"));
        assert_eq!(moved("permission-templates"), ("roles", "channels"));
        assert_eq!(moved("bans"), ("moderation", "bans"));
        assert_eq!(moved("emojis"), ("emoji", ""));
        assert_eq!(moved("discord"), ("integrations", "discord"));
        assert_eq!(moved(""), ("overview", ""));
        assert_eq!(moved("settings/chat"), ("settings", "chat"));
        // `roles` was the member list; there it's the role editor now, and so here.
        assert_eq!(moved("roles"), ("roles", ""));
    }

    #[test]
    fn an_unknown_tab_or_page_falls_back_to_the_first() {
        let emojis = |p: &str| p == "manage_emojis";
        let tabs = visible(true, &emojis, false);
        assert_eq!(settle(&tabs, "audit", "", true, &emojis).unwrap().0.value, "overview");
        let (tab, page) = settle(&tabs, "settings", "nonsense", true, &emojis).unwrap();
        assert_eq!((tab.value, page.shows), ("settings", "settings-profile"));
        assert!(settle(&[], "overview", "", true, &emojis).is_none());
    }

    #[test]
    fn the_dialog_gives_way_to_the_viewport_before_it_clips() {
        assert_eq!(width(1920.0), MAX_WIDTH);
        assert_eq!(height(1200.0), MAX_HEIGHT);
        assert_eq!(width(1280.0), 1280.0 - VIEWPORT_MARGIN);
        assert_eq!(height(800.0), 800.0 - VIEWPORT_MARGIN);
    }
}
