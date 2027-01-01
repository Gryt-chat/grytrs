use crate::lang::{Msg, msg, msgc, tr};
pub static LABELS: &[(&str, Msg, Msg)] = &[
    ("read_messages", msg("Read messages"), msg("See channel history, and messages as they arrive.")),
    ("send_messages", msg("Send messages"), msg("Post in text channels.")),
    ("edit_own_messages", msg("Edit own messages"), msg("Revise something they posted.")),
    ("delete_own_messages", msg("Delete own messages"), msg("Take back something they posted.")),
    ("attach_files", msgc("permission", "Attach files"), msg("Upload images and files with a message.")),
    ("add_reactions", msg("Add reactions"), msg("React to somebody else's message.")),
    ("use_external_emojis", msg("Use emojis from other servers"), msg("Pick emojis from other Gryt servers they're on. Only while the server allows them at all.")),
    ("send_direct_messages", msg("Send direct messages"), msg("Open a conversation with another member, and post in one. Reading one they are already in is not gated on this.")),
    ("create_groups", msg("Create groups"), msg("Start a group conversation, or add somebody to one. Talking in one they're already in only needs Send direct messages.")),
    ("report_messages", msg("Report messages"), msg("Put a message in front of the moderators.")),
    ("use_link_previews", msg("See link previews"), msg("Have links in the channel unfurled. Off means plain links.")),
    ("mention_everyone", msg("Mention everyone"), msg("Ping @everyone, @here and any role. Without it, those go out as plain text and ping nobody. A role set so anyone can mention it still works.")),
    ("join_voice", msg("Join voice"), msg("Enter a voice channel.")),
    ("speak", msg("Speak"), msg("Be unmuted once in. Without it, they can listen.")),
    ("share_video", msg("Share video"), msg("Turn a camera on.")),
    ("share_screen", msg("Share screen"), msg("Start a screen share.")),
    ("open_private_browser", msg("Open a private browser"), msg("Open the server's browser with their own saved tabs, and choose who else can use it.")),
    ("open_public_browser", msg("Open a public browser"), msg("Open the server's browser for everyone in the channel who may join it.")),
    ("join_browser", msg("Join a browser"), msg("Watch a browser someone opened, and use it when they're let in. Without it, they only see that one is open.")),
    ("use_browser", msg("Click and type in a browser"), msg("Use the pages in a public browser. In a private one its owner decides, here and for the four below.")),
    ("navigate_browser", msg("Go to addresses"), msg("Use the address field, back, forward and reload in a public browser. Links in pages still work without it.")),
    ("manage_browser_tabs", msg("Manage browser tabs"), msg("Open, close, move and group the tabs in a public browser.")),
    ("edit_browser_favorites", msg("Edit browser favorites"), msg("Add and remove the favorites in a public browser.")),
    ("clear_browser_data", msg("Clear browser history and data"), msg("Clear the history of a public browser, and sign it out of every site.")),
    ("start_calls", msg("Start calls"), msg("Ring somebody in a direct message. Answering one is Join voice, so a role without this can still be called.")),
    ("change_nickname", msg("Change nickname"), msg("Rename themselves on this server.")),
    ("set_activity", msg("Set what you are doing"), msg("Write a line about themselves under their name, which everybody here reads. A plugin can write it for them.")),
    ("change_avatar", msg("Change avatar"), msg("Set or clear their own picture.")),
    ("upload_avatar_image", msg("Upload an avatar image"), msg("Use their own picture rather than an owl. Puts a file from them in front of everybody.")),
    ("upload_banner_image", msg("Upload a banner image"), msg("Put a picture across the top of their member card.")),
    ("view_members", msg("See the member list"), msg("Know who else is here.")),
    ("create_invite", msg("Create invites"), msg("Mint an invite code.")),
    ("manage_messages", msg("Manage messages"), msg("Delete somebody else's message.")),
    ("kick_members", msg("Kick members"), msg("Remove somebody, who may come back.")),
    ("ban_members", msg("Ban members"), msg("Remove somebody and keep them out.")),
    ("view_bans", msg("See the ban list"), msg("Read who is banned without being able to add to it.")),
    ("mute_members", msg("Mute members"), msg("Server mute, and time somebody out.")),
    ("deafen_members", msg("Deafen members"), msg("Decide what somebody may hear in voice.")),
    ("disconnect_members", msgc("permission", "Disconnect from voice"), msg("Pull somebody out of a voice channel.")),
    ("view_reports", msg("See reports"), msg("Read the reported-messages queue.")),
    ("manage_reports", msg("Handle reports"), msg("Act on what is in it.")),
    ("manage_join_requests", msg("Handle join requests"), msg("Let people in on a request-only server.")),
    ("manage_invites", msg("Manage invites"), msg("See and revoke every invite this server has issued.")),
    ("manage_channels", msg("Manage channels"), msg("Add, rename and remove channels.")),
    ("manage_sidebar", msg("Manage the sidebar"), msg("Separators, spacers, and what order things are in.")),
    ("manage_emojis", msg("Manage emojis"), msg("Upload, rename and delete custom emoji.")),
    ("manage_webhooks", msg("Manage webhooks"), msg("Create and revoke webhooks.")),
    ("view_audit_log", msg("View audit log"), msg("Read what moderators and admins have done.")),
    ("view_server_status", msg("See server status"), msg("Whether this server is running a current build.")),
    ("view_diagnostics", msg("See diagnostics"), msg("Who's in voice, their latency, and the voice server's numbers. What an AI helping debug this server reads.")),
    ("manage_roles", msg("Manage roles"), msg("Edit roles and hand them out. The keys to the building.")),
    ("manage_bots", msg("Manage bots"), msg("Answer bots at the door and decide what they may do.")),
    ("manage_server", msgc("permission", "Manage server"), msg("Name, description, icon, limits, join policy.")),
    ("replace_identity", msg("Replace an identity"), msg("Hand an existing membership to a different account. The most dangerous thing here.")),
];

