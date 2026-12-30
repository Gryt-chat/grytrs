use crate::lang::{Msg, msg, tr};
use crate::trf;
use std::collections::BTreeSet;

pub const ANSWER_MS: i64 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub host: String,
    pub server_user_id: String,
    pub nickname: String,
    pub avatar_file_id: Option<String>,
    pub avatar_worn: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Member {
    pub server_user_id: String,
    pub nickname: String,
    pub avatar_file_id: Option<String>,
    pub avatar_worn: Option<String>,
    pub is_bot: bool,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ServerPeople {
    pub host: String,
    pub self_id: Option<String>,
    pub members: Vec<Member>,
    pub can_message: bool,
    pub can_group: bool,
    pub reachable: Option<BTreeSet<String>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Message,
    Group,
}

pub fn candidates_for(servers: &[ServerPeople], mode: Mode) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for server in servers {
        if !server.can_message {
            continue;
        }
        if mode == Mode::Group && !server.can_group {
            continue;
        }
        let Some(self_id) = server.self_id.as_deref() else {
            continue;
        };
        for member in &server.members {
            if member.is_bot || member.server_user_id == self_id {
                continue;
            }
            if let Some(reachable) = server.reachable.as_ref()
                && !reachable.contains(&member.server_user_id)
            {
                continue;
            }
            out.push(Candidate {
                host: server.host.clone(),
                server_user_id: member.server_user_id.clone(),
                nickname: member.nickname.clone(),
                avatar_file_id: member.avatar_file_id.clone(),
                avatar_worn: member.avatar_worn.clone(),
                status: member.status.clone(),
            });
        }
    }
    out.sort_by(|a, b| {
        a.nickname
            .to_lowercase()
            .cmp(&b.nickname.to_lowercase())
            .then_with(|| a.host.cmp(&b.host))
            .then_with(|| a.server_user_id.cmp(&b.server_user_id))
    });
    out
}

pub fn matching<'a>(
    list: &'a [Candidate],
    query: &str,
    server_name: impl Fn(&str) -> String,
) -> Vec<&'a Candidate> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return list.iter().collect();
    }
    list.iter()
        .filter(|c| {
            c.nickname.to_lowercase().contains(&needle)
                || server_name(&c.host).to_lowercase().contains(&needle)
        })
        .collect()
}

pub fn direct_with<'a>(
    entries: &'a [crate::dm::Entry],
    host: &str,
    server_user_id: &str,
) -> Option<&'a crate::dm::Conversation> {
    entries
        .iter()
        .find(|e| {
            e.host == host
                && !e.conversation.is_group()
                && e.conversation
                    .other
                    .as_ref()
                    .is_some_and(|o| o.server_user_id == server_user_id)
        })
        .map(|e| &e.conversation)
}

pub fn created_group<'a>(
    entries: &'a [crate::dm::Entry],
    host: &str,
    before: &BTreeSet<String>,
    picked: &[String],
) -> Option<&'a crate::dm::Conversation> {
    let wanted: BTreeSet<&str> = picked.iter().map(String::as_str).collect();
    entries
        .iter()
        .find(|e| {
            if e.host != host || !e.conversation.is_group() {
                return false;
            }
            if before.contains(&e.conversation.conversation_id) {
                return false;
            }
            let people: BTreeSet<&str> = e
                .conversation
                .members
                .iter()
                .map(|m| m.server_user_id.as_str())
                .collect();
            people == wanted
        })
        .map(|e| &e.conversation)
}

pub fn no_one_text(
    can_message_somewhere: bool,
    group_blocked: bool,
    nobody: bool,
    query: &str,
) -> String {
    if !can_message_somewhere {
        return tr("None of your servers let you start a conversation.").into();
    }
    if group_blocked {
        return tr("None of your servers let you start a group.").into();
    }
    if nobody {
        tr("There\u{2019}s nobody else on your servers yet.").into()
    } else {
        trf!("Nobody matches \u{201c}{query}\u{201d}.", query = query.trim())
    }
}

