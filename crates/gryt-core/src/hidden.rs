//! `hiddenConversations.tsx`: conversations taken out of this device's
//! Messages list.
//!
//! Per device and per account, and never sent anywhere — the server let go of
//! this in GRYT-1379. The web client keeps the map in `localStorage` under
//! `gryt:hiddenConversations:<host>:<serverUserId>`; this POC holds it in
//! memory, the same as the dismissed security notices, so a hidden row is
//! back on the next run. That is how a device with no storage behaves there
//! too: nothing hidden draws every conversation, which is the safe way to be
//! wrong.

use std::collections::BTreeMap;

/// Conversation id to the moment it was hidden, in epoch milliseconds.
pub type HiddenAt = BTreeMap<String, i64>;

/// The key the web client stores under. Kept so the two agree on what one
/// account's list is, and because host and account together are the key:
/// two people sharing a device do not share a list, and the same nickname on
/// two servers is still two rows.
pub fn storage_key(host: &str, server_user_id: &str) -> String {
    format!("gryt:hiddenConversations:{host}:{server_user_id}")
}

/// Takes a conversation out of the list. Returns whether anything moved.
pub fn hide(held: &mut HiddenAt, conversation_id: &str, at: i64) -> bool {
    if held.get(conversation_id) == Some(&at) {
        return false;
    }
    held.insert(conversation_id.to_string(), at);
    true
}

/// Puts it back, by hand or because a message brought it back.
pub fn show(held: &mut HiddenAt, conversation_id: &str) -> bool {
    held.remove(conversation_id).is_some()
}

/// Whether a message landed after it was hidden, read off the list the server
/// already sends.
///
/// Clamped to now, or a clock that went back hides it for good.
pub fn is_back_from_hiding(hidden_at: i64, last_message_at: Option<&str>, now: i64) -> bool {
    let Some(stamp) = last_message_at else { return false };
    let Some(wrote) = crate::protocol::iso_to_ms(stamp) else { return false };
    wrote > hidden_at.min(now)
}

/// Whether this device is holding this conversation back at the moment.
pub fn is_hidden(
    held: &HiddenAt,
    conversation_id: &str,
    last_message_at: Option<&str>,
    now: i64,
) -> bool {
    let Some(at) = held.get(conversation_id).copied() else { return false };
    !is_back_from_hiding(at, last_message_at, now)
}

/// One row the Messages list is deciding about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub host: String,
    pub conversation_id: String,
    pub last_message_at: Option<String>,
}

/// The two lists, and the ones to forget about.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Split {
    /// The rows the list draws, in the order they came in.
    pub listed: Vec<Entry>,
    /// The rows under the Hidden toggle, same order.
    pub hidden: Vec<Entry>,
    /// Hidden ones a message brought back. Their stored entries can go.
    pub returned: Vec<Entry>,
}

/// Splits what the directory holds into the two lists.
///
/// Pure, so the ones that came back are forgotten after the draw rather than
/// during it: the web client does that in an effect, and a render that writes
/// to the store there loops.
pub fn split<'a, F>(entries: &[Entry], hidden_at_for: F, now: i64) -> Split
where
    F: Fn(&str) -> &'a HiddenAt,
{
    let mut out = Split::default();
    for entry in entries {
        let Some(at) = hidden_at_for(&entry.host)
            .get(&entry.conversation_id)
            .copied()
        else {
            out.listed.push(entry.clone());
            continue;
        };
        if is_back_from_hiding(at, entry.last_message_at.as_deref(), now) {
            out.listed.push(entry.clone());
            out.returned.push(entry.clone());
            continue;
        }
        out.hidden.push(entry.clone());
    }
    out
}

/// `ConfirmDialog`'s words, as `useConfirmHide` writes them. The title takes
/// the conversation's name, or stands in for it when there is none.
pub fn confirm_title(name: Option<&str>) -> String {
    format!("Hide {}?", name.unwrap_or("this conversation"))
}

pub const CONFIRM_BODY: &str = "It moves to Hidden at the bottom of your list, on this device only. Nothing is deleted, and a new message brings it back.";

pub const CONFIRM_LABEL: &str = "Hide";

