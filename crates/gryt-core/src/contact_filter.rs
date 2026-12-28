use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::contact_prefs::{Prefs, Rule};
use crate::dm::Conversation;
use crate::member_keys::MemberKeyState;
use crate::peer_pins::Decision;

pub const FLOOD_LIMIT: usize = 5;
pub const FLOOD_WINDOW_MS: i64 = 10 * 60_000;
const MAX_CHATS: usize = 2000;
const GROUP_ANSWER_MS: i64 = 15_000;

pub fn direct_conversation_id(a: &str, b: &str) -> String {
    let mut pair = [a, b];
    pair.sort_unstable();
    let mut hasher = Sha256::new();
    hasher.update(pair.join("\0").as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("dm_{hex}")
}

#[derive(Debug, Clone)]
pub struct FloodLimiter {
    limit: usize,
    window_ms: i64,
    admitted: VecDeque<i64>,
}

impl Default for FloodLimiter {
    fn default() -> Self {
        Self::new(FLOOD_LIMIT, FLOOD_WINDOW_MS)
    }
}

impl FloodLimiter {
    pub fn new(limit: usize, window_ms: i64) -> Self {
        Self { limit, window_ms, admitted: VecDeque::new() }
    }

    pub fn admit(&mut self, now: i64) -> bool {
        while self.admitted.front().is_some_and(|t| now - t >= self.window_ms) {
            self.admitted.pop_front();
        }
        if self.admitted.len() >= self.limit {
            return false;
        }
        self.admitted.push_back(now);
        true
    }
}

// What this device knows by itself about who may write and call. Never filled in from what the server says.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LetIn {
    // By server id, each with the identity key they had then. None until that person has one.
    pub people: BTreeMap<String, Option<String>>,
    pub chats: BTreeSet<String>,
    // Requests deleted here, with when the last message in them was.
    pub deleted: BTreeMap<String, String>,
    // Chats you wrote in whose other side isn't known yet: the archive only has the chat's id.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub written: BTreeSet<String>,
    pub seeded: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Guard {
    pub me: String,
    pub prefs: Prefs,
    pub list: LetIn,
    friends: BTreeSet<String>,
    keys: BTreeMap<String, String>,
    listed: Vec<Conversation>,
    asked: Vec<Conversation>,
    expected: BTreeSet<String>,
    expect_group_until: i64,
    limiter: FloodLimiter,
    burst: BTreeSet<String>,
}

fn other(c: &Conversation) -> Option<&str> {
    c.other.as_ref().or(c.members.first()).map(|p| p.server_user_id.as_str()).filter(|_| !c.is_group())
}

impl Guard {
    pub fn knows(&self, id: &str) -> bool {
        match self.list.people.get(id) {
            None => false,
            Some(None) => true,
            Some(Some(then)) => self.keys.get(id).is_none_or(|now| now == then),
        }
    }

    fn let_person_in(&mut self, id: &str) {
        self.list.people.insert(id.to_string(), self.keys.get(id).cloned());
    }

    fn is_pair(&self, conversation_id: &str, id: &str) -> bool {
        id != self.me && direct_conversation_id(&self.me, id) == conversation_id
    }

    fn anyone(&self, conversation_id: &str) -> bool {
        self.prefs.messages == Rule::Everyone && !self.burst.contains(conversation_id)
    }

    fn allowed(&self, c: &Conversation) -> bool {
        let known = match other(c) {
            Some(id) => self.is_pair(&c.conversation_id, id) && self.knows(id),
            None => c.members.iter().any(|m| self.knows(&m.server_user_id)),
        };
        known || self.list.chats.contains(&c.conversation_id) || self.anyone(&c.conversation_id)
    }

    pub fn chats(&self) -> Vec<Conversation> {
        self.listed.iter().filter(|c| self.allowed(c)).cloned().collect()
    }

    pub fn requests(&self) -> Vec<Conversation> {
        let asked = |c: &Conversation| self.asked.iter().any(|a| a.conversation_id == c.conversation_id);
        let held = self.listed.iter().filter(|c| !asked(c) && !self.allowed(c) && (c.is_group() || c.last_message_at.is_some()));
        self.asked.iter().chain(held).filter(|c| !self.list.deleted.get(&c.conversation_id).is_some_and(|at| c.last_message_at.as_deref().unwrap_or_default() <= at.as_str())).cloned().collect()
    }

    fn remember(&mut self, conversation_id: &str) {
        self.list.chats.insert(conversation_id.to_string());
        while self.list.chats.len() > MAX_CHATS {
            self.list.chats.pop_first();
        }
    }

    fn place_written(&mut self) {
        for c in self.listed.iter().chain(&self.asked).cloned().collect::<Vec<_>>() {
            if self.list.written.remove(&c.conversation_id)
                && let Some(id) = other(&c).filter(|id| self.is_pair(&c.conversation_id, id))
            {
                self.let_person_in(id);
            }
        }
    }

    pub fn set_list(&mut self, list: Vec<Conversation>) {
        self.listed = list;
        self.place_written();
        if self.list.seeded {
            return;
        }
        // The one time the server's list counts: an install from before this list was kept.
        self.list.seeded = true;
        for c in self.listed.clone() {
            if self.asked.iter().any(|a| a.conversation_id == c.conversation_id) {
                continue;
            }
            if let Some(id) = other(&c) {
                self.let_person_in(id);
            }
            self.remember(&c.conversation_id);
        }
    }

    pub fn set_asked(&mut self, list: Vec<Conversation>) {
        self.asked = list;
    }

    pub fn opened(&mut self, c: Conversation, now: i64) {
        let id = c.conversation_id.clone();
        let mine = self.expected.remove(&id) || (c.is_group() && now < self.expect_group_until);
        let new = !self.listed.iter().any(|l| l.conversation_id == id);
        if mine {
            self.remember(&id);
        } else if new && self.prefs.messages == Rule::Everyone && !self.known_without_rule(&c) && !self.limiter.admit(now) {
            self.burst.insert(id.clone());
        }
        match self.listed.iter_mut().find(|l| l.conversation_id == id) {
            Some(l) => *l = c,
            None => self.listed.push(c),
        }
        self.place_written();
    }

    fn known_without_rule(&self, c: &Conversation) -> bool {
        self.list.chats.contains(&c.conversation_id) || c.members.iter().chain(&c.other).any(|m| self.knows(&m.server_user_id))
    }

    pub fn left(&mut self, conversation_id: &str) {
        self.listed.retain(|c| c.conversation_id != conversation_id);
        self.list.chats.remove(conversation_id);
    }

    // The server only says when it's asked for the list.
    pub fn written(&mut self, conversation_id: &str, at: &str) {
        for c in self.listed.iter_mut().chain(&mut self.asked).filter(|c| c.conversation_id == conversation_id) {
            if crate::dm::is_newer(at, c.last_message_at.as_deref()) {
                c.last_message_at = Some(at.into());
            }
        }
    }

    pub fn expect_open(&mut self, id: &str) {
        self.expected.insert(direct_conversation_id(&self.me, id));
    }

    pub fn expect_group(&mut self, now: i64) {
        self.expect_group_until = now + GROUP_ANSWER_MS;
    }

    pub fn set_keys<'a>(&mut self, keys: impl IntoIterator<Item = (&'a str, String)>) {
        for (id, key) in keys {
            if let Some(then @ None) = self.list.people.get_mut(id) {
                *then = Some(key.clone());
            }
            self.keys.insert(id.to_string(), key);
        }
    }

    pub fn set_friends(&mut self, friends: BTreeSet<String>) {
        for id in self.friends.difference(&friends) {
            self.list.people.remove(id);
        }
        for id in friends.difference(&self.friends).cloned().collect::<Vec<_>>() {
            if !self.list.people.contains_key(&id) {
                self.let_person_in(&id);
            }
        }
        self.friends = friends;
    }

    // After the list is read: friends confirmed before there was one are in it from here on.
    pub fn restore_friends(&mut self) {
        let friends = std::mem::take(&mut self.friends);
        self.set_friends(friends);
    }

    pub fn let_in_all(&mut self, people: Vec<String>, chats: Vec<String>) {
        people.iter().for_each(|id| self.let_person_in(id));
        chats.iter().for_each(|id| self.remember(id));
    }

    pub fn shut_out(&mut self, id: &str) {
        self.list.people.remove(id);
    }

    // Whether a message comes in as usual. When not, it's a request here, whatever the server called it.
    pub fn message(&mut self, conversation_id: &str, sender: &str, now: i64) -> bool {
        if !conversation_id.starts_with("dm_") || sender == self.me {
            return true;
        }
        let chat = self.listed.iter().find(|c| c.conversation_id == conversation_id).cloned();
        if sender == "system" {
            return chat.is_some_and(|c| self.allowed(&c));
        }
        if self.asked.iter().any(|c| c.conversation_id == conversation_id) {
            return false;
        }
        let known = match &chat {
            Some(c) if c.is_group() => self.known_without_rule(c),
            _ => self.is_pair(conversation_id, sender) && self.knows(sender),
        };
        let ok = known || (self.anyone(conversation_id) && (self.list.chats.contains(conversation_id) || self.limiter.admit(now)));
        if ok {
            self.remember(conversation_id);
        } else {
            self.list.chats.remove(conversation_id);
            if self.prefs.messages == Rule::Everyone {
                self.burst.insert(conversation_id.to_string());
            }
        }
        ok
    }

    pub fn ring(&self, conversation_id: &str, from: &str) -> bool {
        if self.prefs.messages == Rule::Nobody || self.prefs.calls == Rule::Nobody || self.asked.iter().any(|c| c.conversation_id == conversation_id) {
            return false;
        }
        let may_call = self.prefs.calls == Rule::Everyone || self.knows(from);
        let may_write = match self.listed.iter().find(|c| c.conversation_id == conversation_id) {
            Some(c) if c.is_group() => self.allowed(c),
            _ => self.is_pair(conversation_id, from) && (self.knows(from) || self.anyone(conversation_id)),
        };
        may_call && may_write
    }

    // You wrote in it, on any of your devices.
    pub fn wrote(&mut self, conversation_id: &str) {
        let c = self.listed.iter().chain(&self.asked).find(|c| c.conversation_id == conversation_id);
        let id = c.and_then(other).map(String::from).or_else(|| self.keys.keys().find(|id| self.is_pair(conversation_id, id)).cloned());
        match id.filter(|id| self.is_pair(conversation_id, id)) {
            Some(id) => self.let_person_in(&id),
            None => drop(self.list.written.insert(conversation_id.to_string())),
        }
        self.remember(conversation_id);
        self.list.deleted.remove(conversation_id);
    }

    // True when the server is waiting for the answer too.
    pub fn answer(&mut self, conversation_id: &str, accept: bool) -> bool {
        let asked = self.asked.iter().position(|c| c.conversation_id == conversation_id).map(|at| self.asked.remove(at));
        let held = self.listed.iter().find(|c| c.conversation_id == conversation_id);
        let Some(c) = asked.clone().or(held.cloned()) else { return false };
        if accept {
            if let Some(id) = other(&c) {
                self.let_person_in(id);
            }
            self.remember(conversation_id);
            self.list.deleted.remove(conversation_id);
            if !self.listed.iter().any(|l| l.conversation_id == conversation_id) {
                self.listed.push(c);
            }
        } else {
            self.list.chats.remove(conversation_id);
            self.list.deleted.insert(conversation_id.to_string(), c.last_message_at.unwrap_or(c.created_at));
        }
        asked.is_some()
    }
}

