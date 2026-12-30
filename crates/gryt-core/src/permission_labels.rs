pub static LABELS: &[(&str, &str, &str)] = &[
    ("read_messages", "Read messages", "See channel history, and messages as they arrive."),
    ("send_messages", "Send messages", "Post in text channels."),
    ("edit_own_messages", "Edit own messages", "Revise something they posted."),
    ("delete_own_messages", "Delete own messages", "Take back something they posted."),
    ("attach_files", "Attach files", "Upload images and files with a message."),
    ("add_reactions", "Add reactions", "React to somebody else's message."),
    ("use_external_emojis", "Use emojis from other servers", "Pick emojis from other Gryt servers they're on. Only while the server allows them at all."),
    ("send_direct_messages", "Send direct messages", "Open a conversation with another member, and post in one. Reading one they are already in is not gated on this."),
    ("create_groups", "Create groups", "Start a group conversation, or add somebody to one. Talking in one they're already in only needs Send direct messages."),
    ("report_messages", "Report messages", "Put a message in front of the moderators."),
    ("use_link_previews", "See link previews", "Have links in the channel unfurled. Off means plain links."),
    ("mention_everyone", "Mention everyone", "Ping @everyone, @here and any role. Without it, those go out as plain text and ping nobody. A role set so anyone can mention it still works."),
    ("join_voice", "Join voice", "Enter a voice channel."),
    ("speak", "Speak", "Be unmuted once in. Without it, they can listen."),
    ("share_video", "Share video", "Turn a camera on."),
    ("share_screen", "Share screen", "Start a screen share."),
    ("open_private_browser", "Open a private browser", "Open the server's browser with their own saved tabs, and choose who else can use it."),
    ("open_public_browser", "Open a public browser", "Open the server's browser empty, for everyone in the channel who may join it."),
    ("join_browser", "Join a browser", "Watch a browser someone opened, and use it when they're let in. Without it, they only see that one is open."),
    ("start_calls", "Start calls", "Ring somebody in a direct message. Answering one is Join voice, so a role without this can still be called."),
    ("change_nickname", "Change nickname", "Rename themselves on this server."),
    ("set_activity", "Set what you are doing", "Write a line about themselves under their name, which everybody here reads. A plugin can write it for them."),
    ("change_avatar", "Change avatar", "Set or clear their own picture."),
    ("upload_avatar_image", "Upload an avatar image", "Use their own picture rather than an owl. Puts a file from them in front of everybody."),
    ("upload_banner_image", "Upload a banner image", "Put a picture across the top of their member card."),
    ("view_members", "See the member list", "Know who else is here."),
    ("create_invite", "Create invites", "Mint an invite code."),
    ("manage_messages", "Manage messages", "Delete somebody else's message."),
    ("kick_members", "Kick members", "Remove somebody, who may come back."),
    ("ban_members", "Ban members", "Remove somebody and keep them out."),
    ("view_bans", "See the ban list", "Read who is banned without being able to add to it."),
    ("mute_members", "Mute members", "Server mute, and time somebody out."),
    ("deafen_members", "Deafen members", "Decide what somebody may hear in voice."),
    ("disconnect_members", "Disconnect from voice", "Pull somebody out of a voice channel."),
    ("view_reports", "See reports", "Read the reported-messages queue."),
    ("manage_reports", "Handle reports", "Act on what is in it."),
    ("manage_join_requests", "Handle join requests", "Let people in on a request-only server."),
    ("manage_invites", "Manage invites", "See and revoke every invite this server has issued."),
    ("manage_channels", "Manage channels", "Add, rename and remove channels."),
    ("manage_sidebar", "Manage the sidebar", "Separators, spacers, and what order things are in."),
    ("manage_emojis", "Manage emojis", "Upload, rename and delete custom emoji."),
    ("manage_webhooks", "Manage webhooks", "Create and revoke webhooks."),
    ("view_audit_log", "View audit log", "Read what moderators and admins have done."),
    ("view_server_status", "See server status", "Whether this server is running a current build."),
    ("view_diagnostics", "See diagnostics", "Who's in voice, their latency, and the voice server's numbers. What an AI helping debug this server reads."),
    ("manage_roles", "Manage roles", "Edit roles and hand them out. The keys to the building."),
    ("manage_bots", "Manage bots", "Answer bots at the door and decide what they may do."),
    ("manage_server", "Manage server", "Name, description, icon, limits, join policy."),
    ("replace_identity", "Replace an identity", "Hand an existing membership to a different account. The most dangerous thing here."),
];

pub static GROUPS: &[(&str, &str, &[&str])] = &[
    ("Text", "Reading is a permission of its own — a role without it is here and cannot see the place.", &["read_messages", "send_messages", "edit_own_messages", "delete_own_messages", "attach_files", "add_reactions", "use_external_emojis", "send_direct_messages", "create_groups", "report_messages", "use_link_previews", "mention_everyone"]),
    ("Voice", "Joining and speaking are separate, so a role can listen without being heard.", &["join_voice", "speak", "share_video", "share_screen", "open_private_browser", "open_public_browser", "join_browser", "start_calls"]),
    ("Themselves and each other", "What somebody may change about their own presence, and who they can see.", &["change_nickname", "set_activity", "change_avatar", "upload_avatar_image", "upload_banner_image", "view_members", "create_invite"]),
    ("Moderation", "Acting on other people. All of these still refuse against an equal or higher role.", &["manage_messages", "kick_members", "ban_members", "view_bans", "mute_members", "deafen_members", "disconnect_members", "view_reports", "manage_reports", "manage_join_requests", "manage_invites"]),
    ("Administration", "Changing the server itself.", &["manage_channels", "manage_sidebar", "manage_emojis", "manage_webhooks", "view_audit_log", "view_server_status", "view_diagnostics", "manage_roles", "manage_bots", "manage_server", "replace_identity"]),
];

pub fn label_for(id: &str) -> &str {
    LABELS
        .iter()
        .find(|(key, _, _)| *key == id)
        .map(|(_, label, _)| *label)
        .unwrap_or(id)
}

pub fn describe(id: &str) -> (&str, &str) {
    LABELS
        .iter()
        .find(|(key, _, _)| *key == id)
        .map(|(_, label, description)| (*label, *description))
        .unwrap_or((id, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_permission_is_its_own_label() {
        assert_eq!(label_for("read_messages"), "Read messages");
        assert_eq!(label_for("not_a_permission"), "not_a_permission");
    }

    #[test]
    fn a_description_comes_with_the_label() {
        let (label, description) = describe("manage_roles");
        assert_eq!(label, "Manage roles");
        assert!(!description.is_empty(), "manage_roles has a sentence");
        assert_eq!(describe("not_a_permission"), ("not_a_permission", ""));
    }

    #[test]
    fn the_catalogue_came_across_whole() {
        assert_eq!(LABELS.len(), 49);
    }

    #[test]
    fn every_grouped_permission_has_a_label() {
        assert_eq!(GROUPS.len(), 5);
        for (_, _, ids) in GROUPS {
            for id in *ids {
                assert!(LABELS.iter().any(|(key, _, _)| key == id), "{id}");
            }
        }
    }
}
