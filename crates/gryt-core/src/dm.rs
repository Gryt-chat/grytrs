use crate::trn;
use crate::lang::tr;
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
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon_file_id: Option<String>,
    // None on a server without themes, which leaves the key out; Some(Null) is the default look.
    #[serde(default, deserialize_with = "present")]
    pub theme: Option<serde_json::Value>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub last_message_at: Option<String>,
    #[serde(default)]
    pub members: Vec<Participant>,
    #[serde(default)]
    pub other: Option<Participant>,
    // message_requests::Standing, while the other side hasn't let you write freely.
    #[serde(default)]
    pub request: Option<String>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(d).map(Some)
}

impl Conversation {
    pub fn is_group(&self) -> bool {
        self.kind == "group"
    }
}

pub fn conversation_title(c: &Conversation) -> String {
    let other = c.other.as_ref().or(c.members.first()).map(|o| o.nickname.as_str()).filter(|n| !n.is_empty());
    if !c.is_group() {
        return other.unwrap_or(tr("Someone")).to_string();
    }
    if let Some(name) = c.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        return name.to_string();
    }
    let names: Vec<&str> = c.members.iter().map(|m| m.nickname.as_str()).filter(|n| !n.is_empty()).collect();
    match names.len() {
        0 => tr("Group").into(),
        1 | 2 => crate::lang::list(&names),
        n => trn!(n - 2, "{names} and {count} more", "{names} and {count} more", names = names[..2].join(", ")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub host: String,
    pub conversation: Conversation,
}

pub fn last_activity(c: &Conversation) -> i64 {
    let when = c.last_message_at.as_deref().unwrap_or(&c.created_at);
    crate::protocol::iso_to_ms(when).unwrap_or(0)
}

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

pub fn is_newer(at: &str, last: Option<&str>) -> bool {
    let Some(last) = last else { return true };
    let Some(prev) = crate::protocol::iso_to_ms(last) else {
        return true;
    };
    crate::protocol::iso_to_ms(at).is_some_and(|next| next > prev)
}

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

#[derive(Debug, Clone, Default)]
pub struct Directory {
    by_host: BTreeMap<String, Vec<Conversation>>,
    flat: Vec<Entry>,
    dms_off: BTreeSet<String>,
}

impl Directory {
    pub fn set_host(&mut self, host: &str, conversations: Vec<Conversation>) -> bool {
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

    pub fn all(&self) -> &[Entry] {
        &self.flat
    }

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

pub fn same_list(a: &[Conversation], b: &[Conversation]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.conversation_id == y.conversation_id
                && last_activity(x) == last_activity(y)
                && face(x) == face(y)
                && x.theme == y.theme
        })
}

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
        assert_eq!(conversation_title(&group), "Kari and Jon");
        group.name = Some("Build log".into());
        assert_eq!(conversation_title(&group), "Build log");
        group.name = Some("   ".into());
        assert_eq!(conversation_title(&group), "Kari and Jon");
        group.members.extend([who("u3", "Lise"), who("u4", "Per")]);
        assert_eq!(conversation_title(&group), "Kari, Jon and 2 more");
    }

    #[test]
    fn a_null_theme_is_told_apart_from_a_server_without_themes() {
        let read = |v| serde_json::from_value::<Conversation>(v).unwrap().theme;
        assert_eq!(read(serde_json::json!({ "conversation_id": "c1" })), None);
        assert_eq!(read(serde_json::json!({ "conversation_id": "c1", "theme": null })), Some(serde_json::Value::Null));
    }

    #[test]
    fn a_new_theme_alone_changes_the_list() {
        let mut themed = dm("c1", None);
        themed.theme = Some(serde_json::json!({ "id": "mono" }));
        assert!(same_list(&[dm("c1", None)], &[dm("c1", None)]));
        assert!(!same_list(&[dm("c1", None)], &[themed]));
    }

    #[test]
    fn a_group_everybody_left_still_has_a_title() {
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
        assert_eq!(ids(&listed(&rows, Some("quiet"))), vec!["quiet", "said"]);
    }

    #[test]
    fn a_group_is_listed_from_the_start() {
        let mut group = dm("g1", None);
        group.kind = "group".into();
        let rows = vec![entry("a.chat", group)];
        assert_eq!(ids(&listed(&rows, None)), vec!["g1"]);
    }

    #[test]
    fn the_same_answer_twice_is_not_a_change() {
        let mut dir = Directory::default();
        assert!(dir.set_host("a.chat", vec![dm("c1", None)]));
        assert!(!dir.set_host("a.chat", vec![dm("c1", None)]));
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