pub fn status_line(
    candidate_host: &str,
    server_name: &str,
    status: Option<&str>,
    mode: Mode,
    group_host: Option<&str>,
    group_host_name: &str,
) -> String {
    if mode == Mode::Group
        && let Some(group_host) = group_host
        && candidate_host != group_host
    {
        return trf!("{server} \u{b7} not on {group_server}", server = server_name, group_server = group_host_name);
    }
    match status {
        Some(s @ ("afk" | "offline")) => format!("{server_name} \u{b7} {}", quiet_label(s)),
        _ => server_name.to_string(),
    }
}

fn quiet_label(status: &str) -> &'static str {
    match status {
        "afk" => "AFK",
        _ => tr("Offline"),
    }
}

pub fn group_hint(picked: usize) -> &'static str {
    if picked == 1 {
        tr("Pick one more. With only two of you, it\u{2019}s a direct message.")
    } else {
        tr("Everybody in a group has to be on the same server, so people from other servers can\u{2019}t be added to this one.")
    }
}

pub fn can_create_group(picked: usize, waiting: bool) -> bool {
    picked >= 2 && !waiting
}

pub fn no_answer(server_name: &str) -> String {
    trf!("{server} didn\u{2019}t answer. Try again in a moment.", server = server_name)
}

pub fn not_signed_in(server_name: &str) -> String {
    trf!("You\u{2019}re not signed in to {server}.", server = server_name)
}

pub fn title(mode: Mode) -> &'static str {
    match mode {
        Mode::Group => tr("New group"),
        Mode::Message => tr("New message"),
    }
}

pub const SEARCH_PLACEHOLDER: Msg = msg("Search people");
pub const CREATE_LABEL: Msg = msg("Create group");
pub const CREATING_LABEL: Msg = msg("Creating\u{2026}");
pub const NAME_AND_PICTURE: Msg = msg("Name and picture");
pub const OPTIONAL: Msg = msg("Optional");
pub const NAME_STEP_NOTE: Msg =
    msg("Both are optional, and you can change them later in Group settings.");
pub const DONE_LABEL: Msg = msg("Done");

