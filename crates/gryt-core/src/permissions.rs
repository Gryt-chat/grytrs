//! `lib/permissions.ts` and `usePermissions`: whether this member may do a
//! thing, on a server and in one channel. `can` answers yes where the server
//! hasn't said no, since the server is the one enforcing it.

/// What a server knew about before it published a catalogue, standing in for
/// the one it didn't send. Frozen: it describes a release that's out.
pub const BEFORE_CATALOGUE: &[&str] = &[
    "send_messages", "attach_files", "add_reactions", "join_voice", "speak", "share_video", "share_screen",
    "change_nickname", "change_avatar", "create_invite", "manage_invites", "manage_messages", "kick_members",
    "ban_members", "mute_members", "manage_reports", "manage_join_requests", "manage_channels", "manage_emojis",
    "manage_webhooks", "manage_roles", "manage_server", "view_audit_log",
];

/// The fourteen a channel or folder can allow or deny, so the ones a channel's
/// `myPermissions` answers for. Everything else is server-wide.
pub const CHANNEL: &[&str] = &[
    "read_messages", "send_messages", "edit_own_messages", "delete_own_messages", "attach_files", "add_reactions",
    "report_messages", "use_link_previews", "mention_everyone", "manage_messages", "join_voice", "speak",
    "share_video", "share_screen",
];

/// `canOnServer`. `held` is `None` for a server that sent no list at all.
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

/// One channel's own answers, as the server sent them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelAnswers {
    pub my_permissions: Option<Vec<String>>,
    pub can_send: Option<bool>,
    pub can_join: Option<bool>,
}

/// `canInChannel` (GRYT-1416). An older server sent only `canSend` and
/// `canJoin`, and those narrow the server-wide answer.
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

/// `heldRoleIds`: every role this member holds. An older server sends only
/// the top one.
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
    fn server_wide() {
        assert!(can(None, &[], "manage_server"));
        let held = v(&["read_messages"]);
        assert!(!can(Some(&held), &[], "send_messages"));
        // Unknown to an old server, so not refused.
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
        // Not a channel permission, so the server answers.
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
}
