//! `hooks/dmDirectory.ts` and the half of `useDirectMessages.ts` that is not
//! React: every direct conversation across every connected server.
//!
//! Only the direct messages space needs all of them at once (GRYT-1134). A DM
//! on one server has nothing to do with one with the same person elsewhere —
//! the server withholds what would link them — so entries are never merged
//! across hosts.
//!
//! `conversationTitle` lives in `@gryt/core`, which the superproject does not
//! carry as a submodule, the same gap `TILE_HUES` has. The shape here is the
//! server's own `DirectConversationView`, read off `packages/server`, and the
//! title rule is rebuilt from what its callers need rather than copied.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct Participant {
    pub server_user_id: String,
    pub nickname: String,
    #[serde(default)]
    pub avatar_file_id: Option<String>,
    #[serde(default)]
    pub avatar_worn: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct Conversation {
    pub conversation_id: String,
    /// `"dm"` or `"group"`.
    #[serde(default)]
    pub kind: String,
    /// What a group was named, or `None` to read it off `members`. Always
    /// `None` on a `dm`.
    #[serde(default)]
    pub name: Option<String>,
    /// `None` means draw one from the name, not "no picture".
    #[serde(default)]
    pub icon_file_id: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_message_at: Option<String>,
    /// Everybody but you, in the order the server holds them.
    #[serde(default)]
    pub members: Vec<Participant>,
    /// The first of `members`. Redundant, but a client written before groups
    /// reads it and crashes on `other.nickname` without it.
    #[serde(default)]
    pub other: Option<Participant>,
}

impl Conversation {
    pub fn is_group(&self) -> bool {
        self.kind == "group"
    }
}

/// `conversationTitle`. A group's own name, else the people in it; a DM is
/// the other person.
///
/// The empty-group case is the one the client's old copy missed, and GRYT-898
/// is an unnamed group drawing a blank row.
pub fn conversation_title(c: &Conversation) -> String {
    if let Some(name) = c.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    let names: Vec<&str> = c
        .members
        .iter()
        .map(|m| m.nickname.as_str())
        .filter(|n| !n.is_empty())
        .collect();
    if !names.is_empty() {
        return names.join(", ");
    }
    if let Some(other) = c.other.as_ref().filter(|o| !o.nickname.is_empty()) {
        return other.nickname.clone();
    }
    // A group whose other members have all left. Without this it drew blank.
    if c.is_group() { "Group".into() } else { "Someone".into() }
}

/// A conversation and the server it belongs to. Never merged across hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub host: String,
    pub conversation: Conversation,
}

/// When something last happened here: the last message, else when it was made.
pub fn last_activity(c: &Conversation) -> i64 {
    let when = c.last_message_at.as_deref().unwrap_or(&c.created_at);
    crate::protocol::iso_to_ms(when).unwrap_or(0)
}

/// `newestFirst`. Ties go by server and id rather than by arrival, which
/// moves whenever a host drops out and answers again.
pub fn newest_first(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    last_activity(&b.conversation)
        .cmp(&last_activity(&a.conversation))
        .then_with(|| a.host.cmp(&b.host))
        .then_with(|| {
            a.conversation
                .conversation_id
                .cmp(&b.conversation.conversation_id)
        })
}

/// `isNewer`: whether a message at `at` moves a conversation last written at
/// `last`. An unparseable `last` is treated as older, so a bad stamp never
/// pins a row in place.
pub fn is_newer(at: &str, last: Option<&str>) -> bool {
    let Some(last) = last else { return true };
    let Some(prev) = crate::protocol::iso_to_ms(last) else {
        return true;
    };
    crate::protocol::iso_to_ms(at).is_some_and(|next| next > prev)
}

/// `listedConversations`: the rows the space lists, newest message first.
///
/// An empty conversation shows only while it is the open one, and then on
/// top, since that is where you are. A group is listed from the start, as the
/// server lists it — hidden, nobody could open it to write the first message.
pub fn listed(entries: &[Entry], visiting: Option<&str>) -> Vec<Entry> {
    let mut open: Vec<Entry> = Vec::new();
    let mut written: Vec<Entry> = Vec::new();
    for entry in entries {
        if entry.conversation.last_message_at.is_some() || entry.conversation.is_group() {
            written.push(entry.clone());
        } else if Some(entry.conversation.conversation_id.as_str()) == visiting {
            open.push(entry.clone());
        }
    }
    written.sort_by(newest_first);
    open.into_iter().chain(written).collect()
}

/// Every direct conversation, by host.
#[derive(Debug, Clone, Default)]
pub struct Directory {
    by_host: BTreeMap<String, Vec<Conversation>>,
    flat: Vec<Entry>,
    /// Servers that said they take no new conversations, so the new-message
    /// dialog can leave their people out.
    dms_off: BTreeSet<String>,
}

