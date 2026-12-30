use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::member_keys::MemberKeyState;
use crate::peer_pins::Decision;
use crate::trf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    Removed,
    OutOfSync,
    Gap,
    NotAdded,
    OtherIdentity,
    TooManyDevices,
    DeviceRemoved,
}

impl Lost {
    pub fn from_reason(reason: &str) -> Lost {
        match reason {
            "removed" => Lost::Removed,
            "gap" => Lost::Gap,
            "not_added" => Lost::NotAdded,
            "other_identity" => Lost::OtherIdentity,
            "too_many_devices" => Lost::TooManyDevices,
            "device_removed" => Lost::DeviceRemoved,
            _ => Lost::OutOfSync,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems {
    pub undecryptable: u32,
    pub lost: Option<Lost>,
    pub held: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Ask,
    RemoveDevices,
    AskCopy,
    Compare,
}

pub fn removed_here_line(signed_in: bool) -> String {
    let again = if signed_in { tr("To set it up again, sign out and sign back in.") } else { tr("To set it up again, restore your identity from its recovery key.") };
    format!("{} {again}", tr("This device was removed from encrypted DMs on this server."))
}

pub fn notice(refused: Option<&str>, problems: &Problems, peer: &str, peer_key_changed: bool, signed_in: bool) -> Option<String> {
    if problems.lost == Some(Lost::DeviceRemoved) {
        return Some(removed_here_line(signed_in));
    }
    match refused {
        Some("peer_left_mls") => return Some(trf!("Can't send. {peer}'s app stopped using end-to-end encryption here.", peer)),
        Some("server_dropped_mls") => return Some(tr("Can't send. This server stopped supporting end-to-end encryption.").into()),
        _ => {}
    }
    if refused.is_none() && peer_key_changed {
        return Some(trf!("{peer} has a new key, usually from a new phone or computer. Before you reply, compare codes with them on a call or in person.", peer));
    }
    let line = match problems.lost {
        Some(Lost::TooManyDevices) => tr("This device can't use encrypted DMs here because your account has the most devices allowed. Remove the ones you no longer use.").into(),
        Some(Lost::OtherIdentity) => tr("This device has a different key on this server than your account. Use your account's key here and approve it on one of your other devices, or link this device from one of them.").into(),
        Some(Lost::NotAdded) => trf!("This device is new to your chat with {peer}. {peer}'s app or another of your devices adds it by itself the next time one of them is open. Until then, what you write here waits and goes out on its own.", peer),
        Some(Lost::Removed) => trf!("This device was taken out of your chat with {peer}. Ask to be added again, and {peer}'s app or another of your devices adds it back.", peer),
        Some(_) => tr("This device lost track of this conversation's encryption, so new messages won't show here until it rejoins.").into(),
        None if refused.is_some() => tr("Can't send yet. This device isn't set up for end-to-end encryption here.").into(),
        None if problems.undecryptable > 0 => {
            let n = problems.undecryptable;
            trn!(n, "{count} message couldn't be opened on this device. {peer} has it and can send you a copy.", "{count} messages couldn't be opened on this device. {peer} has them and can send you a copy.", peer)
        }
        None if problems.held > 0 => {
            let n = problems.held;
            trn!(n, "{count} message is waiting until this device can check who sent it.", "{count} messages are waiting until this device can check who sent them.")
        }
        None => return None,
    };
    Some(line)
}

pub fn key_conflict_line(peer: &str) -> String {
    trf!("Another member on this server shows the same key as {peer}, so this app won't trust it for either. Compare codes with {peer} on a call or in person.", peer)
}

pub fn dm_line(key: Option<&MemberKeyState>, problems: &Problems, peer: &str) -> Option<(String, Vec<(String, Action)>)> {
    let changed = key.is_some_and(|k| matches!(k.decision, Decision::Changed { .. }));
    let conflict = key.is_some_and(MemberKeyState::key_conflict);
    let text = if conflict { key_conflict_line(peer) } else { notice(None, problems, peer, changed, false)? };
    Some((text, actions(problems, peer, changed || conflict)))
}

pub fn actions(problems: &Problems, peer: &str, key_changed: bool) -> Vec<(String, Action)> {
    let one = |label: &str, a| vec![(label.to_string(), a)];
    if key_changed {
        return one(tr("Compare codes"), Action::Compare);
    }
    match problems.lost {
        None if problems.undecryptable > 0 => vec![(trf!("Ask {peer} for their copy", peer), Action::AskCopy)],
        Some(Lost::NotAdded) => vec![(tr("Show code").to_string(), Action::Compare), (tr("Ask again").to_string(), Action::Ask)],
        Some(Lost::Removed) => one(tr("Ask to be added again"), Action::Ask),
        Some(Lost::OutOfSync | Lost::Gap) => one(tr("Rejoin"), Action::Ask),
        Some(Lost::TooManyDevices) => one(tr("Remove unused devices"), Action::RemoveDevices),
        _ => Vec::new(),
    }
}

pub fn asked_text(peer: &str) -> String {
    trf!("Asked {peer}. Their copy comes in the next time their app is open.", peer)
}

pub fn ask_card_text(peer: &str) -> String {
    trf!("{peer} is missing messages from your chat. Their device can\u{2019}t open what was sent before it joined. You can send them your copy. It\u{2019}s encrypted to them, like any message.", peer)
}

pub fn sent_copy_text(peer: &str, n: usize) -> String {
    trn!(n, "Sent {peer} your copy: {count} message", "Sent {peer} your copy: {count} messages", peer)
}

pub fn send_failure(code: &str) -> String {
    let (said, back) = failure(code);
    if back { format!("{said} {}", tr("It's back in the message box. Press Send to try again.")) } else { said }
}

// For an import, where nothing goes back in the message box.
pub fn import_failure(code: &str) -> String {
    failure(code).0
}

fn failure(code: &str) -> (String, bool) {
    let said: String = match code {
        "unexpected_member" => return (tr("Not sent. Someone in this chat has a key this device doesn't know, so Gryt won't send it to them. If you just linked this device, restart Gryt.").into(), true),
        "device_removed" => tr("Not sent. This device was removed from encrypted messages on this server.").into(),
        "request_waiting" => crate::lang::tr("Not sent. You can write more once they accept your message.").into(),
        "request_text_only" => crate::lang::tr("Not sent. You can send files once they accept your message.").into(),
        "request_too_long" => crate::lang::tr("Not sent. That’s too long for a first message.").into(),
        "too_many_requests" => crate::lang::tr("Not sent. You’ve written to a lot of new people today. Try again tomorrow.").into(),
        "peer_unverified" => tr("Not sent. Their key isn't trusted on this device yet. Compare codes with them, then send it again.").into(),
        "other_identity" => tr("Not sent. This device needs to be linked to your account's key first.").into(),
        "waiting_for_welcome" => tr("Not sent. This device still isn't in this chat after half an hour. It's back in the message box to send once the other person or another of your devices has been online.").into(),
        _ => {
            let why = match code {
                "offline" | "gave_up" => tr("The server didn't answer in time."),
                "stopped" => tr("The connection to the server closed."),
                "refused" => tr("The server turned it down."),
                "commit_retries" => tr("Other devices kept changing this chat at the same time."),
                "not_in_group" => tr("This device hasn't been added to this chat yet."),
                "no_device" => tr("Encrypted messages haven't started on this device yet."),
                "too_many_attachments" => tr("That's more files than one message can carry."),
                _ => tr("Something went wrong while encrypting it."),
            };
            return (format!("{} {why}", tr("Not sent.")), true);
        }
    };
    (said, false)
}

pub const LOCAL_HISTORY_PROBLEM: Msg = msg("Gryt couldn't open your local history on this device.");
pub const CLEAR_LOCAL_HISTORY: Msg = msg("Clear local history on this device");
pub const CLEAR_CONFIRM_TITLE: Msg = msg("Clear local history on this device?");
pub const CLEAR_CONFIRM_TEXT: Msg = msg("Messages this device already decrypted will be gone for good. New messages still arrive here.");

#[cfg(test)]
mod tests {
    use super::*;

    fn lost(l: Lost) -> Problems {
        Problems { lost: Some(l), ..Default::default() }
    }

    #[test]
    fn says_what_gryt_says_in_its_order() {
        assert_eq!(notice(None, &Problems::default(), "Ada", false, false), None);
        assert_eq!(notice(None, &Problems { held: 1, ..Default::default() }, "Ada", false, false).unwrap(), "1 message is waiting until this device can check who sent it.");
        assert_eq!(notice(None, &Problems { undecryptable: 2, ..Default::default() }, "Ada", false, false).unwrap(), "2 messages couldn't be opened on this device. Ada has them and can send you a copy.");
        assert_eq!(notice(None, &Problems { undecryptable: 1, ..Default::default() }, "Ada", false, false).unwrap(), "1 message couldn't be opened on this device. Ada has it and can send you a copy.");
        assert!(notice(None, &Problems { undecryptable: 3, lost: Some(Lost::Removed), ..Default::default() }, "Ada", false, false).unwrap().starts_with("This device was taken out of your chat with Ada."));
        assert!(notice(Some("no_own_device"), &lost(Lost::DeviceRemoved), "Ada", false, true).unwrap().ends_with("sign out and sign back in."));
        assert_eq!(notice(Some("no_own_device"), &Problems::default(), "Ada", false, false).unwrap(), "Can't send yet. This device isn't set up for end-to-end encryption here.");
        assert!(notice(None, &Problems::default(), "Ada", true, false).unwrap().starts_with("Ada has a new key"));
    }

    #[test]
    fn offers_what_gryt_offers() {
        assert_eq!(actions(&lost(Lost::Gap), "Ada", false), vec![("Rejoin".to_string(), Action::Ask)]);
        assert_eq!(actions(&lost(Lost::NotAdded), "Ada", false), vec![("Show code".to_string(), Action::Compare), ("Ask again".to_string(), Action::Ask)]);
        assert_eq!(actions(&Problems::default(), "Ada", true), vec![("Compare codes".to_string(), Action::Compare)]);
        assert!(actions(&lost(Lost::DeviceRemoved), "Ada", false).is_empty());
        assert_eq!(actions(&Problems { undecryptable: 2, ..Default::default() }, "Ada", false), vec![("Ask Ada for their copy".to_string(), Action::AskCopy)]);
        assert_eq!(Lost::from_reason("whatever"), Lost::OutOfSync);
        assert!(send_failure("refused").starts_with("Not sent. The server turned it down."));
    }
}
