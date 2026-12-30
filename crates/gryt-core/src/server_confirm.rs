use crate::lang::{Msg, msg, tr};
use crate::trf;
use crate::member_facts::RoleSummary;
use crate::server_roles::outranked;

pub const DISCONNECT: Msg = msg("Disconnect");
pub const KICK: Msg = msg("Kick");
pub const BAN: Msg = msg("Ban");
pub const KICK_TEXT: Msg = msg("They will be removed from the server and can rejoin later.");
pub const BAN_TEXT: Msg = msg("They will be removed and cannot rejoin until the ban lifts.");
pub const ROLES_KICK_TEXT: Msg = msg("They are disconnected and can join again straight away.");
pub const ROLES_BAN_TEXT: Msg = msg("They are removed and cannot rejoin until the ban lifts.");
pub const MAKE_OWNER: Msg = msg("Make owner");
pub const MAKE_OWNER_TEXT: Msg = msg("They can do everything you can, except add or remove owners. Only you can take it back.");
pub const REASON_LABEL: Msg = msg("Reason (optional \u{2014} shown to them)");
pub const KICK_PLACEHOLDER: Msg = msg("Spamming the general channel");
pub const BAN_PLACEHOLDER: Msg = msg("Repeated harassment after a warning");
pub const REASON_MAX: usize = 200;
pub const DURATION: Msg = msg("Duration");
pub const DELETE_CONTENT: Msg = msg("Delete their messages and reactions");
pub const MESSAGES_STAY: Msg = msg("Their messages stay. Unbanning restores access but never restores deleted messages, so this is the only chance to keep them.");
pub const DEFAULT_DURATION: usize = 4;

pub const FOLDER_MOVE_TITLE: Msg = msg("Follow the folder's permissions?");
pub const FOLLOW_FOLDER: Msg = msg("Follow folder");
pub const KEEP_ITS_OWN: Msg = msg("Keep its own");

pub fn folder_move_text(channel: &str, folder: Option<&str>) -> String {
    let channel = if channel.is_empty() { tr("channel") } else { channel };
    match folder.filter(|f| !f.is_empty()) {
        Some(f) => trf!("#{channel} has its own permissions. Replace them with the {folder} folder's?", channel, folder = f),
        None => trf!("#{channel} has its own permissions. Replace them with the folder's?", channel),
    }
}

pub const DELETE: Msg = msg("Delete");
pub const DELETE_ITEM_TEXT: Msg = msg("This will remove this item from the sidebar. This action cannot be undone.");

pub fn delete_title(channel: bool) -> &'static str {
    if channel { tr("Delete channel?") } else { tr("Delete item?") }
}

pub fn delete_channel_text(name: &str) -> String {
    let name = if name.is_empty() { tr("this channel") } else { name };
    trf!("This will permanently delete the channel \"{name}\" and all associated data. This action cannot be undone.", name)
}

pub fn disconnect_title(name: &str) -> String {
    trf!("Disconnect {name}?", name)
}

pub fn disconnect_text(name: &str) -> String {
    trf!("This will disconnect {name} from the voice channel.", name)
}

pub fn owner_title(name: &str) -> String {
    trf!("Make {name} an owner?", name)
}

pub fn kick_title(name: &str) -> String {
    trf!("Kick {name}?", name)
}

pub fn ban_title(name: &str) -> String {
    trf!("Ban {name}?", name)
}

pub fn phrase_label(name: &str) -> (String, Vec<std::ops::Range<usize>>) {
    crate::spans!("Type {name} to confirm", name)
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
            Item::Disconnect => tr("Disconnect from voice"),
            Item::Mute { muted: false } => tr("Server mute"),
            Item::Mute { muted: true } => tr("Remove server mute"),
            Item::Deafen { deafened: false } => tr("Server deafen"),
            Item::Deafen { deafened: true } => tr("Remove server deafen"),
            Item::Kick => tr("Kick from server"),
            Item::Ban => tr("Ban from server"),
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