pub static GROUPS: &[(Msg, Msg, &[&str])] = &[
    (msg("Text"), msg("Reading is a permission of its own — a role without it is here and cannot see the place."), &["read_messages", "send_messages", "edit_own_messages", "delete_own_messages", "attach_files", "add_reactions", "use_external_emojis", "send_direct_messages", "create_groups", "report_messages", "use_link_previews", "mention_everyone"]),
    (msg("Voice"), msg("Joining and speaking are separate, so a role can listen without being heard."), &["join_voice", "speak", "share_video", "share_screen", "open_private_browser", "open_public_browser", "join_browser", "use_browser", "navigate_browser", "manage_browser_tabs", "edit_browser_favorites", "clear_browser_data", "start_calls"]),
    (msg("Themselves and each other"), msg("What somebody may change about their own presence, and who they can see."), &["change_nickname", "set_activity", "change_avatar", "upload_avatar_image", "upload_banner_image", "view_members", "create_invite"]),
    (msg("Moderation"), msg("Acting on other people. All of these still refuse against an equal or higher role."), &["manage_messages", "kick_members", "ban_members", "view_bans", "mute_members", "deafen_members", "disconnect_members", "view_reports", "manage_reports", "manage_join_requests", "manage_invites"]),
    (msg("Administration"), msg("Changing the server itself."), &["manage_channels", "manage_sidebar", "manage_emojis", "manage_webhooks", "view_audit_log", "view_server_status", "view_diagnostics", "manage_roles", "manage_bots", "manage_server", "replace_identity"]),
];

pub fn label_for(id: &str) -> &str {
    LABELS
        .iter()
        .find(|(key, _, _)| *key == id)
        .map_or(id, |(_, label, _)| tr(*label))
}

pub fn describe(id: &str) -> (&str, &str) {
    LABELS
        .iter()
        .find(|(key, _, _)| *key == id)
        .map_or((id, ""), |(_, label, description)| (tr(*label), tr(*description)))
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
        assert_eq!(LABELS.len(), 54);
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
