//! `ServerConfirmDialogs`' member half: the disconnect, kick and ban dialogs, and the moderation
//! items `UserContextMenu` offers above them.

use crate::member_facts::RoleSummary;
use crate::server_roles::outranked;

pub const DISCONNECT: &str = "Disconnect";
pub const KICK: &str = "Kick";
pub const BAN: &str = "Ban";
pub const KICK_TEXT: &str = "They will be removed from the server and can rejoin later.";
pub const BAN_TEXT: &str = "They will be removed and cannot rejoin until the ban lifts.";
/// `ServerRolesTab`'s own two dialogs say it differently.
pub const ROLES_KICK_TEXT: &str = "They are disconnected and can join again straight away.";
pub const ROLES_BAN_TEXT: &str = "They are removed and cannot rejoin until the ban lifts.";
pub const REASON_LABEL: &str = "Reason (optional \u{2014} shown to them)";
pub const KICK_PLACEHOLDER: &str = "Spamming the general channel";
pub const BAN_PLACEHOLDER: &str = "Repeated harassment after a warning";
pub const REASON_MAX: usize = 200;
pub const DURATION: &str = "Duration";
pub const DELETE_CONTENT: &str = "Delete their messages and reactions";
pub const MESSAGES_STAY: &str = "Their messages stay. Unbanning restores access but never restores deleted messages, so this is the only chance to keep them.";
/// `banDuration`'s default when the dialog opens.
pub const DEFAULT_DURATION: usize = 4;

pub const FOLDER_MOVE_TITLE: &str = "Follow the folder's permissions?";
pub const FOLLOW_FOLDER: &str = "Follow folder";
pub const KEEP_ITS_OWN: &str = "Keep its own";

pub fn folder_move_text(channel: &str, folder: Option<&str>) -> String {
    let channel = if channel.is_empty() { "channel" } else { channel };
    match folder.filter(|f| !f.is_empty()) {
        Some(f) => format!("#{channel} has its own permissions. Replace them with the {f} folder's?"),
        None => format!("#{channel} has its own permissions. Replace them with the folder's?"),
    }
}

pub const DELETE: &str = "Delete";
pub const DELETE_ITEM_TEXT: &str = "This will remove this item from the sidebar. This action cannot be undone.";

/// `Delete channel?` for a channel, `Delete item?` for anything else.
pub fn delete_title(channel: bool) -> &'static str {
    if channel { "Delete channel?" } else { "Delete item?" }
}

/// A channel with no name it can be found by reads as "this channel".
pub fn delete_channel_text(name: &str) -> String {
    let name = if name.is_empty() { "this channel" } else { name };
    format!("This will permanently delete the channel \"{name}\" and all associated data. This action cannot be undone.")
}

pub fn disconnect_title(name: &str) -> String {
    format!("Disconnect {name}?")
}

pub fn disconnect_text(name: &str) -> String {
    format!("This will disconnect {name} from the voice channel.")
}

pub fn kick_title(name: &str) -> String {
    format!("Kick {name}?")
}

pub fn ban_title(name: &str) -> String {
    format!("Ban {name}?")
}

/// "Type <name> to confirm", with the name the part drawn in bold.
pub fn phrase_label(name: &str) -> [String; 3] {
    ["Type ".into(), name.into(), " to confirm".into()]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Disconnect,
    Mute { muted: bool },
    Deafen { deafened: bool },
    Kick,
    Ban,
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::Disconnect => "Disconnect from voice",
            Item::Mute { muted: false } => "Server mute",
            Item::Mute { muted: true } => "Remove server mute",
            Item::Deafen { deafened: false } => "Server deafen",
            Item::Deafen { deafened: true } => "Remove server deafen",
            Item::Kick => "Kick from server",
            Item::Ban => "Ban from server",
        }
    }

    pub fn danger(self) -> bool {
        matches!(self, Item::Disconnect | Item::Kick | Item::Ban)
    }
}

pub struct Input<'a> {
    pub is_self: bool,
    pub in_voice: bool,
    pub server_muted: bool,
    pub server_deafened: bool,
    pub permissions: &'a [String],
    pub roles: &'a [RoleSummary],
    pub my_role: Option<&'a str>,
    pub their_roles: &'a [String],
}

