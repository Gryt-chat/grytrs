//! `utils/friendList.ts`: your friends on one server, as this device knows
//! them (GRYT-1471).
//!
//! Only here, never on an account. The server's word adds nobody you did not
//! say yes to, which is the whole shape of this file: a removal is believed
//! because it only makes things stricter, and an addition is believed only
//! for somebody this device asked.
//!
//! What the server lists and the book does not is `unconfirmed`, shown as a
//! request you answer by hand rather than silently trusted.

use std::collections::{BTreeMap, BTreeSet};

use crate::contact_prefs::{Prefs, Rule};

/// A list already on its way when you asked cannot take the ask back.
pub const ASK_GRACE_MS: i64 = 30_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub nickname: Option<String>,
    pub since: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Book {
    pub friends: BTreeMap<String, Entry>,
    /// People this device asked, or accepted, and when. The server has not
    /// paired them yet.
    pub asked: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Person {
    pub server_user_id: String,
    pub nickname: Option<String>,
    /// The server's stamp, ISO. Unparseable falls back to now.
    pub at: String,
}

/// What `friend:list` carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct List {
    pub friends: Vec<Person>,
    pub incoming: Vec<Person>,
    pub outgoing: Vec<Person>,
}

/// Anything malformed reads as empty rather than throwing inside a socket
/// handler. A person with no id is not a person.
pub fn parse_list(v: &serde_json::Value) -> Option<List> {
    let r = v.as_object()?;
    let people = |key: &str| -> Vec<Person> {
        r.get(key)
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let o = p.as_object()?;
                        let id = o
                            .get("serverUserId")
                            .or_else(|| o.get("server_user_id"))?
                            .as_str()?;
                        Some(Person {
                            server_user_id: id.to_string(),
                            nickname: o
                                .get("nickname")
                                .and_then(|n| n.as_str())
                                .map(str::to_string),
                            at: o
                                .get("at")
                                .and_then(|a| a.as_str())
                                .unwrap_or_default()
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    Some(List {
        friends: people("friends"),
        incoming: people("incoming"),
        outgoing: people("outgoing"),
    })
}

fn since(at: &str, now: i64) -> i64 {
    crate::protocol::iso_to_ms(at).unwrap_or(now)
}

/// The server's list against the book. Returns whether anything changed, so
/// the caller only writes when there is something to write.
pub fn reconcile(book: &mut Book, list: &List, now: i64) -> bool {
    let mut changed = false;
    let on_server: BTreeMap<&str, &Person> = list
        .friends
        .iter()
        .map(|p| (p.server_user_id.as_str(), p))
        .collect();

    // A removal is always believed: it only makes things stricter.
    let gone: Vec<String> = book
        .friends
        .keys()
        .filter(|id| !on_server.contains_key(id.as_str()))
        .cloned()
        .collect();
    for id in gone {
        book.friends.remove(&id);
        changed = true;
    }

    for (id, p) in &on_server {
        if book.asked.contains_key(*id) {
            // Somebody this device asked, now paired by the server.
            book.friends.insert(
                (*id).to_string(),
                Entry { nickname: p.nickname.clone(), since: since(&p.at, now) },
            );
            book.asked.remove(*id);
            changed = true;
        } else if let Some(known) = book.friends.get(*id) {
            // Already a friend here: the server may rename them and nothing
            // else. A nickname it does not carry is not a rename.
            let Some(nickname) = p.nickname.as_deref() else {
                continue;
            };
            if known.nickname.as_deref() == Some(nickname) {
                continue;
            }
            let since = known.since;
            book.friends.insert(
                (*id).to_string(),
                Entry { nickname: Some(nickname.to_string()), since },
            );
            changed = true;
        }
    }

    // An ask the server has not paired and is no longer showing as pending is
    // dropped, once the grace has passed.
    let pending: BTreeSet<&str> = list
        .incoming
        .iter()
        .chain(list.outgoing.iter())
        .map(|p| p.server_user_id.as_str())
        .collect();
    let stale: Vec<String> = book
        .asked
        .iter()
        .filter(|(id, at)| {
            !pending.contains(id.as_str())
                && !on_server.contains_key(id.as_str())
                && now - **at > ASK_GRACE_MS
        })
        .map(|(id, _)| id.clone())
        .collect();
    for id in stale {
        book.asked.remove(&id);
        changed = true;
    }
    changed
}

/// Friends the server lists that this device never agreed to, for you to
/// confirm by hand.
pub fn unconfirmed(book: &Book, list: Option<&List>) -> Vec<Person> {
    list.map(|l| {
        l.friends
            .iter()
            .filter(|p| !book.friends.contains_key(&p.server_user_id))
            .cloned()
            .collect()
    })
    .unwrap_or_default()
}

/// You confirmed one the server listed, from another device or before this
/// one.
pub fn confirm(book: &mut Book, person: &Person, now: i64) {
    book.friends.insert(
        person.server_user_id.clone(),
        Entry { nickname: person.nickname.clone(), since: since(&person.at, now) },
    );
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Friend,
    Unconfirmed,
    Incoming,
    Outgoing,
    None,
}

pub fn state(book: &Book, list: Option<&List>, id: &str) -> State {
    if book.friends.contains_key(id) {
        return State::Friend;
    }
    let Some(list) = list else {
        return State::None;
    };
    let has = |ps: &[Person]| ps.iter().any(|p| p.server_user_id == id);
    if has(&list.friends) {
        State::Unconfirmed
    } else if has(&list.incoming) {
        State::Incoming
    } else if has(&list.outgoing) {
        State::Outgoing
    } else {
        State::None
    }
}

/// `outbound` in `watchFriendTraffic`: what this device does to the book
/// before the send goes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// `friend:request` and `friend:accept`: both are this device saying yes.
    Asked,
    /// `friend:remove`, `friend:cancel` and `user:block`.
    Dropped,
}

pub fn ask_for(event: &str) -> Option<Ask> {
    match event {
        "friend:request" | "friend:accept" => Some(Ask::Asked),
        "friend:remove" | "friend:cancel" | "user:block" => Some(Ask::Dropped),
        _ => None,
    }
}

pub fn note_outbound(book: &mut Book, event: &str, server_user_id: &str, now: i64) {
    if server_user_id.is_empty() {
        return;
    }
    match ask_for(event) {
        Some(Ask::Asked) => {
            book.asked.insert(server_user_id.to_string(), now);
        }
        Some(Ask::Dropped) => {
            book.friends.remove(server_user_id);
            book.asked.remove(server_user_id);
        }
        None => {}
    }
}

/// `friend:request:incoming` is held back where the contact settings would
/// refuse a message, and rate limited by the same window.
pub fn request_allowed(prefs: &Prefs) -> bool {
    prefs.messages != Rule::Nobody
}

// ── What the panel draws ────────────────────────────────────────────────────

/// A row carries the server as well as the person: each friendship is one
/// server's, and the same name on two of them is two people as far as this
/// client can tell (GRYT-1134).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub host: String,
    pub server_user_id: String,
    pub name: String,
    /// Whether the member list on that server carries them right now.
    pub present: bool,
}

/// `rowOf`: the member list's nickname wins, then the server's, then a word
/// rather than a blank.
pub fn row_name(member_nickname: Option<&str>, person_nickname: Option<&str>) -> String {
    for candidate in [member_nickname, person_nickname] {
        if let Some(n) = candidate.map(str::trim).filter(|n| !n.is_empty()) {
            return n.to_string();
        }
    }
    "Somebody".into()
}

/// Matched on the name and on the server, like the conversation list.
pub fn matches(row: &Row, server_name: &str, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    needle.is_empty()
        || row.name.to_lowercase().contains(&needle)
        || server_name.to_lowercase().contains(&needle)
}

/// A name on two rows names its server, the same as the conversation list.
pub fn clashes(rows: &[Row]) -> BTreeSet<String> {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for r in rows {
        *seen.entry(r.name.as_str()).or_default() += 1;
    }
    seen.into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Sorted by name, which is `localeCompare` there. Case folded so Åse and
/// åse land together rather than at opposite ends.
pub fn by_name(rows: &mut [Row]) {
    rows.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.host.cmp(&b.host))
    });
}