impl Directory {
    /// One server's answer, replacing whatever it said before. Returns
    /// whether anything changed.
    pub fn set_host(&mut self, host: &str, conversations: Vec<Conversation>) -> bool {
        // A missing host and a host holding nothing are the same answer, so
        // both take the early return. Without the fallback, an empty answer
        // rebuilt every time.
        let held: &[Conversation] = self.by_host.get(host).map_or(&[], Vec::as_slice);
        if same_list(held, &conversations) {
            return false;
        }
        if conversations.is_empty() {
            self.by_host.remove(host);
        } else {
            self.by_host.insert(host.to_string(), conversations);
        }
        self.rebuild();
        true
    }

    /// Dropped on disconnect, so a server that is gone stops contributing
    /// rows.
    pub fn forget_host(&mut self, host: &str) -> bool {
        if self.by_host.remove(host).is_none() {
            return false;
        }
        self.rebuild();
        true
    }

    fn rebuild(&mut self) {
        let mut next: Vec<Entry> = Vec::new();
        for (host, conversations) in &self.by_host {
            for conversation in conversations {
                next.push(Entry { host: host.clone(), conversation: conversation.clone() });
            }
        }
        next.sort_by(newest_first);
        self.flat = next;
    }

    /// Newest first, across every server.
    pub fn all(&self) -> &[Entry] {
        &self.flat
    }

    /// How many hosts the store is holding. Only a test looks at this:
    /// whether an empty host is dropped or kept is invisible in the list
    /// either way.
    pub fn host_count(&self) -> usize {
        self.by_host.len()
    }

    pub fn set_dms_off(&mut self, host: &str, off: bool) -> bool {
        if self.dms_off.contains(host) == off {
            return false;
        }
        if off {
            self.dms_off.insert(host.to_string());
        } else {
            self.dms_off.remove(host);
        }
        true
    }

    pub fn dms_off(&self, host: &str) -> bool {
        self.dms_off.contains(host)
    }
}

/// `sameList`. Compared by what a row draws rather than by reference: the
/// hook hands back a new array on every socket event, and rebuilding on each
/// one repaints the list.
pub fn same_list(a: &[Conversation], b: &[Conversation]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.conversation_id == y.conversation_id
                && last_activity(x) == last_activity(y)
                && face(x) == face(y)
        })
}