/// What comes after the volume: Disconnect in a group of its own, then the moderator's group,
/// mute and deafen before kick and ban. Rank decides who may be acted on, permissions what.
pub fn items(i: &Input) -> (Option<Item>, Vec<Item>, Vec<Item>) {
    let has = |p: &str| i.permissions.iter().any(|x| x == p);
    let disconnect = (!i.is_self && i.in_voice && has("disconnect_members")).then_some(Item::Disconnect);
    let over = !i.is_self && outranked(i.roles, i.my_role, i.their_roles);
    let mut voice = Vec::new();
    let mut removal = Vec::new();
    if over && has("mute_members") {
        voice.push(Item::Mute { muted: i.server_muted });
    }
    if over && has("deafen_members") {
        voice.push(Item::Deafen { deafened: i.server_deafened });
    }
    if over && has("kick_members") {
        removal.push(Item::Kick);
    }
    if over && has("ban_members") {
        removal.push(Item::Ban);
    }
    (disconnect, voice, removal)
}

/// `reason?.trim() || undefined`.
pub fn reason(text: &str) -> Option<String> {
    Some(text.trim()).filter(|r| !r.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roles() -> Vec<RoleSummary> {
        [("owner", 100), ("admin", 80), ("member", 10)]
            .into_iter()
            .map(|(id, rank)| RoleSummary { id: id.into(), name: id.into(), rank })
            .collect()
    }

    fn perms(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| (*p).to_string()).collect()
    }

    #[test]
    fn an_admin_over_a_member_in_voice_gets_every_item() {
        let (roles, p, theirs) = (roles(), perms(&["disconnect_members", "mute_members", "deafen_members", "kick_members", "ban_members"]), perms(&["member"]));
        let i = Input { is_self: false, in_voice: true, server_muted: true, server_deafened: false, permissions: &p, roles: &roles, my_role: Some("admin"), their_roles: &theirs };
        let (d, voice, removal) = items(&i);
        assert_eq!(d.map(Item::label), Some("Disconnect from voice"));
        assert_eq!(voice.iter().map(|x| x.label()).collect::<Vec<_>>(), ["Remove server mute", "Server deafen"]);
        assert_eq!(removal.iter().map(|x| x.label()).collect::<Vec<_>>(), ["Kick from server", "Ban from server"]);
    }

    #[test]
    fn rank_and_permission_each_take_items_away() {
        let (roles, p, theirs) = (roles(), perms(&["disconnect_members", "kick_members"]), perms(&["owner"]));
        let i = Input { is_self: false, in_voice: false, server_muted: false, server_deafened: false, permissions: &p, roles: &roles, my_role: Some("admin"), their_roles: &theirs };
        assert_eq!(items(&i), (None, vec![], vec![]));
        let theirs = perms(&["member"]);
        let i = Input { their_roles: &theirs, ..i };
        assert_eq!(items(&i), (None, vec![], vec![Item::Kick]));
        let i = Input { is_self: true, in_voice: true, ..i };
        assert_eq!(items(&i), (None, vec![], vec![]));
    }

    #[test]
    fn wording_and_reason() {
        assert_eq!(disconnect_title("Echo"), "Disconnect Echo?");
        assert_eq!(disconnect_text("Echo"), "This will disconnect Echo from the voice channel.");
        assert_eq!(ban_title("Echo"), "Ban Echo?");
        assert_eq!(folder_move_text("design", Some("Build log")), "#design has its own permissions. Replace them with the Build log folder's?");
        assert_eq!(folder_move_text("", None), "#channel has its own permissions. Replace them with the folder's?");
        assert_eq!(delete_title(false), "Delete item?");
        assert_eq!(delete_channel_text(""), "This will permanently delete the channel \"this channel\" and all associated data. This action cannot be undone.");
        assert_eq!(reason("  "), None);
        assert_eq!(reason(" spam "), Some("spam".into()));
        assert_eq!(crate::member_facts::BAN_DURATIONS[DEFAULT_DURATION].0, "permanent");
    }
}
