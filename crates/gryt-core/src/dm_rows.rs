//! `DmSpaceList.tsx`'s own arithmetic, plus `dmPins.ts` and the pure half of
//! `useConversationPreviews.ts`.
//!
//! One row per conversation, never grouped by person: the client is not told
//! whether the same nickname on another server is the same person
//! (GRYT-1134). That one fact is behind the clash rule, the pin's shape and
//! the directory never merging hosts.

use std::collections::{BTreeMap, BTreeSet};

use crate::dm::{conversation_title, Entry};

/// Which of the three forms the stamp beside a name takes. Short enough to
/// sit there: a time today, a weekday, then a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamp {
    /// Under a day old: `14:07`.
    Time,
    /// Under a week: `Tue`.
    Weekday,
    /// Older: `5 Nov`.
    Date,
    /// Never written.
    None,
}

/// `when`. The shape only — the formatting is the client's, because a locale
/// is not Core's business.
pub fn stamp_kind(last_message_at: Option<&str>, now_ms: i64) -> Stamp {
    let Some(at) = last_message_at else { return Stamp::None };
    let Some(ms) = crate::protocol::iso_to_ms(at) else {
        return Stamp::None;
    };
    let days = (now_ms - ms).div_euclid(86_400_000);
    if days < 1 {
        Stamp::Time
    } else if days < 7 {
        Stamp::Weekday
    } else {
        Stamp::Date
    }
}

/// One pin: the server, your account on it, and the conversation.
///
/// The account is in the key because two people sharing a device do not share
/// a list, the same reason `hidden`'s storage key carries it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pin {
    pub host: String,
    pub server_user_id: String,
    pub conversation_id: String,
}

/// Conversations pinned to the top of this device's Messages list, in the
/// order they were dragged into. Per device and per account; the server never
/// hears of it.
#[derive(Debug, Clone, Default)]
pub struct Pins {
    order: Vec<Pin>,
}

impl Pins {
    pub fn is_pinned(&self, pin: &Pin) -> bool {
        self.order.contains(pin)
    }

    /// Pinned goes to the bottom of the pinned group, where a drag can move
    /// it.
    pub fn set(&mut self, pin: &Pin, pinned: bool) {
        self.order.retain(|p| p != pin);
        if pinned {
            self.order.push(pin.clone());
        }
    }

    /// The new order of one account's pins, as the drag left them. Other
    /// accounts keep theirs.
    pub fn reorder(&mut self, order: Vec<Pin>) {
        let rest: Vec<Pin> = self
            .order
            .iter()
            .filter(|p| !order.contains(p))
            .cloned()
            .collect();
        self.order = order.into_iter().chain(rest).collect();
    }

    pub fn all(&self) -> &[Pin] {
        &self.order
    }
}

/// The pin a row stands for.
pub fn pin_for(entry: &Entry, own_server_user_id: &str) -> Pin {
    Pin {
        host: entry.host.clone(),
        server_user_id: own_server_user_id.to_string(),
        conversation_id: entry.conversation.conversation_id.clone(),
    }
}

/// `key(host, conversationId)` from `useConversationPreviews`.
pub fn preview_key(host: &str, conversation_id: &str) -> String {
    format!("{host}/{conversation_id}")
}

/// `previewLine`: "You: …" for yours, "Name: …" in a group, the bare text
/// from the other person in a 1:1.
///
/// `added` is the parsed "X added Y" line a group posts, which reads as words
/// rather than mention markup (board 7: "Al added you").
pub fn preview_line(
    entry: &Entry,
    sender_id: &str,
    text: &str,
    has_attachments: bool,
    own_id: Option<&str>,
) -> String {
    let body: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let body = if body.is_empty() && has_attachments {
        "Sent a file".to_string()
    } else {
        body
    };
    if body.is_empty() {
        return String::new();
    }
    if own_id.is_some_and(|id| id == sender_id) {
        return format!("You: {body}");
    }
    if !entry.conversation.is_group() {
        return body;
    }
    match entry
        .conversation
        .members
        .iter()
        .find(|m| m.server_user_id == sender_id)
    {
        Some(who) => format!("{}: {body}", who.nickname),
        None => body,
    }
}

/// What a row with no preview says instead: a group counts its people, a 1:1
/// says nothing.
pub fn no_preview_line(entry: &Entry) -> String {
    if entry.conversation.is_group() {
        // `+ 1` is you, who are not in `members`.
        format!("{} people", entry.conversation.members.len() + 1)
    } else {
        String::new()
    }
}

/// `clashes`: the 1:1 names that appear on more than one row.
///
/// A 1:1 whose name is on another row names its server, because the client
/// cannot tell whether two people with one name are one person (GRYT-1134).
/// Groups are left out: two groups may share a name and neither is a person.
pub fn clashes(entries: &[Entry]) -> BTreeSet<String> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for e in entries.iter().filter(|e| !e.conversation.is_group()) {
        *seen.entry(conversation_title(&e.conversation)).or_default() += 1;
    }
    seen.into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(name, _)| name)
        .collect()
}

