//! What a DM on MLS says about itself: `mlsNotice` and `sendFailure` from `timeline.ts`,
//! `removedHereLine` and `localHistoryProblemText`. The desktop is always "this device".

/// `ConversationProblems.lost`: why this device is out of a conversation's group.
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
    /// The driver's reason, as `on_group_lost` gives it.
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

/// `ConversationProblems`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems {
    pub undecryptable: u32,
    pub lost: Option<Lost>,
}

/// What the button under the line does. `Ask` is `requestAdd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Ask,
    RemoveDevices,
    /// "Ask {peer} for their copy": `askTheirCopy`.
    AskCopy,
    /// "Compare codes" or "Show code": `CompareCodesDialog`.
    Compare,
}

pub fn removed_here_line(signed_in: bool) -> String {
    let again = if signed_in { "To set it up again, sign out and sign back in." } else { "To set it up again, restore your identity from its recovery key." };
    format!("This device was removed from encrypted DMs on this server. {again}")
}

/// `mlsNotice` for a DM on MLS. `refused` is the driver's reason when it won't send.
pub fn notice(refused: Option<&str>, problems: &Problems, peer: &str, peer_key_changed: bool, signed_in: bool) -> Option<String> {
    if problems.lost == Some(Lost::DeviceRemoved) {
        return Some(removed_here_line(signed_in));
    }
    match refused {
        Some("peer_left_mls") => return Some(format!("Can't send. {peer}'s app stopped using end-to-end encryption here.")),
        Some("server_dropped_mls") => return Some("Can't send. This server stopped supporting end-to-end encryption.".into()),
        _ => {}
    }
    if refused.is_none() && peer_key_changed {
        return Some(format!("{peer} has a new key, usually from a new phone or computer. Before you reply, compare codes with them on a call or in person."));
    }
    let line = match problems.lost {
        Some(Lost::TooManyDevices) => "This device can't use encrypted DMs here because your account has the most devices allowed. Remove the ones you no longer use.".into(),
        Some(Lost::OtherIdentity) => "This device has a different key on this server than your account. Use your account's key here and approve it on one of your other devices, or link this device from one of them.".into(),
        Some(Lost::NotAdded) => format!("This device is new to your chat with {peer}. {peer}'s app or another of your devices adds it by itself the next time one of them is open. Until then, what you write here waits and goes out on its own."),
        Some(Lost::Removed) => format!("This device was taken out of your chat with {peer}. Ask to be added again, and {peer}'s app or another of your devices adds it back."),
        Some(_) => "This device lost track of this conversation's encryption, so new messages won't show here until it rejoins.".into(),
        None if refused.is_some() => "Can't send yet. This device isn't set up for end-to-end encryption here.".into(),
        None if problems.undecryptable > 0 => {
            let n = problems.undecryptable;
            let (what, it) = if n == 1 { ("message", "it") } else { ("messages", "them") };
            format!("{n} {what} couldn't be opened on this device. {peer} has {it} and can send you a copy.")
        }
        None => return None,
    };
    Some(line)
}

/// The buttons under the line, as `actions` in `useMlsConversation` gives them. Asking for
/// their copy and linking this device wait on own devices (GRYT-2245).
pub fn actions(problems: &Problems, peer: &str, key_changed: bool) -> Vec<(String, Action)> {
    let one = |label: &str, a| vec![(label.to_string(), a)];
    // `noticeActions`: a changed key comes first, and a device not added yet can show its code.
    if key_changed {
        return one("Compare codes", Action::Compare);
    }
    match problems.lost {
        None if problems.undecryptable > 0 => vec![(format!("Ask {peer} for their copy"), Action::AskCopy)],
        Some(Lost::NotAdded) => vec![("Show code".to_string(), Action::Compare), ("Ask again".to_string(), Action::Ask)],
        Some(Lost::Removed) => one("Ask to be added again", Action::Ask),
        Some(Lost::OutOfSync | Lost::Gap) => one("Rejoin", Action::Ask),
        Some(Lost::TooManyDevices) => one("Remove unused devices", Action::RemoveDevices),
        _ => Vec::new(),
    }
}