pub fn toggle(picked: &[String], host: &str, server_user_id: &str) -> (Vec<String>, Option<String>) {
    let next: Vec<String> = if picked.iter().any(|id| id == server_user_id) {
        picked.iter().filter(|id| *id != server_user_id).cloned().collect()
    } else {
        picked.iter().cloned().chain([server_user_id.to_string()]).collect()
    };
    let host = (!next.is_empty()).then(|| host.to_string());
    (next, host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, nickname: &str) -> Member {
        Member {
            server_user_id: id.into(),
            nickname: nickname.into(),
            ..Default::default()
        }
    }

    fn server(host: &str, members: Vec<Member>) -> ServerPeople {
        ServerPeople {
            host: host.into(),
            self_id: Some("me".into()),
            members,
            can_message: true,
            can_group: true,
            reachable: None,
        }
    }

    fn conversation(id: &str, kind: &str, other: Option<&str>, members: &[&str]) -> crate::dm::Conversation {
        crate::dm::Conversation {
            conversation_id: id.into(),
            kind: kind.into(),
            members: members
                .iter()
                .map(|m| crate::dm::Participant {
                    server_user_id: (*m).into(),
                    ..Default::default()
                })
                .collect(),
            other: other.map(|o| crate::dm::Participant {
                server_user_id: o.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn entry(host: &str, c: crate::dm::Conversation) -> crate::dm::Entry {
        crate::dm::Entry { host: host.into(), conversation: c }
    }

    #[test]
    fn you_are_never_offered_to_yourself() {
        let s = server("a", vec![member("me", "Me"), member("them", "Them")]);
        let out = candidates_for(&[s], Mode::Message);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].server_user_id, "them");
    }

    #[test]
    fn a_server_that_has_not_said_who_you_are_offers_nobody() {
        let mut s = server("a", vec![member("them", "Them")]);
        s.self_id = None;
        assert!(candidates_for(&[s], Mode::Message).is_empty());
    }

    #[test]
    fn a_bot_is_offered_in_neither_mode() {
        let mut bot = member("bot", "Helper");
        bot.is_bot = true;
        let s = server("a", vec![bot, member("them", "Them")]);
        for mode in [Mode::Message, Mode::Group] {
            let out = candidates_for(std::slice::from_ref(&s), mode);
            assert_eq!(out.len(), 1, "{mode:?}");
            assert_eq!(out[0].server_user_id, "them");
        }
    }

    #[test]
    fn a_server_that_refuses_direct_messages_offers_nobody_either_way() {
        let mut s = server("a", vec![member("them", "Them")]);
        s.can_message = false;
        assert!(candidates_for(std::slice::from_ref(&s), Mode::Message).is_empty());
        assert!(candidates_for(&[s], Mode::Group).is_empty());
    }

    #[test]
    fn a_server_that_refuses_groups_still_offers_a_message() {
        let mut s = server("a", vec![member("them", "Them")]);
        s.can_group = false;
        assert_eq!(candidates_for(std::slice::from_ref(&s), Mode::Message).len(), 1);
        assert!(candidates_for(&[s], Mode::Group).is_empty());
    }

    #[test]
    fn a_server_that_has_not_answered_who_is_reachable_offers_everybody() {
        let s = server("a", vec![member("them", "Them"), member("other", "Other")]);
        assert_eq!(candidates_for(&[s], Mode::Message).len(), 2);
    }

    #[test]
    fn a_contact_rule_takes_somebody_out_of_the_list() {
        let mut s = server("a", vec![member("them", "Them"), member("other", "Other")]);
        s.reachable = Some(["them".to_string()].into_iter().collect());
        let out = candidates_for(&[s], Mode::Message);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].server_user_id, "them");
    }

    #[test]
    fn candidates_sort_by_name_then_server_then_id() {
        let a = server("b-host", vec![member("x", "Kari"), member("y", "ole")]);
        let b = server("a-host", vec![member("z", "Kari"), member("w", "Ole")]);
        let out = candidates_for(&[a, b], Mode::Message);
        let seen: Vec<(&str, &str)> = out
            .iter()
            .map(|c| (c.nickname.as_str(), c.host.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("Kari", "a-host"),
                ("Kari", "b-host"),
                ("Ole", "a-host"),
                ("ole", "b-host"),
            ]
        );
    }

    #[test]
    fn the_search_matches_the_server_as_well_as_the_name() {
        let out = candidates_for(&[server("h1", vec![member("them", "Kari")])], Mode::Message);
        let name = |_: &str| "Bokhylla".to_string();
        assert_eq!(matching(&out, "", name).len(), 1);
        assert_eq!(matching(&out, "kar", name).len(), 1);
        assert_eq!(matching(&out, "bokhyl", name).len(), 1);
        assert_eq!(matching(&out, "jonas", name).len(), 0);
    }

    #[test]
    fn a_one_to_one_is_found_by_the_person_and_the_server() {
        let entries = vec![
            entry("a", conversation("c1", "dm", Some("them"), &[])),
            entry("b", conversation("c2", "dm", Some("them"), &[])),
            entry("a", conversation("g1", "group", None, &["them"])),
        ];
        assert_eq!(direct_with(&entries, "a", "them").unwrap().conversation_id, "c1");
        assert_eq!(direct_with(&entries, "b", "them").unwrap().conversation_id, "c2");
        assert!(direct_with(&entries, "a", "nobody").is_none());
        assert!(direct_with(&entries, "c", "them").is_none());
    }

    #[test]
    fn a_created_group_is_the_new_one_with_exactly_the_people_picked() {
        let before: BTreeSet<String> = ["old".to_string()].into_iter().collect();
        let picked = vec!["a".to_string(), "b".to_string()];
        let entries = vec![
            entry("h", conversation("old", "group", None, &["a", "b"])),
            entry("h", conversation("new", "group", None, &["b", "a"])),
        ];
        assert_eq!(
            created_group(&entries, "h", &before, &picked).unwrap().conversation_id,
            "new"
        );
    }

    #[test]
    fn a_group_with_somebody_extra_is_not_the_one_that_was_asked_for() {
        let before = BTreeSet::new();
        let picked = vec!["a".to_string(), "b".to_string()];
        let entries = vec![entry("h", conversation("new", "group", None, &["a", "b", "c"]))];
        assert!(created_group(&entries, "h", &before, &picked).is_none());
    }

    #[test]
    fn a_created_group_on_another_server_is_not_the_answer() {
        let before = BTreeSet::new();
        let picked = vec!["a".to_string()];
        let entries = vec![entry("elsewhere", conversation("new", "group", None, &["a"]))];
        assert!(created_group(&entries, "h", &before, &picked).is_none());
        assert!(created_group(&entries, "elsewhere", &before, &picked).is_some());
    }

    #[test]
    fn an_empty_list_says_which_of_the_four_reasons_it_is() {
        assert_eq!(
            no_one_text(false, false, true, ""),
            "None of your servers let you start a conversation."
        );
        assert_eq!(
            no_one_text(true, true, true, ""),
            "None of your servers let you start a group."
        );
        assert_eq!(
            no_one_text(true, false, true, ""),
            "There\u{2019}s nobody else on your servers yet."
        );
        assert_eq!(
            no_one_text(true, false, false, " kari "),
            "Nobody matches \u{201c}kari\u{201d}."
        );
    }

    #[test]
    fn a_quiet_candidate_says_so_and_a_present_one_only_names_the_server() {
        let line = |status| status_line("a", "Bokhylla", status, Mode::Message, None, "");
        assert_eq!(line(Some("online")), "Bokhylla");
        assert_eq!(line(Some("in_voice")), "Bokhylla");
        assert_eq!(line(None), "Bokhylla");
        assert_eq!(line(Some("afk")), "Bokhylla · AFK");
        assert_eq!(line(Some("offline")), "Bokhylla · Offline");
    }

    #[test]
    fn somebody_on_another_server_says_why_a_group_cannot_take_them() {
        assert_eq!(
            status_line("b", "Bokhylla", Some("online"), Mode::Group, Some("a"), "Gryt Rust POC"),
            "Bokhylla · not on Gryt Rust POC"
        );
        assert_eq!(
            status_line("a", "Gryt Rust POC", Some("online"), Mode::Group, Some("a"), "Gryt Rust POC"),
            "Gryt Rust POC"
        );
        assert_eq!(
            status_line("b", "Bokhylla", Some("online"), Mode::Group, None, ""),
            "Bokhylla"
        );
    }

    #[test]
    fn one_person_picked_is_a_direct_message_rather_than_a_group() {
        assert!(group_hint(1).starts_with("Pick one more"));
        assert!(group_hint(0).starts_with("Everybody in a group"));
        assert!(group_hint(2).starts_with("Everybody in a group"));
        assert!(!can_create_group(1, false));
        assert!(can_create_group(2, false));
        assert!(!can_create_group(2, true));
    }

    #[test]
    fn picking_somebody_fixes_the_server_and_unpicking_the_last_frees_it() {
        let (picked, host) = toggle(&[], "a", "one");
        assert_eq!(picked, vec!["one".to_string()]);
        assert_eq!(host.as_deref(), Some("a"));

        let (picked, host) = toggle(&picked, "a", "two");
        assert_eq!(picked.len(), 2);
        assert_eq!(host.as_deref(), Some("a"));

        let (picked, host) = toggle(&picked, "a", "two");
        assert_eq!(picked, vec!["one".to_string()]);
        assert_eq!(host.as_deref(), Some("a"));

        let (picked, host) = toggle(&picked, "a", "one");
        assert!(picked.is_empty());
        assert_eq!(host, None);
    }
}
