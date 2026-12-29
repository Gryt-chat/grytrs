use std::collections::{BTreeMap, BTreeSet};

use crate::dm::{conversation_title, Entry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamp {
    Time,
    Weekday,
    Date,
    None,
}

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

pub fn short_ago(iso: Option<&str>, now_ms: i64) -> String {
    iso.and_then(crate::protocol::iso_to_ms).map_or_else(String::new, |at| ago_since(at, now_ms))
}

pub fn ago_since(at: i64, now_ms: i64) -> String {
    let minutes = (now_ms - at).max(0) / 60_000;
    match minutes {
        0 => crate::lang::tr("now").into(),
        1..60 => crate::trf!("{count}m", count = minutes),
        60..1440 => crate::trf!("{count}h", count = minutes / 60),
        1440..10080 => crate::trf!("{count}d", count = minutes / 1440),
        _ => crate::trf!("{count}w", count = minutes / 10080),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub host: String,
    pub server_user_id: String,
    pub conversation_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct Pins {
    order: Vec<Pin>,
}

impl Pins {
    pub fn is_pinned(&self, pin: &Pin) -> bool {
        self.order.contains(pin)
    }

    pub fn set(&mut self, pin: &Pin, pinned: bool) {
        self.order.retain(|p| p != pin);
        if pinned {
            self.order.push(pin.clone());
        }
    }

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

    pub fn from_json(raw: Option<&str>) -> Self {
        let order = raw
            .and_then(|r| serde_json::from_str::<Vec<serde_json::Value>>(r).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
        Self { order }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.order).unwrap_or_else(|_| "[]".into())
    }
}

pub const PINS_KEY: &str = "gryt:pinnedConversations";

pub fn pin_for(entry: &Entry, own_server_user_id: &str) -> Pin {
    Pin {
        host: entry.host.clone(),
        server_user_id: own_server_user_id.to_string(),
        conversation_id: entry.conversation.conversation_id.clone(),
    }
}

pub fn one_to_one_preview(sender_id: &str, text: &str, has_attachments: bool, own_id: Option<&str>) -> String {
    let body: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let body = if body.is_empty() && has_attachments { "Sent a file".to_string() } else { body };
    if body.is_empty() {
        return body;
    }
    if own_id.is_some_and(|id| id == sender_id) {
        return format!("You: {body}");
    }
    body
}

pub fn preview_key(host: &str, conversation_id: &str) -> String {
    format!("{host}/{conversation_id}")
}

pub fn preview_line(
    entry: &Entry,
    sender_id: &str,
    text: &str,
    has_attachments: bool,
    own_id: Option<&str>,
) -> String {
    let body = one_to_one_preview(sender_id, text, has_attachments, own_id);
    if body.is_empty() || own_id == Some(sender_id) || !entry.conversation.is_group() {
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

pub fn no_preview_line(entry: &Entry) -> String {
    if entry.conversation.is_group() {
        format!("{} people", entry.conversation.members.len() + 1)
    } else {
        String::new()
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Friends,
    Empty,
    NoMatch,
    List,
}

pub fn sidebar_panel(friends_tab: bool, listed: usize, matched: usize) -> Panel {
    if friends_tab {
        return Panel::Friends;
    }
    if listed == 0 {
        return Panel::Empty;
    }
    if matched == 0 { Panel::NoMatch } else { Panel::List }
}

pub fn matches(entry: &Entry, server_name: &str, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    conversation_title(&entry.conversation)
        .to_lowercase()
        .contains(&needle)
        || server_name.to_lowercase().contains(&needle)
}

pub fn split_pinned(
    entries: &[Entry],
    pins: &Pins,
    own_server_user_id: &str,
) -> (Vec<Entry>, Vec<Entry>) {
    let at = |e: &Entry| {
        pins.all()
            .iter()
            .position(|p| *p == pin_for(e, own_server_user_id))
    };
    let mut pinned: Vec<(usize, Entry)> = entries
        .iter()
        .filter_map(|e| at(e).map(|i| (i, e.clone())))
        .collect();
    pinned.sort_by_key(|(i, _)| *i);
    let unpinned = entries
        .iter()
        .filter(|e| at(e).is_none())
        .cloned()
        .collect();
    (pinned.into_iter().map(|(_, e)| e).collect(), unpinned)
}

pub fn hidden_label(n: usize) -> String {
    format!("Hidden, {n} {}", if n == 1 { "conversation" } else { "conversations" })
}

pub const PREVIEW_NOTE: &str = "Previews come from this device\u{2019}s history";
pub const EMPTY_NOTE: &str = "No conversations yet.";

pub fn no_match_note(query: &str) -> String {
    format!("Nothing matches \u{201c}{}\u{201d}.", query.trim())
}

pub const HIDE_LABEL: &str = "Hide this conversation";
pub const HIDE_NOTE: &str = "Only on this device. Comes back if they write.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_round_trip_in_the_ts_shape_and_skip_junk() {
        let raw = r#"[{"host":"a.test","serverUserId":"u1","conversationId":"c1"},{"host":1},"x"]"#;
        let pins = Pins::from_json(Some(raw));
        assert_eq!(pins.all().len(), 1);
        assert_eq!(pins.to_json(), r#"[{"host":"a.test","serverUserId":"u1","conversationId":"c1"}]"#);
        assert!(Pins::from_json(Some("not json")).all().is_empty());
        assert!(Pins::from_json(None).all().is_empty());
    }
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
    fn the_friends_tab_wins_over_every_state_of_the_list() {
        assert_eq!(sidebar_panel(true, 0, 0), Panel::Friends);
        assert_eq!(sidebar_panel(true, 9, 9), Panel::Friends);
        assert_eq!(sidebar_panel(false, 0, 0), Panel::Empty);
        assert_eq!(sidebar_panel(false, 9, 0), Panel::NoMatch);
        assert_eq!(sidebar_panel(false, 9, 3), Panel::List);
    }

    #[test]
    fn the_search_matches_the_server_as_well_as_the_name() {
        let e = entry("gryt.chat", "c1", "dm", &[("u1", "Kari")]);
        assert!(matches(&e, "Gryt Rust POC", ""));
        assert!(matches(&e, "Gryt Rust POC", "kar"));
        assert!(matches(&e, "Gryt Rust POC", "rust"));
        assert!(!matches(&e, "Gryt Rust POC", "jon"));
    }

    #[test]
    fn pinned_rows_keep_the_order_they_were_dragged_into() {
        let a = entry("h", "a", "dm", &[]);
        let b = entry("h", "b", "dm", &[]);
        let c = entry("h", "c", "dm", &[]);
        let mut pins = Pins::default();
        pins.set(&pin_for(&b, "me"), true);
        pins.set(&pin_for(&a, "me"), true);
        let rows = vec![a.clone(), b.clone(), c.clone()];
        let (pinned, unpinned) = split_pinned(&rows, &pins, "me");
        assert_eq!(
            pinned.iter().map(|e| e.conversation.conversation_id.as_str()).collect::<Vec<_>>(),
            vec!["b", "a"]
        );
        assert_eq!(
            unpinned.iter().map(|e| e.conversation.conversation_id.as_str()).collect::<Vec<_>>(),
            vec!["c"]
        );
    }

    #[test]
    fn another_accounts_pins_do_not_pin_these_rows() {
        let a = entry("h", "a", "dm", &[]);
        let mut pins = Pins::default();
        pins.set(&pin_for(&a, "them"), true);
        let (pinned, unpinned) = split_pinned(&[a], &pins, "me");
        assert!(pinned.is_empty());
        assert_eq!(unpinned.len(), 1);
    }

    #[test]
    fn the_hidden_group_counts_in_words() {
        assert_eq!(hidden_label(1), "Hidden, 1 conversation");
        assert_eq!(hidden_label(3), "Hidden, 3 conversations");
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

        let mut groups = vec![
            entry("a.chat", "g1", "group", &[("u1", "Kari")]),
            entry("b.chat", "g2", "group", &[("u9", "Kari")]),
        ];
        groups[0].conversation.name = Some("Raid".into());
        groups[1].conversation.name = Some("Raid".into());
        assert!(clashes(&groups).is_empty());
    }
}
