use crate::lang::{Msg, msg, tr};
use crate::friend_list::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    EditProfile,
    Message,
    Friend(&'static str, &'static str),
    Mention,
    CopyId,
    Block,
    Unblock,
    Report,
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::EditProfile => tr("Edit Profile"),
            Item::Message => tr("Message"),
            Item::Friend(_, label) => label,
            Item::Mention => tr("Mention"),
            Item::CopyId => tr("Copy ID"),
            Item::Block => tr("Block"),
            Item::Unblock => tr("Unblock"),
            Item::Report => tr("Report"),
        }
    }

    pub fn danger(self) -> bool {
        matches!(self, Item::Block | Item::Report)
    }
}

pub const COPIED: Msg = msg("Copied user ID");
pub const VOLUME: Msg = msg("Volume");
pub const RESET_VOLUME: Msg = msg("Reset volume");

pub fn friend_step(state: State) -> Option<Item> {
    match state {
        State::None => Some(Item::Friend("request", tr("Add friend"))),
        State::Incoming => Some(Item::Friend("accept", tr("Accept friend request"))),
        State::Outgoing => Some(Item::Friend("cancel", tr("Cancel friend request"))),
        State::Friend | State::Unconfirmed => None,
    }
}

pub struct Input {
    pub is_self: bool,
    pub can_message: bool,
    pub friend: State,
    pub blocked: bool,
    pub can_report: bool,
}

pub fn items(i: &Input) -> Vec<Item> {
    if i.is_self {
        return vec![Item::EditProfile, Item::CopyId];
    }
    let mut out = Vec::new();
    if i.can_message {
        out.push(Item::Message);
    }
    out.extend(friend_step(i.friend));
    out.push(Item::Mention);
    out.push(Item::CopyId);
    out.push(if i.blocked { Item::Unblock } else { Item::Block });
    if i.can_report {
        out.push(Item::Report);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(friend: State, blocked: bool) -> Input {
        Input { is_self: false, can_message: true, friend, blocked, can_report: true }
    }

    #[test]
    fn someone_else_in_order() {
        let got: Vec<_> = items(&other(State::None, false)).into_iter().map(Item::label).collect();
        assert_eq!(got, ["Message", "Add friend", "Mention", "Copy ID", "Block", "Report"]);
    }

    #[test]
    fn a_friend_gets_no_step_and_blocked_reads_unblock() {
        let got: Vec<_> = items(&other(State::Friend, true)).into_iter().map(Item::label).collect();
        assert_eq!(got, ["Message", "Mention", "Copy ID", "Unblock", "Report"]);
        assert!(!Item::Unblock.danger());
    }

    #[test]
    fn yourself() {
        let me = Input { is_self: true, can_message: true, friend: State::None, blocked: false, can_report: true };
        assert_eq!(items(&me), [Item::EditProfile, Item::CopyId]);
    }
}