/// A group renamed, repictured or joined arrives with its id and activity
/// unchanged, so those alone left the old name on the row.
pub fn face(c: &Conversation) -> String {
    let people: Vec<String> = c
        .members
        .iter()
        .map(|m| {
            format!(
                "{}:{}:{}:{}",
                m.server_user_id,
                m.nickname,
                m.avatar_file_id.as_deref().unwrap_or(""),
                m.avatar_worn.as_deref().unwrap_or("")
            )
        })
        .collect();
    format!(
        "{}|{}|{}",
        c.name.as_deref().unwrap_or(""),
        c.icon_file_id.as_deref().unwrap_or(""),
        people.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(id: &str, name: &str) -> Participant {
        Participant {
            server_user_id: id.into(),
            nickname: name.into(),
            ..Default::default()
        }
    }

    fn dm(id: &str, last: Option<&str>) -> Conversation {
        Conversation {
            conversation_id: id.into(),
            kind: "dm".into(),
            created_at: "2026-11-01T00:00:00.000Z".into(),
            last_message_at: last.map(str::to_string),
            members: vec![who("u1", "Kari")],
            other: Some(who("u1", "Kari")),
            ..Default::default()
        }
    }

    fn entry(host: &str, c: Conversation) -> Entry {
        Entry { host: host.into(), conversation: c }
    }

    fn ids(rows: &[Entry]) -> Vec<&str> {
        rows.iter().map(|e| e.conversation.conversation_id.as_str()).collect()
    }

    #[test]
    fn a_named_group_takes_its_name_and_an_unnamed_one_its_people() {
        let mut group = dm("g1", None);
        group.kind = "group".into();
        group.members = vec![who("u1", "Kari"), who("u2", "Jon")];
        assert_eq!(conversation_title(&group), "Kari, Jon");
        group.name = Some("Build log".into());
        assert_eq!(conversation_title(&group), "Build log");
        // A name of spaces is no name.
        group.name = Some("   ".into());
        assert_eq!(conversation_title(&group), "Kari, Jon");
    }

    #[test]
    fn a_group_everybody_left_still_has_a_title() {
        // GRYT-898: this drew a blank row.
        let mut group = dm("g1", None);
        group.kind = "group".into();
        group.members.clear();
        group.other = None;
        assert_eq!(conversation_title(&group), "Group");
    }

    #[test]
    fn a_dm_is_the_other_person() {
        assert_eq!(conversation_title(&dm("c1", None)), "Kari");
        let mut nobody = dm("c1", None);
        nobody.members.clear();
        nobody.other = None;
        assert_eq!(conversation_title(&nobody), "Someone");
    }

    #[test]
    fn the_newest_is_first_and_ties_go_by_host_then_id() {
        let a = entry("b.chat", dm("c2", Some("2026-11-01T10:00:00.000Z")));
        let b = entry("a.chat", dm("c1", Some("2026-11-01T10:00:00.000Z")));
        let c = entry("a.chat", dm("c3", Some("2026-11-02T10:00:00.000Z")));
        let mut rows = vec![a, b, c];
        rows.sort_by(newest_first);
        assert_eq!(ids(&rows), vec!["c3", "c1", "c2"]);
    }

    #[test]
    fn an_empty_conversation_is_listed_only_while_it_is_open() {
        let rows = vec![
            entry("a.chat", dm("said", Some("2026-11-01T10:00:00.000Z"))),
            entry("a.chat", dm("quiet", None)),
        ];
        assert_eq!(ids(&listed(&rows, None)), vec!["said"]);
        // And then on top, since that is where you are.
        assert_eq!(ids(&listed(&rows, Some("quiet"))), vec!["quiet", "said"]);
    }

    #[test]
    fn a_group_is_listed_from_the_start() {
        let mut group = dm("g1", None);
        group.kind = "group".into();
        let rows = vec![entry("a.chat", group)];
        // Hidden, nobody could open it to write the first message.
        assert_eq!(ids(&listed(&rows, None)), vec!["g1"]);
    }

    #[test]
    fn the_same_answer_twice_is_not_a_change() {
        let mut dir = Directory::default();
        assert!(dir.set_host("a.chat", vec![dm("c1", None)]));
        assert!(!dir.set_host("a.chat", vec![dm("c1", None)]));
        // An empty answer for a host that was already empty, too.
        assert!(!dir.set_host("b.chat", vec![]));
    }

    #[test]
    fn a_renamed_group_is_a_change_even_with_the_same_id_and_stamp() {
        let mut dir = Directory::default();
        let mut group = dm("g1", Some("2026-11-01T10:00:00.000Z"));
        group.kind = "group".into();
        dir.set_host("a.chat", vec![group.clone()]);
        group.name = Some("Renamed".into());
        assert!(dir.set_host("a.chat", vec![group.clone()]));
        // So is somebody joining it.
        group.members.push(who("u9", "Nils"));
        assert!(dir.set_host("a.chat", vec![group]));
    }

    #[test]
    fn an_empty_answer_drops_the_host_rather_than_keeping_a_blank() {
        let mut dir = Directory::default();
        dir.set_host("a.chat", vec![dm("c1", None)]);
        assert_eq!(dir.host_count(), 1);
        dir.set_host("a.chat", vec![]);
        assert_eq!(dir.host_count(), 0);
        assert!(dir.all().is_empty());
    }

    #[test]
    fn forgetting_a_host_takes_its_rows_with_it() {
        let mut dir = Directory::default();
        dir.set_host("a.chat", vec![dm("c1", None)]);
        dir.set_host("b.chat", vec![dm("c2", None)]);
        assert_eq!(dir.all().len(), 2);
        assert!(dir.forget_host("a.chat"));
        assert_eq!(ids(dir.all()), vec!["c2"]);
        assert!(!dir.forget_host("a.chat"));
    }

    #[test]
    fn a_message_moves_a_conversation_only_when_it_is_newer() {
        assert!(is_newer("2026-11-01T10:00:00.000Z", None));
        assert!(is_newer(
            "2026-11-01T11:00:00.000Z",
            Some("2026-11-01T10:00:00.000Z")
        ));
        assert!(!is_newer(
            "2026-11-01T09:00:00.000Z",
            Some("2026-11-01T10:00:00.000Z")
        ));
        // An unparseable `last` never pins a row in place.
        assert!(is_newer("2026-11-01T09:00:00.000Z", Some("not a date")));
    }

    #[test]
    fn a_host_can_say_it_takes_no_new_conversations() {
        let mut dir = Directory::default();
        assert!(!dir.dms_off("a.chat"));
        assert!(dir.set_dms_off("a.chat", true));
        assert!(dir.dms_off("a.chat"));
        assert!(!dir.set_dms_off("a.chat", true));
        assert!(dir.set_dms_off("a.chat", false));
    }
}