// The identity key each member shows now. One the server can't account for matches nobody.
pub fn keys_now(states: &BTreeMap<String, MemberKeyState>) -> Vec<(&str, String)> {
    let key = |d: &Decision| match d {
        Decision::First(v) | Decision::Known { verified: v, .. } | Decision::Changed { verified: v, .. } => Some(v.identity_thumbprint.clone()),
        Decision::Claimed { .. } | Decision::Conflict { .. } => Some("claimed".into()),
        Decision::None | Decision::Unusable(_) => None,
    };
    states.iter().filter(|(_, s)| !s.is_self).filter_map(|(id, s)| Some((id.as_str(), key(&s.decision)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DM: &str = "dm";

    fn chat(id: &str, kind: &str, members: &[&str], last: Option<&str>) -> Conversation {
        let members: Vec<_> = members.iter().map(|m| serde_json::json!({ "server_user_id": m, "nickname": m })).collect();
        serde_json::from_value(serde_json::json!({ "conversation_id": id, "kind": kind, "members": members, "other": members[0], "last_message_at": last })).unwrap()
    }

    fn with(id: &str) -> String {
        direct_conversation_id("me", id)
    }

    fn dm(id: &str) -> Conversation {
        chat(&with(id), DM, &[id], Some("2026-12-28T10:00:00.000Z"))
    }

    fn fresh() -> Guard {
        Guard { me: "me".into(), list: LetIn { seeded: true, ..Default::default() }, ..Default::default() }
    }

    fn ids(list: Vec<Conversation>) -> Vec<String> {
        list.into_iter().map(|c| c.conversation_id).collect()
    }

    fn rules(messages: Rule, calls: Rule) -> Prefs {
        Prefs { messages, calls }
    }

    #[test]
    fn a_direct_id_is_the_servers_own_and_the_same_either_way_round() {
        assert_eq!(direct_conversation_id("alice", "bob"), "dm_141a4cd242b67e82edf4a78bb418d40a");
        assert_eq!(direct_conversation_id("bob", "alice"), "dm_141a4cd242b67e82edf4a78bb418d40a");
        assert_eq!(direct_conversation_id("user_61ec6dd2-105f-4940-a5ca-f35cc203e7dc", "user_2a7dde95-0a7c-4c1f-9782-ffe200fe412b"), "dm_4c09d6ffad172e0566fda374d219eb4a");
    }

    #[test]
    fn the_flood_window_slides_rather_than_resetting() {
        let mut limiter = FloodLimiter::new(2, 1000);
        assert_eq!([0, 100, 200, 1001, 1002].map(|t| limiter.admit(t)), [true, true, false, true, false]);
    }

    #[test]
    fn a_server_that_says_somebody_was_accepted_is_not_believed() {
        let mut g = fresh();
        g.set_list(vec![dm("them")]);
        assert_eq!((ids(g.chats()), ids(g.requests())), (vec![], vec![with("them")]));
        g.opened(dm("them"), 0);
        assert!(!g.message(&with("them"), "them", 0) && !g.ring(&with("them"), "them"));
        assert!(!g.message(&with("them"), "system", 0));
        assert!(!g.answer(&with("them"), true), "the server isn't waiting for this one");
        assert_eq!((ids(g.chats()), ids(g.requests())), (vec![with("them")], vec![]));
        assert!(g.message(&with("them"), "them", 0) && g.ring(&with("them"), "them"), "accepting lets them call too");
    }

    #[test]
    fn a_message_delivered_straight_away_is_a_request_all_the_same() {
        let mut g = fresh();
        assert!(!g.message(&with("them"), "them", 0));
        assert!(!g.message("dm_made_up", "them", 0));
        assert!(g.message("general", "them", 0) && g.message(&with("them"), "me", 0));
        g.opened(dm("them"), 0);
        assert_eq!(ids(g.requests()), [with("them")]);
    }

    #[test]
    fn somebody_else_behind_an_accepted_id_starts_over() {
        let mut g = fresh();
        g.set_keys([("them", "key-1".to_string())]);
        g.set_list(vec![dm("them")]);
        g.answer(&with("them"), true);
        g.set_keys([("them", "key-1".to_string())]);
        assert!(g.message(&with("them"), "them", 0));
        g.set_keys([("them", "key-2".to_string())]);
        assert!(!g.ring(&with("them"), "them") && !g.message(&with("them"), "them", 0));
        assert_eq!(ids(g.requests()), [with("them")]);
        g.answer(&with("them"), true);
        assert!(g.ring(&with("them"), "them"));
        g.set_keys([("them", "key-1".to_string())]);
        assert!(!g.knows("them"), "nor does the old one count any more");
    }

    #[test]
    fn a_friend_with_a_new_key_is_asked_about_and_one_without_keeps_the_first() {
        let mut g = fresh();
        g.set_friends(BTreeSet::from(["a".to_string(), "b".into()]));
        assert!(g.knows("a") && g.knows("b"));
        g.set_keys([("a", "1".to_string())]);
        g.set_keys([("a", "2".to_string())]);
        g.set_friends(BTreeSet::from(["a".to_string(), "b".into()]));
        assert!(!g.knows("a") && g.knows("b"));
        g.set_friends(BTreeSet::from(["a".to_string()]));
        assert!(!g.knows("b"), "unfriending ends it");
    }

    #[test]
    fn an_older_install_keeps_its_chats_and_only_the_first_list_counts() {
        let mut g = Guard { me: "me".into(), ..Default::default() };
        g.set_asked(vec![dm("asking")]);
        g.set_list(vec![dm("a"), chat("dm_g1", "group", &["x", "y"], None), dm("asking")]);
        assert_eq!(ids(g.chats()), [with("a"), "dm_g1".into()]);
        assert_eq!(ids(g.requests()), [with("asking")]);
        assert!(g.message(&with("a"), "a", 0) && g.message("dm_g1", "x", 0));
        g.set_list(vec![dm("a"), dm("late")]);
        assert_eq!((ids(g.chats()), ids(g.requests())), (vec![with("a")], vec![with("asking"), with("late")]));
    }

    #[test]
    fn your_own_message_lets_them_in_on_every_device() {
        let mut g = fresh();
        g.set_keys([("them", "k".to_string())]);
        g.wrote(&with("them"));
        assert_eq!(g.list.people["them"].as_deref(), Some("k"));
        g.set_list(vec![dm("them")]);
        assert_eq!(ids(g.chats()), [with("them")]);
        assert!(g.message(&with("them"), "them", 0) && g.ring(&with("them"), "them"));
    }

    #[test]
    fn a_deleted_request_comes_back_only_with_something_newer() {
        let mut g = fresh();
        g.set_asked(vec![dm("them")]);
        assert!(g.answer(&with("them"), false), "the server hears about it");
        g.set_list(vec![dm("them")]);
        assert!(g.requests().is_empty() && g.chats().is_empty());
        g.written(&with("them"), "2026-12-28T11:00:00.000Z");
        assert_eq!(ids(g.requests()), [with("them")]);
    }

    #[test]
    fn opening_a_chat_yourself_shows_it_and_lets_nobody_in() {
        let mut g = fresh();
        g.expect_open("them");
        g.opened(chat(&with("them"), DM, &["them"], None), 0);
        assert_eq!(ids(g.chats()), [with("them")]);
        assert!(!g.ring(&with("them"), "them"));
        assert!(!g.message(&with("them"), "them", 0));
        g.expect_group(1_000);
        g.opened(chat("dm_g1", "group", &["x"], None), 2_000);
        g.opened(chat("dm_g2", "group", &["x"], None), 90_000);
        assert_eq!((ids(g.chats()), ids(g.requests())), (vec!["dm_g1".into()], vec!["dm_g2".to_string()]), "the first is empty, so it isn't a request");
    }

    #[test]
    fn a_group_comes_in_with_somebody_you_let_in() {
        let mut g = fresh();
        g.set_friends(BTreeSet::from(["pal".to_string()]));
        g.opened(chat("dm_g1", "group", &["x", "pal"], None), 0);
        g.opened(chat("dm_g2", "group", &["x", "y"], None), 0);
        assert_eq!((ids(g.chats()), ids(g.requests())), (vec!["dm_g1".into()], vec!["dm_g2".to_string()]));
        assert!(g.message("dm_g1", "x", 0) && !g.message("dm_g2", "x", 0));
        assert!(g.ring("dm_g1", "pal") && !g.ring("dm_g1", "x"));
    }

    #[test]
    fn the_settings_decide_for_strangers_and_nobody_means_nobody_for_calls() {
        let mut g = fresh();
        g.set_friends(BTreeSet::from(["pal".to_string()]));
        g.set_list(vec![dm("them"), dm("pal")]);
        g.prefs = rules(Rule::Everyone, Rule::Friends);
        assert_eq!(g.chats().len(), 2);
        assert!(!g.ring(&with("them"), "them") && g.ring(&with("pal"), "pal"));
        g.prefs = rules(Rule::Everyone, Rule::Everyone);
        assert!(g.ring(&with("them"), "them"));
        g.prefs = rules(Rule::Nobody, Rule::Nobody);
        assert!(!g.ring(&with("pal"), "pal"));
        assert!(!g.message(&with("them"), "them", 0) && g.message(&with("pal"), "pal", 0));
        g.prefs = rules(Rule::Friends, Rule::Nobody);
        assert!(!g.ring(&with("pal"), "pal"));
    }

    #[test]
    fn a_burst_of_new_chats_waits_even_when_anyone_may_write() {
        let mut g = fresh();
        g.prefs = rules(Rule::Everyone, Rule::Everyone);
        for n in 0..FLOOD_LIMIT + 2 {
            g.opened(dm(&format!("u{n}")), 0);
        }
        assert_eq!((g.chats().len(), g.requests().len()), (FLOOD_LIMIT, 2));
    }

    #[test]
    fn only_a_pending_request_from_the_server_overrules_this_device() {
        let mut g = fresh();
        g.set_friends(BTreeSet::from(["them".to_string()]));
        g.set_asked(vec![dm("them")]);
        assert!(!g.message(&with("them"), "them", 0) && !g.ring(&with("them"), "them"));
        assert_eq!(ids(g.requests()), [with("them")]);
    }
}