/// After asking: when the copy comes.
pub fn asked_text(peer: &str) -> String {
    format!("Asked {peer}. Their copy comes in the next time their app is open.")
}

/// `showHistoryAsk`'s card, on the side that has the messages.
pub fn ask_card_text(peer: &str) -> String {
    format!("{peer} is missing messages from your chat. Their device can\u{2019}t open what was sent before it joined. You can send them your copy. It\u{2019}s encrypted to them, like any message.")
}

pub fn sent_copy_text(peer: &str, n: usize) -> String {
    format!("Sent {peer} your copy: {n} message{}", if n == 1 { "" } else { "s" })
}

/// `sendFailure` for the desktop.
pub fn send_failure(code: &str) -> String {
    const TRY_AGAIN: &str = "It's back in the message box. Press Send to try again.";
    match code {
        "unexpected_member" => format!("Not sent. Someone in this chat has a key this device doesn't know, so Gryt won't send it to them. If you just linked this device, restart Gryt. {TRY_AGAIN}"),
        "device_removed" => "Not sent. This device was removed from encrypted messages on this server.".into(),
        "peer_unverified" => "Not sent. Their key isn't trusted on this device yet. Compare codes with them, then send it again.".into(),
        "other_identity" => "Not sent. This device needs to be linked to your account's key first.".into(),
        "waiting_for_welcome" => "Not sent. This device still isn't in this chat after half an hour. It's back in the message box to send once the other person or another of your devices has been online.".into(),
        _ => {
            let why = match code {
                "offline" | "gave_up" => "The server didn't answer in time.",
                "stopped" => "The connection to the server closed.",
                "refused" => "The server turned it down.",
                "commit_retries" => "Other devices kept changing this chat at the same time.",
                "not_in_group" => "This device hasn't been added to this chat yet.",
                "no_device" => "Encrypted messages haven't started on this device yet.",
                "too_many_attachments" => "That's more files than one message can carry.",
                _ => "Something went wrong while encrypting it.",
            };
            format!("Not sent. {why} {TRY_AGAIN}")
        }
    }
}

/// `localHistoryProblemText`, for an archive that's there and won't open.
pub const LOCAL_HISTORY_PROBLEM: &str = "Gryt couldn't open your local history on this device.";
pub const CLEAR_LOCAL_HISTORY: &str = "Clear local history on this device";
pub const CLEAR_CONFIRM_TITLE: &str = "Clear local history on this device?";
/// Gryt's text also says the keys go. Here only the archive does, and new messages keep coming.
pub const CLEAR_CONFIRM_TEXT: &str = "Messages this device already decrypted will be gone for good. New messages still arrive here.";

#[cfg(test)]
mod tests {
    use super::*;

    fn lost(l: Lost) -> Problems {
        Problems { undecryptable: 0, lost: Some(l) }
    }

    #[test]
    fn says_what_gryt_says_in_its_order() {
        assert_eq!(notice(None, &Problems::default(), "Ada", false, false), None);
        assert_eq!(notice(None, &Problems { undecryptable: 2, lost: None }, "Ada", false, false).unwrap(), "2 messages couldn't be opened on this device. Ada has them and can send you a copy.");
        assert_eq!(notice(None, &Problems { undecryptable: 1, lost: None }, "Ada", false, false).unwrap(), "1 message couldn't be opened on this device. Ada has it and can send you a copy.");
        // A lost group says more than unreadable messages, and a removed device more than both.
        assert!(notice(None, &Problems { undecryptable: 3, lost: Some(Lost::Removed) }, "Ada", false, false).unwrap().starts_with("This device was taken out of your chat with Ada."));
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
        assert_eq!(actions(&Problems { undecryptable: 2, lost: None }, "Ada", false), vec![("Ask Ada for their copy".to_string(), Action::AskCopy)]);
        assert_eq!(Lost::from_reason("whatever"), Lost::OutOfSync);
        assert!(send_failure("refused").starts_with("Not sent. The server turned it down."));
    }
}