/// `Hide this conversation`'s two lines. The second says the two things
/// people assume it does and it does not: leave, and follow you to your other
/// devices.
pub const HIDE_LABEL: &str = "Hide this conversation";
pub const HIDE_NOTE: &str = "Only on this device. Comes back if they write.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dm::{Conversation, Participant};

    const NOW: &str = "2026-11-09T12:00:00.000Z";

    fn now() -> i64 {
        crate::protocol::iso_to_ms(NOW).expect("now")
    }

    fn who(id: &str, name: &str) -> Participant {
        Participant {
            server_user_id: id.into(),
            nickname: name.into(),
            ..Default::default()
        }
    }

    fn entry(host: &str, id: &str, kind: &str, names: &[(&str, &str)]) -> Entry {
        Entry {
            host: host.into(),
            conversation: Conversation {
                conversation_id: id.into(),
                kind: kind.into(),
                members: names.iter().map(|(i, n)| who(i, n)).collect(),
                other: names.first().map(|(i, n)| who(i, n)),
                ..Default::default()
            },
        }
    }

    #[test]
    fn the_stamp_steps_from_a_time_to_a_weekday_to_a_date() {
        assert_eq!(stamp_kind(Some("2026-11-09T09:00:00.000Z"), now()), Stamp::Time);
        assert_eq!(stamp_kind(Some("2026-11-08T09:00:00.000Z"), now()), Stamp::Weekday);
        assert_eq!(stamp_kind(Some("2026-11-03T09:00:00.000Z"), now()), Stamp::Weekday);
        assert_eq!(stamp_kind(Some("2026-11-01T09:00:00.000Z"), now()), Stamp::Date);
        assert_eq!(stamp_kind(None, now()), Stamp::None);
        assert_eq!(stamp_kind(Some("not a date"), now()), Stamp::None);
    }

    #[test]
    fn a_pin_carries_the_account_as_well_as_the_server() {
        let e = entry("a.chat", "c1", "dm", &[("u1", "Kari")]);
        let mine = pin_for(&e, "me-on-a");
        let theirs = pin_for(&e, "somebody-else");
        let mut pins = Pins::default();
        pins.set(&mine, true);
        assert!(pins.is_pinned(&mine));
        // Two people sharing a device do not share a list.
        assert!(!pins.is_pinned(&theirs));
    }

    #[test]
    fn pinning_puts_it_at_the_bottom_of_the_pinned_group() {
        let mut pins = Pins::default();
        let a = pin_for(&entry("h", "a", "dm", &[]), "me");
        let b = pin_for(&entry("h", "b", "dm", &[]), "me");
        pins.set(&a, true);
        pins.set(&b, true);
        assert_eq!(pins.all(), &[a.clone(), b.clone()]);
        // Pinning one that is already pinned moves it to the end rather than
        // adding a second.
        pins.set(&a, true);
        assert_eq!(pins.all(), &[b.clone(), a.clone()]);
        pins.set(&a, false);
        assert_eq!(pins.all(), &[b]);
    }

    #[test]
    fn a_reorder_leaves_another_accounts_pins_alone() {
        let mut pins = Pins::default();
        let mine_a = pin_for(&entry("h", "a", "dm", &[]), "me");
        let mine_b = pin_for(&entry("h", "b", "dm", &[]), "me");
        let theirs = pin_for(&entry("h", "c", "dm", &[]), "them");
        pins.set(&mine_a, true);
        pins.set(&theirs, true);
        pins.set(&mine_b, true);
        pins.reorder(vec![mine_b.clone(), mine_a.clone()]);
        assert_eq!(pins.all(), &[mine_b, mine_a, theirs]);
    }

    #[test]
    fn a_preview_says_who_said_it_only_where_that_is_not_obvious() {
        let dm = entry("h", "c1", "dm", &[("u1", "Kari")]);
        let group = entry("h", "g1", "group", &[("u1", "Kari"), ("u2", "Jon")]);
        assert_eq!(preview_line(&dm, "u1", "hei", false, Some("me")), "hei");
        assert_eq!(preview_line(&dm, "me", "hei", false, Some("me")), "You: hei");
        assert_eq!(preview_line(&group, "u2", "hei", false, Some("me")), "Jon: hei");
        // Somebody who has since left the group.
        assert_eq!(preview_line(&group, "gone", "hei", false, Some("me")), "hei");
    }

    #[test]
    fn whitespace_is_collapsed_and_an_attachment_stands_in_for_no_words() {
        let dm = entry("h", "c1", "dm", &[("u1", "Kari")]);
        assert_eq!(preview_line(&dm, "u1", "  two   lines\nhere ", false, None), "two lines here");
        assert_eq!(preview_line(&dm, "u1", "   ", true, None), "Sent a file");
        assert_eq!(preview_line(&dm, "u1", "   ", false, None), "");
    }

    #[test]
    fn a_group_with_no_preview_counts_itself_and_you() {
        let group = entry("h", "g1", "group", &[("u1", "Kari"), ("u2", "Jon")]);
        assert_eq!(no_preview_line(&group), "3 people");
        assert_eq!(no_preview_line(&entry("h", "c1", "dm", &[("u1", "Kari")])), "");
    }

    #[test]
    fn a_name_on_two_servers_clashes_and_a_group_name_does_not() {
        let rows = vec![
            entry("a.chat", "c1", "dm", &[("u1", "Kari")]),
            entry("b.chat", "c2", "dm", &[("u9", "Kari")]),
            entry("a.chat", "c3", "dm", &[("u2", "Jon")]),
        ];
        let out = clashes(&rows);
        assert!(out.contains("Kari"));
        assert!(!out.contains("Jon"));

        // Two groups may share a name and neither is a person.
        let mut groups = vec![
            entry("a.chat", "g1", "group", &[("u1", "Kari")]),
            entry("b.chat", "g2", "group", &[("u9", "Kari")]),
        ];
        groups[0].conversation.name = Some("Raid".into());
        groups[1].conversation.name = Some("Raid".into());
        assert!(clashes(&groups).is_empty());
    }
}
