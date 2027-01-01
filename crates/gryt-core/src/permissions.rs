pub const BEFORE_CATALOGUE: &[&str] = &[
    "send_messages", "attach_files", "add_reactions", "join_voice", "speak", "share_video", "share_screen",
    "change_nickname", "change_avatar", "create_invite", "manage_invites", "manage_messages", "kick_members",
    "ban_members", "mute_members", "manage_reports", "manage_join_requests", "manage_channels", "manage_emojis",
    "manage_webhooks", "manage_roles", "manage_server", "view_audit_log",
];

pub const CHANNEL: &[&str] = &[
    "read_messages", "send_messages", "edit_own_messages", "delete_own_messages", "attach_files", "add_reactions",
    "report_messages", "use_link_previews", "mention_everyone", "manage_messages", "join_voice", "speak",
    "share_video", "share_screen", "open_private_browser", "open_public_browser", "join_browser",
    "use_browser", "navigate_browser", "manage_browser_tabs", "edit_browser_favorites", "clear_browser_data",
];

pub fn can(held: Option<&[String]>, catalogue: &[String], permission: &str) -> bool {
    let Some(held) = held else { return true };
    if held.iter().any(|p| p == permission) {
        return true;
    }
    if catalogue.is_empty() {
        !BEFORE_CATALOGUE.contains(&permission)
    } else {
        !catalogue.iter().any(|p| p == permission)
    }
}

pub fn knows(catalogue: &[String], permission: &str) -> bool {
    if catalogue.is_empty() {
        BEFORE_CATALOGUE.contains(&permission)
    } else {
        catalogue.iter().any(|p| p == permission)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelAnswers {
    pub my_permissions: Option<Vec<String>>,
    pub can_send: Option<bool>,
    pub can_join: Option<bool>,
}

impl ChannelAnswers {
    // The server lets only bots post in an automated channel, and says so only once you've tried.
    pub fn in_kind(mut self, automated: bool) -> Self {
        if automated {
            self.can_send = Some(false);
            if let Some(mine) = &mut self.my_permissions {
                mine.retain(|p| p != "send_messages");
            }
        }
        self
    }

    pub fn locked(&self, kind: &str) -> bool {
        kind == "voice" && self.can_join == Some(false)
    }
}

pub fn can_in(channel: Option<&ChannelAnswers>, server_wide: impl Fn(&str) -> bool, permission: &str) -> bool {
    if let Some(mine) = channel.and_then(|c| c.my_permissions.as_ref()) {
        if CHANNEL.contains(&permission) {
            return mine.iter().any(|p| p == permission);
        }
    }
    if !server_wide(permission) {
        return false;
    }
    match permission {
        "send_messages" => channel.and_then(|c| c.can_send) != Some(false),
        "join_voice" => channel.and_then(|c| c.can_join) != Some(false),
        _ => true,
    }
}

pub fn held_role_ids(role: &str, role_ids: Option<&[String]>) -> Vec<String> {
    match role_ids {
        Some(ids) => ids.to_vec(),
        None if role.is_empty() => Vec::new(),
        None => vec![role.to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_permission_is_known_from_the_catalogue_or_the_old_list() {
        assert!(knows(&[], "send_messages") && !knows(&[], "mention_everyone"));
        assert!(knows(&v(&["mention_everyone"]), "mention_everyone"));
        assert!(!knows(&v(&["send_messages"]), "mention_everyone"));
    }

    #[test]
    fn nobody_here_posts_in_an_automated_channel() {
        let owner = ChannelAnswers { my_permissions: Some(v(&["read_messages", "send_messages"])), can_send: Some(true), can_join: Some(true) };
        assert!(can_in(Some(&owner.clone().in_kind(false)), |_| true, "send_messages"));
        let shut = owner.in_kind(true);
        assert!(!can_in(Some(&shut), |_| true, "send_messages") && can_in(Some(&shut), |_| true, "read_messages"));
        assert!(!can_in(Some(&ChannelAnswers::default().in_kind(true)), |_| true, "send_messages"));
    }

    #[test]
    fn server_wide() {
        assert!(can(None, &[], "manage_server"));
        let held = v(&["read_messages"]);
        assert!(!can(Some(&held), &[], "send_messages"));
        assert!(can(Some(&held), &[], "view_server_status"));
        let catalogue = v(&["read_messages", "view_server_status"]);
        assert!(!can(Some(&held), &catalogue, "view_server_status"));
        assert!(can(Some(&held), &catalogue, "send_messages"));
    }

    #[test]
    fn a_channel_allow_beats_the_server_wide_no() {
        let held = v(&["read_messages"]);
        let here = ChannelAnswers { my_permissions: Some(v(&["read_messages", "send_messages"])), ..Default::default() };
        let wide = |p: &str| can(Some(&held), &[], p);
        assert!(can_in(Some(&here), wide, "send_messages"));
        assert!(!can_in(Some(&here), wide, "attach_files"));
        assert!(!can_in(Some(&here), wide, "manage_roles"));
    }

    #[test]
    fn an_older_server_narrows_with_can_send() {
        let wide = |_: &str| true;
        let old = ChannelAnswers { can_send: Some(false), ..Default::default() };
        assert!(!can_in(Some(&old), wide, "send_messages"));
        assert!(can_in(Some(&old), wide, "join_voice"));
        assert!(can_in(None, wide, "send_messages"));
    }

    #[test]
    fn role_ids_fall_back_to_the_one_role() {
        assert_eq!(held_role_ids("admin", None), v(&["admin"]));
        assert_eq!(held_role_ids("admin", Some(&v(&["admin", "dj"]))), v(&["admin", "dj"]));
        assert!(held_role_ids("", None).is_empty());
    }

    #[test]
    fn only_a_voice_channel_the_server_refuses_is_locked() {
        let refused = ChannelAnswers { can_join: Some(false), ..Default::default() };
        assert!(refused.locked("voice"));
        assert!(!refused.locked("text"));
        assert!(!ChannelAnswers::default().locked("voice"));
        assert!(!ChannelAnswers { can_join: Some(true), ..Default::default() }.locked("voice"));
    }
}