/// Long enough to notice what happened and reach for Undo, short enough that
/// it is gone before the next thing you do.
pub const UNDO_MS: u64 = 5_000;

/// The toast's line.
pub fn hid_line(name: &str) -> String {
    format!("Hid {name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noon on a Monday, and the stamps around it, so a test reads as dates
    /// rather than as epoch arithmetic.
    const NOON: &str = "2026-11-09T12:00:00.000Z";
    const BEFORE: &str = "2026-11-09T11:00:00.000Z";
    const AFTER: &str = "2026-11-09T13:00:00.000Z";
    const TOMORROW: &str = "2026-11-10T12:00:00.000Z";

    fn ms(stamp: &str) -> i64 {
        crate::protocol::iso_to_ms(stamp).expect("a stamp")
    }

    fn entry(id: &str, last: Option<&str>) -> Entry {
        Entry {
            host: "gryt.chat".into(),
            conversation_id: id.into(),
            last_message_at: last.map(str::to_string),
        }
    }

    #[test]
    fn hiding_twice_at_the_same_moment_changes_nothing() {
        let mut held = HiddenAt::new();
        assert!(hide(&mut held, "c1", ms(NOON)));
        assert!(!hide(&mut held, "c1", ms(NOON)));
        assert!(hide(&mut held, "c1", ms(NOON) + 1));
    }

    #[test]
    fn showing_one_that_was_never_hidden_changes_nothing() {
        let mut held = HiddenAt::new();
        assert!(!show(&mut held, "c1"));
        hide(&mut held, "c1", ms(NOON));
        assert!(show(&mut held, "c1"));
    }

    #[test]
    fn a_message_after_it_was_hidden_brings_it_back() {
        assert!(is_back_from_hiding(ms(NOON), Some(AFTER), ms(TOMORROW)));
        assert!(!is_back_from_hiding(ms(NOON), Some(BEFORE), ms(TOMORROW)));
    }

    #[test]
    fn no_message_and_an_unparseable_one_both_stay_hidden() {
        assert!(!is_back_from_hiding(ms(NOON), None, ms(NOON)));
        assert!(!is_back_from_hiding(ms(NOON), Some("not a date"), ms(NOON)));
    }

    #[test]
    fn a_clock_that_went_back_does_not_hide_it_for_good() {
        // Hidden with a stamp a day ahead, then the clock is corrected. The
        // clamp to `now` means a message written since still brings it back.
        assert!(is_back_from_hiding(ms(TOMORROW), Some(AFTER), ms(NOON)));
    }

    #[test]
    fn the_split_sorts_three_ways_and_keeps_the_order() {
        let mut held = HiddenAt::new();
        hide(&mut held, "quiet", ms(NOON));
        hide(&mut held, "noisy", ms(NOON));
        let rows = vec![
            entry("open", None),
            entry("quiet", None),
            entry("noisy", Some(AFTER)),
        ];
        let out = split(&rows, |_| &held, ms(TOMORROW));
        assert_eq!(ids(&out.listed), vec!["open", "noisy"]);
        assert_eq!(ids(&out.hidden), vec!["quiet"]);
        assert_eq!(ids(&out.returned), vec!["noisy"]);
    }

    fn ids(rows: &[Entry]) -> Vec<&str> {
        rows.iter().map(|e| e.conversation_id.as_str()).collect()
    }

    #[test]
    fn is_hidden_asks_the_same_question_as_the_split() {
        let mut held = HiddenAt::new();
        hide(&mut held, "quiet", ms(NOON));
        assert!(is_hidden(&held, "quiet", None, ms(NOON)));
        assert!(!is_hidden(&held, "never-hidden", None, ms(NOON)));
    }

    #[test]
    fn the_storage_key_is_the_web_clients_own() {
        assert_eq!(
            storage_key("gryt.chat", "u_42"),
            "gryt:hiddenConversations:gryt.chat:u_42"
        );
    }

    #[test]
    fn the_dialog_stands_in_for_a_missing_name() {
        assert_eq!(confirm_title(Some("Kari")), "Hide Kari?");
        assert_eq!(confirm_title(None), "Hide this conversation?");
    }
}