pub const WANTS_LINE: &str = "Wants to be friends";
pub const UNCONFIRMED_LINE: &str = "The server says you\u{2019}re friends. Until you add them here, they can\u{2019}t call you on this device.";
pub const EMPTY_NOTE: &str = "No friends yet. Right-click somebody on a server, or open your conversation with them, and pick Add friend.";

pub fn no_match_note(query: &str) -> String {
    format!("Nobody matches \u{201c}{}\u{201d}.", query.trim())
}

/// The line under a friend's name: where they are, or that the server is not
/// carrying them at all.
pub fn status_line(
    present_status: Option<&str>,
    status_label: Option<&str>,
    game: Option<&str>,
    server_name: &str,
    clashing: bool,
) -> String {
    let Some(status) = present_status else {
        return format!("Not on {server_name} right now");
    };
    if status != "offline"
        && let Some(game) = game.map(str::trim).filter(|g| !g.is_empty())
    {
        return format!("Playing {game}");
    }
    let label = status_label.unwrap_or(status);
    if clashing {
        format!("{label} · {server_name}")
    } else {
        label.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn person(id: &str, nickname: Option<&str>) -> Person {
        Person {
            server_user_id: id.into(),
            nickname: nickname.map(str::to_string),
            at: "2026-11-01T10:00:00Z".into(),
        }
    }

    fn row(host: &str, name: &str) -> Row {
        Row {
            host: host.into(),
            server_user_id: format!("u-{name}"),
            name: name.into(),
            present: true,
        }
    }

    #[test]
    fn the_server_cannot_add_a_friend_this_device_never_asked_for() {
        let mut book = Book::default();
        let list = List { friends: vec![person("them", Some("Kari"))], ..Default::default() };
        assert!(!reconcile(&mut book, &list, 0));
        assert!(book.friends.is_empty());
        // It shows as something to answer by hand instead.
        assert_eq!(unconfirmed(&book, Some(&list)).len(), 1);
        assert_eq!(state(&book, Some(&list), "them"), State::Unconfirmed);
    }

    #[test]
    fn a_friendship_this_device_asked_for_is_taken_once_the_server_pairs_it() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:request", "them", 0);
        assert_eq!(state(&book, None, "them"), State::None);
        let list = List { friends: vec![person("them", Some("Kari"))], ..Default::default() };
        assert!(reconcile(&mut book, &list, 1000));
        assert_eq!(state(&book, Some(&list), "them"), State::Friend);
        // The ask is spent.
        assert!(book.asked.is_empty());
        assert!(unconfirmed(&book, Some(&list)).is_empty());
    }

    #[test]
    fn accepting_counts_as_asking() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:accept", "them", 0);
        assert!(book.asked.contains_key("them"));
    }

    #[test]
    fn a_removal_is_always_believed() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:request", "them", 0);
        reconcile(
            &mut book,
            &List { friends: vec![person("them", None)], ..Default::default() },
            0,
        );
        assert_eq!(book.friends.len(), 1);
        // The server stops listing them, so they go, with no ask needed.
        assert!(reconcile(&mut book, &List::default(), 0));
        assert!(book.friends.is_empty());
    }

    #[test]
    fn blocking_or_removing_here_drops_them_without_waiting_for_the_server() {
        for event in ["friend:remove", "friend:cancel", "user:block"] {
            let mut book = Book::default();
            book.friends.insert("them".into(), Entry { nickname: None, since: 0 });
            book.asked.insert("them".into(), 0);
            note_outbound(&mut book, event, "them", 0);
            assert!(book.friends.is_empty(), "{event}");
            assert!(book.asked.is_empty(), "{event}");
        }
    }

    #[test]
    fn a_list_already_on_its_way_cannot_take_the_ask_back() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:request", "them", 1000);
        // A list that crossed with the ask names nobody.
        reconcile(&mut book, &List::default(), 1000 + ASK_GRACE_MS);
        assert!(book.asked.contains_key("them"), "inside the grace");
        // Past it, with the server still saying nothing, the ask is dropped.
        reconcile(&mut book, &List::default(), 1000 + ASK_GRACE_MS + 1);
        assert!(book.asked.is_empty());
    }

    #[test]
    fn an_ask_the_server_shows_as_pending_is_kept_however_long_it_takes() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:request", "them", 0);
        let list = List { outgoing: vec![person("them", None)], ..Default::default() };
        reconcile(&mut book, &list, 10 * ASK_GRACE_MS);
        assert!(book.asked.contains_key("them"));
        assert_eq!(state(&book, Some(&list), "them"), State::Outgoing);
    }

    #[test]
    fn the_server_may_rename_a_friend_and_nothing_else() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:request", "them", 0);
        reconcile(
            &mut book,
            &List { friends: vec![person("them", Some("Kari"))], ..Default::default() },
            0,
        );
        let before = book.friends.get("them").unwrap().since;

        let renamed = List { friends: vec![person("them", Some("Kari B"))], ..Default::default() };
        assert!(reconcile(&mut book, &renamed, 99_999));
        let after = book.friends.get("them").unwrap();
        assert_eq!(after.nickname.as_deref(), Some("Kari B"));
        // The day you became friends is yours, not the server's to rewrite.
        assert_eq!(after.since, before);
    }

    #[test]
    fn a_list_carrying_no_nickname_is_not_a_rename() {
        let mut book = Book::default();
        note_outbound(&mut book, "friend:request", "them", 0);
        reconcile(
            &mut book,
            &List { friends: vec![person("them", Some("Kari"))], ..Default::default() },
            0,
        );
        assert!(!reconcile(
            &mut book,
            &List { friends: vec![person("them", None)], ..Default::default() },
            0
        ));
        assert_eq!(book.friends.get("them").unwrap().nickname.as_deref(), Some("Kari"));
    }

    #[test]
    fn confirming_one_the_server_listed_takes_it_into_the_book() {
        let mut book = Book::default();
        let p = person("them", Some("Kari"));
        let list = List { friends: vec![p.clone()], ..Default::default() };
        confirm(&mut book, &p, 0);
        assert_eq!(state(&book, Some(&list), "them"), State::Friend);
        assert!(unconfirmed(&book, Some(&list)).is_empty());
    }

    #[test]
    fn an_unparseable_stamp_falls_back_to_now_rather_than_to_1970() {
        let mut book = Book::default();
        let p = Person { server_user_id: "them".into(), nickname: None, at: "soon".into() };
        confirm(&mut book, &p, 12_345);
        assert_eq!(book.friends.get("them").unwrap().since, 12_345);
    }

    #[test]
    fn a_malformed_list_reads_as_empty_rather_than_failing() {
        assert!(parse_list(&json!("nope")).is_none());
        let list = parse_list(&json!({ "friends": "lots" })).unwrap();
        assert!(list.friends.is_empty());
        // A person with no id is not a person.
        let list = parse_list(&json!({
            "friends": [{ "nickname": "Kari" }, { "serverUserId": "them", "nickname": "Kari" }],
        }))
        .unwrap();
        assert_eq!(list.friends.len(), 1);
        assert_eq!(list.friends[0].server_user_id, "them");
    }

    #[test]
    fn a_request_notice_is_held_back_where_a_message_would_be() {
        assert!(!request_allowed(&Prefs { messages: Rule::Nobody, calls: Rule::Everyone }));
        assert!(request_allowed(&Prefs { messages: Rule::Friends, calls: Rule::Nobody }));
        assert!(request_allowed(&Prefs { messages: Rule::Everyone, calls: Rule::Nobody }));
    }

    #[test]
    fn a_row_takes_the_member_lists_name_first_and_never_draws_blank() {
        assert_eq!(row_name(Some("Kari"), Some("kari_1990")), "Kari");
        assert_eq!(row_name(None, Some("kari_1990")), "kari_1990");
        assert_eq!(row_name(Some("  "), Some("kari_1990")), "kari_1990");
        assert_eq!(row_name(None, None), "Somebody");
        assert_eq!(row_name(Some(""), Some("")), "Somebody");
    }

    #[test]
    fn a_name_on_two_servers_is_a_clash_and_one_server_is_not() {
        let rows = vec![row("a", "Kari"), row("b", "Kari"), row("a", "Jonas")];
        let clashing = clashes(&rows);
        assert!(clashing.contains("Kari"));
        assert!(!clashing.contains("Jonas"));
    }

    #[test]
    fn the_search_matches_the_server_as_well_as_the_name() {
        let r = row("127.0.0.1:5099", "Kari");
        assert!(matches(&r, "Gryt Rust POC", ""));
        assert!(matches(&r, "Gryt Rust POC", "kar"));
        assert!(matches(&r, "Gryt Rust POC", "rust"));
        assert!(!matches(&r, "Gryt Rust POC", "jonas"));
    }

    #[test]
    fn rows_sort_by_name_without_case_splitting_them() {
        let mut rows = vec![row("a", "ole"), row("a", "Kari"), row("a", "Ole")];
        by_name(&mut rows);
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            vec!["Kari", "ole", "Ole"]
        );
    }

    #[test]
    fn the_line_says_which_server_only_when_the_name_clashes() {
        assert_eq!(
            status_line(Some("online"), Some("Online"), None, "Bokhylla", false),
            "Online"
        );
        assert_eq!(
            status_line(Some("online"), Some("Online"), None, "Bokhylla", true),
            "Online · Bokhylla"
        );
    }

    #[test]
    fn a_game_wins_over_the_status_unless_they_are_offline() {
        assert_eq!(
            status_line(Some("online"), Some("Online"), Some("Factorio"), "B", true),
            "Playing Factorio"
        );
        // Offline keeps the label, clash and all: a game they are not here to
        // be playing is stale.
        assert_eq!(
            status_line(Some("offline"), Some("Offline"), Some("Factorio"), "B", true),
            "Offline · B"
        );
    }

    #[test]
    fn somebody_the_server_is_not_carrying_says_so_by_name() {
        assert_eq!(
            status_line(None, None, None, "Bokhylla", false),
            "Not on Bokhylla right now"
        );
    }
}
