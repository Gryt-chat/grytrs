use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::dm_archive::{self, Content, HistoryEntry};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub const TRIES: u32 = 3;
const KEEP: i64 = 7 * DAY;
const AGAIN: [i64; TRIES as usize] = [10 * MINUTE, HOUR, 6 * HOUR];
const UNHEARD_AGAIN: i64 = 6 * HOUR;
const ONLINE_GAPS: [i64; 4] = [MINUTE, 10 * MINUTE, HOUR, 6 * HOUR];
pub const PER_MINUTE: usize = 3;
pub const SHARE_MAX: usize = 1000;
const ANSWER_GAP: i64 = 10 * MINUTE;
const ANSWERS_PER_DAY: usize = 6;
pub const ADOPT_PER_DAY: usize = 2 * SHARE_MAX;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub peer: String,
    pub since: i64,
    pub tries: u32,
    pub next: i64,
    pub last: i64,
    pub unheard: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Asks {
    asks: BTreeMap<String, Ask>,
    #[serde(skip)]
    sent: VecDeque<i64>,
    #[serde(default, skip_serializing_if = "Limits::is_empty")]
    pub limits: Limits,
}

impl Asks {
    pub fn want(&mut self, conversation_id: &str, peer: &str, now: i64) {
        self.asks.entry(conversation_id.into()).or_insert_with(|| Ask { peer: peer.into(), since: now, tries: 0, next: now, last: 0, unheard: 0 });
    }

    // Asked by hand: tried again from the start, and it goes now rather than from `due`.
    pub fn again(&mut self, conversation_id: &str, peer: &str, now: i64) {
        self.asks.insert(conversation_id.into(), Ask { peer: peer.into(), since: now, tries: 0, next: now + UNHEARD_AGAIN, last: now, unheard: 0 });
        self.sent.push_back(now);
    }

    pub fn due(&mut self, now: i64, online: impl Fn(&str) -> bool) -> Vec<String> {
        self.limits.forget_old(now);
        self.asks.retain(|_, a| now - a.since < KEEP && (a.tries < TRIES || now < a.next));
        while self.sent.front().is_some_and(|t| now - t >= MINUTE) {
            self.sent.pop_front();
        }
        let mut out = Vec::new();
        for (conversation_id, a) in self.asks.iter_mut() {
            if self.sent.len() >= PER_MINUTE {
                break;
            }
            let came_online = a.unheard > 0 && now - a.last >= ONLINE_GAPS[(a.unheard as usize - 1).min(ONLINE_GAPS.len() - 1)] && online(&a.peer);
            if a.tries < TRIES && (now >= a.next || came_online) {
                (a.next, a.last) = (now + UNHEARD_AGAIN, now);
                self.sent.push_back(now);
                out.push(conversation_id.clone());
            }
        }
        out
    }

    // `heard` is the server's answer: whether any device of theirs was there to be asked.
    pub fn sent(&mut self, conversation_id: &str, heard: bool, now: i64) {
        let Some(a) = self.asks.get_mut(conversation_id) else { return };
        if heard {
            a.unheard = 0;
            a.tries += 1;
            a.next = now + AGAIN[(a.tries as usize - 1).min(AGAIN.len() - 1)];
        } else {
            a.unheard += 1;
            a.next = now + UNHEARD_AGAIN;
        }
    }

    pub fn answered(&mut self, conversation_id: &str) -> bool {
        self.asks.remove(conversation_id).is_some()
    }

    pub fn next_due(&self) -> Option<i64> {
        let free = if self.sent.len() >= PER_MINUTE { self.sent.front().map_or(i64::MIN, |t| t + MINUTE) } else { i64::MIN };
        self.asks.values().map(|a| a.next).min().map(|next| next.max(free))
    }

    pub fn get(&self, conversation_id: &str) -> Option<&Ask> {
        self.asks.get(conversation_id)
    }

    pub fn is_empty(&self) -> bool {
        self.asks.is_empty() && self.limits.is_empty()
    }
}

// Both servers derive a 1:1 chat's id from its pair, so a chat relisted with someone else fails here.
pub fn may_answer(conversation_id: &str, members: &[String], me: &str, from: &str, known: bool) -> Option<String> {
    let [a, b] = members else { return None };
    let peer = if a == me { b } else if b == me { a } else { return None };
    let ok = peer != me && crate::contact_filter::direct_conversation_id(me, peer) == conversation_id && (from == me || (from == peer && known));
    ok.then(|| peer.clone())
}

pub fn share(mut entries: Vec<HistoryEntry>) -> Vec<Content> {
    entries.sort_by_key(|e| e.sent_at);
    let newest = entries.split_off(entries.len().saturating_sub(SHARE_MAX));
    dm_archive::history_batches(newest, || crate::bug_report::uuid_v4(crate::seed::generate_seed()[..16].try_into().expect("16 of 32")))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default)]
    answers: BTreeMap<String, VecDeque<i64>>,
    #[serde(default)]
    adopted: BTreeMap<String, (i64, usize)>,
}

impl Limits {
    pub fn copy_to(&mut self, conversation_id: &str, members: &[String], me: &str, from: &str, known: bool, now: i64) -> Option<String> {
        let peer = may_answer(conversation_id, members, me, from, known)?;
        self.answer(conversation_id, from, now).then_some(peer)
    }

    pub fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.adopted.is_empty()
    }

    pub fn forget_old(&mut self, now: i64) {
        self.answers.retain(|_, given| given.back().is_some_and(|t| now - t < DAY));
        self.adopted.retain(|_, (start, _)| now - *start < DAY);
    }

    pub fn answer(&mut self, conversation_id: &str, from: &str, now: i64) -> bool {
        let given = self.answers.entry(format!("{conversation_id} {from}")).or_default();
        while given.front().is_some_and(|t| now - t >= DAY) {
            given.pop_front();
        }
        if given.back().is_some_and(|t| now - t < ANSWER_GAP) || given.len() >= ANSWERS_PER_DAY {
            return false;
        }
        given.push_back(now);
        true
    }

    // What a copy may add: lines by people in the chat, new here, up to a day's worth.
    pub fn admit(&mut self, conversation_id: &str, members: &[String], have: impl Fn(&str) -> bool, content: Content, now: i64) -> Content {
        let Content::History { id, entries } = content else { return content };
        let (start, used) = self.adopted.entry(conversation_id.into()).or_insert((now, 0));
        if now - *start >= DAY {
            (*start, *used) = (now, 0);
        }
        let mut kept: Vec<HistoryEntry> = Vec::new();
        for e in entries {
            if !members.contains(&e.sender_id) || have(&e.id) || kept.iter().any(|k| k.id == e.id) {
                continue;
            }
            if *used >= ADOPT_PER_DAY {
                break;
            }
            *used += 1;
            kept.push(e);
        }
        Content::History { id, entries: kept }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dm_archive::{Archive, Read};

    const ME: &str = "me";
    const FRIEND: &str = "friend";
    const C: &str = "dm_2f3186226ca901b71ff36a6b9cd6baa0";
    const MALLORY: &str = "mallory";

    fn line(id: &str, sender: &str, at: i64) -> HistoryEntry {
        HistoryEntry { id: id.into(), sender_id: sender.into(), sent_at: at, text: format!("line {id}"), reply_to: None, attachments: None, reactions: Vec::new() }
    }

    fn members() -> Vec<String> {
        vec![ME.into(), FRIEND.into()]
    }

    struct Device {
        me: &'static str,
        archive: Archive,
        asks: Asks,
        limits: Limits,
        online: bool,
    }

    impl Device {
        fn new(me: &'static str) -> Self {
            Device { me, archive: Archive::default(), asks: Asks::default(), limits: Limits::default(), online: true }
        }

        fn say(&mut self, sender: &str, id: &str, at: i64) {
            self.archive.apply(C, sender, None, Content::Message { id: id.into(), text: format!("line {id}"), reply_to: None, attachments: None }, at);
        }

        fn ids(&self) -> Vec<String> {
            self.archive.messages(C).iter().map(|m| m.message_id.clone()).collect()
        }

        fn answer(&mut self, from: &str, trusted: bool, now: i64) -> Vec<Vec<u8>> {
            if self.limits.copy_to(C, &members(), self.me, from, trusted, now).is_none() {
                return Vec::new();
            }
            share(self.archive.history(C)).iter().map(dm_archive::encode).collect()
        }

        fn receive(&mut self, sender: &str, bytes: &[u8], now: i64) {
            let Read::Content(content) = dm_archive::read(bytes) else { panic!("unreadable") };
            if matches!(content, Content::History { .. }) {
                self.asks.answered(C);
            }
            let archive = &self.archive;
            let content = self.limits.admit(C, &members(), |id| archive.messages(C).iter().any(|m| m.message_id == id), content, now);
            self.archive.apply(C, sender, None, content, now);
        }
    }

    // The server's part: an ask reaches the friend only while they're online.
    fn relay(asker: &mut Device, friend: &mut Device, now: i64) -> bool {
        let mut heard = false;
        for c in asker.asks.due(now, |_| friend.online) {
            heard = friend.online;
            asker.asks.sent(&c, heard, now);
            if heard {
                for batch in friend.answer(asker.me, true, now) {
                    asker.receive(friend.me, &batch, now);
                }
            }
        }
        heard
    }

    fn talked() -> (Device, Device) {
        let (mut phone, mut friend) = (Device::new(ME), Device::new(FRIEND));
        for (i, who) in [ME, FRIEND, ME].into_iter().enumerate() {
            let id = format!("m{i}");
            phone.say(who, &id, i as i64 + 1);
            friend.say(who, &id, i as i64 + 1);
        }
        friend.say(FRIEND, "missed", 10);
        (phone, friend)
    }

    #[test]
    fn an_ask_after_joining_brings_the_missed_line_in_order() {
        let (mut phone, mut friend) = talked();
        phone.asks.want(C, FRIEND, 100);
        assert!(relay(&mut phone, &mut friend, 100));
        assert_eq!(phone.ids(), ["m0", "m1", "m2", "missed"]);
        assert!(phone.asks.is_empty(), "the copy ends the ask");
        let shared = phone.archive.messages(C).iter().find(|m| m.message_id == "missed").unwrap();
        assert_eq!((shared.sender_id.as_str(), shared.shared_by.as_deref()), (FRIEND, Some(FRIEND)));
    }

    #[test]
    fn a_friend_offline_gets_nothing_and_the_chat_still_works() {
        let (mut phone, mut friend) = talked();
        friend.online = false;
        phone.asks.want(C, FRIEND, 100);
        assert!(!relay(&mut phone, &mut friend, 100));
        assert_eq!(phone.asks.get(C).map(|a| (a.tries, a.unheard)), Some((0, 1)), "an ask nobody heard isn't a try");
        phone.say(FRIEND, "live", 101);
        phone.say(ME, "reply", 102);
        assert_eq!(phone.ids(), ["m0", "m1", "m2", "live", "reply"]);
    }

    #[test]
    fn the_ask_goes_again_when_the_friend_comes_online() {
        let (mut phone, mut friend) = talked();
        friend.online = false;
        phone.asks.want(C, FRIEND, 0);
        relay(&mut phone, &mut friend, 0);
        assert!(phone.asks.due(30_000, |_| true).is_empty(), "not straight away");
        assert!(phone.asks.due(2 * MINUTE, |_| false).is_empty(), "not while they're away");
        friend.online = true;
        assert!(relay(&mut phone, &mut friend, 2 * MINUTE));
        assert!(phone.ids().contains(&"missed".to_string()));
    }

    #[test]
    fn an_ask_nobody_answers_is_dropped_after_three_tries() {
        let mut asks = Asks::default();
        asks.want(C, FRIEND, 0);
        let mut at = 0;
        let mut tries = 0;
        while at < KEEP {
            for c in asks.due(at, |_| true) {
                asks.sent(&c, true, at);
                tries += 1;
            }
            at += MINUTE;
        }
        assert_eq!(tries, TRIES);
        assert!(asks.is_empty());
        assert_eq!(asks.next_due(), None);
    }

    #[test]
    fn an_ask_is_kept_a_week_at_most() {
        let mut asks = Asks::default();
        asks.want(C, FRIEND, 0);
        for c in asks.due(0, |_| false) {
            asks.sent(&c, false, 0);
        }
        assert!(!asks.is_empty());
        assert!(asks.due(KEEP, |_| true).is_empty());
        assert!(asks.is_empty());
    }

    #[test]
    fn joining_again_doesnt_start_the_tries_over_but_asking_by_hand_does() {
        let mut asks = Asks::default();
        asks.want(C, FRIEND, 0);
        let c = asks.due(0, |_| true);
        asks.sent(&c[0], true, 0);
        asks.want(C, FRIEND, 1);
        assert_eq!(asks.get(C).unwrap().tries, 1);
        asks.again(C, FRIEND, 2);
        assert_eq!(asks.get(C).unwrap().tries, 0);
        assert!(asks.due(3, |_| true).is_empty(), "a hand ask has just gone");
    }

    #[test]
    fn no_more_than_three_asks_a_minute() {
        let mut asks = Asks::default();
        for i in 0..5 {
            asks.want(&format!("dm_{i}"), FRIEND, 0);
        }
        assert_eq!(asks.due(0, |_| true).len(), PER_MINUTE);
        assert!(asks.due(1_000, |_| true).is_empty());
        assert_eq!(asks.next_due(), Some(MINUTE), "the rest wait for the minute to pass, not busily");
        assert_eq!(asks.due(MINUTE, |_| true).len(), 2);
    }

    #[test]
    fn a_second_copy_adds_nothing_twice() {
        let (mut phone, mut friend) = talked();
        phone.asks.want(C, FRIEND, 0);
        relay(&mut phone, &mut friend, 0);
        let before = phone.ids();
        for batch in friend.answer(ME, true, ANSWER_GAP) {
            phone.receive(FRIEND, &batch, ANSWER_GAP);
        }
        assert_eq!(phone.ids(), before);
    }

    #[test]
    fn a_copy_cant_speak_for_someone_outside_the_chat_or_change_a_line() {
        let mut phone = Device::new(ME);
        phone.say(ME, "mine", 1);
        let forged = Content::History { id: "h".into(), entries: vec![line("x", "stranger", 2), line("mine", FRIEND, 3), line("ok", FRIEND, 4)] };
        phone.receive(FRIEND, &dm_archive::encode(&forged), 10);
        let got: Vec<(String, String, String)> = phone.archive.messages(C).iter().map(|m| (m.message_id.clone(), m.sender_id.clone(), m.text.clone())).collect();
        assert_eq!(got, [("mine".into(), ME.into(), "line mine".into()), ("ok".into(), FRIEND.into(), "line ok".into())]);
    }

    #[test]
    fn only_the_other_person_in_the_chat_or_your_own_device_is_answered() {
        let m = members();
        assert_eq!(may_answer(C, &m, ME, FRIEND, true).as_deref(), Some(FRIEND));
        assert_eq!(may_answer(C, &m, ME, FRIEND, false), None, "a key nobody has pinned gets nothing");
        assert_eq!(may_answer(C, &m, ME, ME, false).as_deref(), Some(FRIEND));
        assert_eq!(may_answer(C, &m, ME, "stranger", true), None);
        assert_eq!(may_answer(C, &[FRIEND.into(), ME.into()], ME, FRIEND, true).as_deref(), Some(FRIEND));
        assert_eq!(may_answer(C, &[ME.into(), ME.into()], ME, ME, true), None);
        assert_eq!(may_answer(&crate::contact_filter::direct_conversation_id(ME, ME), &[ME.into(), ME.into()], ME, ME, true), None);
        assert_eq!(may_answer(C, &[FRIEND.into(), "stranger".into()], ME, FRIEND, true), None, "a chat I'm not in");
        assert_eq!(may_answer(C, &[ME.into(), FRIEND.into(), "third".into()], ME, FRIEND, true), None, "groups aren't on MLS");
        assert_eq!(may_answer("dm_other", &m, ME, FRIEND, true), None);
        let mut friend = Device::new(FRIEND);
        friend.say(FRIEND, "secret", 1);
        assert!(friend.answer("stranger", true, 0).is_empty());
    }

    // A server relists the chat as [me, mallory], lets her devices take the friend's place, and asks in her name.
    #[test]
    fn a_chat_relisted_with_someone_else_gets_no_copy() {
        let relisted = [ME.to_string(), MALLORY.to_string()];
        let mut l = Limits::default();
        assert_eq!(l.copy_to(C, &relisted, ME, MALLORY, true, 0), None);
        assert_eq!(l.copy_to(C, &relisted, ME, ME, true, 0), None, "nor in my own name");
        assert_eq!(l.copy_to("dm_a7636ef720b101f0591d694653f1c5ac", &relisted, ME, MALLORY, true, 0).as_deref(), Some(MALLORY), "her own chat with me is hers");
        assert_eq!(l.copy_to(C, &members(), ME, FRIEND, true, 0).as_deref(), Some(FRIEND), "and a refusal costs the friend nothing");
    }

    #[test]
    fn a_refused_ask_uses_up_no_answer() {
        let mut l = Limits::default();
        assert_eq!(l.copy_to(C, &members(), ME, FRIEND, false, 0), None);
        assert_eq!(l.copy_to(C, &members(), ME, FRIEND, true, 1).as_deref(), Some(FRIEND));
        assert_eq!(l.copy_to(C, &members(), ME, FRIEND, true, 2), None, "the next has to wait");
    }

    #[test]
    fn an_ask_nobody_hears_backs_off_to_six_hours() {
        let mut asks = Asks::default();
        asks.want(C, FRIEND, 0);
        let mut at = 0;
        let mut went = Vec::new();
        while at < 12 * HOUR {
            for c in asks.due(at, |_| true) {
                asks.sent(&c, false, at);
                went.push(at);
            }
            at += 10_000;
        }
        let after = 71 * MINUTE;
        assert_eq!(went, [0, MINUTE, 11 * MINUTE, after, after + 6 * HOUR]);
        assert_eq!(asks.get(C).map(|a| a.tries), Some(0));
    }

    #[test]
    fn a_heard_ask_starts_the_backoff_over() {
        let mut asks = Asks::default();
        asks.want(C, FRIEND, 0);
        for (at, heard) in [(0, false), (MINUTE, false), (11 * MINUTE, true), (21 * MINUTE, false)] {
            let due = asks.due(at, |_| true);
            assert_eq!(due.len(), 1, "at {at}");
            asks.sent(&due[0], heard, at);
        }
        assert_eq!(asks.get(C).map(|a| (a.tries, a.unheard)), Some((1, 1)));
        assert!(asks.due(22 * MINUTE - 1, |_| true).is_empty());
        assert_eq!(asks.due(22 * MINUTE, |_| true).len(), 1);
    }

    #[test]
    fn the_limits_are_kept_with_the_asks_and_forgotten_after_a_day() {
        let mut asks = Asks::default();
        assert!(asks.limits.copy_to(C, &members(), ME, ME, false, 0).is_some());
        assert!(!asks.is_empty());
        let old: Asks = serde_json::from_str(r#"{"asks":{}}"#).unwrap();
        assert!(old.is_empty(), "a file from before the limits were kept still reads");
        let mut again: Asks = serde_json::from_slice(&serde_json::to_vec(&asks).unwrap()).unwrap();
        assert!(again.limits.copy_to(C, &members(), ME, ME, false, 1).is_none(), "a relaunch doesn't start them over");
        assert!(again.due(DAY, |_| true).is_empty());
        assert!(again.is_empty());
        assert!(again.limits.copy_to(C, &members(), ME, ME, false, DAY).is_some());
    }

    #[test]
    fn a_line_twice_in_one_copy_is_kept_once() {
        let mut l = Limits::default();
        let twice = Content::History { id: "h".into(), entries: vec![line("x", FRIEND, 1), line("x", FRIEND, 2), line("y", ME, 3)] };
        let Content::History { entries, .. } = l.admit(C, &members(), |_| false, twice, 0) else { panic!("a copy") };
        assert_eq!(entries.iter().map(|e| (e.id.as_str(), e.sent_at)).collect::<Vec<_>>(), [("x", 1), ("y", 3)]);
    }

    #[test]
    fn answers_are_spaced_out_and_a_day_has_six() {
        let mut l = Limits::default();
        assert!(l.answer(C, FRIEND, 0));
        assert!(!l.answer(C, FRIEND, ANSWER_GAP - 1));
        assert!(l.answer("dm_other", FRIEND, 1), "each chat on its own");
        let mut given = 1;
        let mut at = ANSWER_GAP;
        while at < DAY {
            given += usize::from(l.answer(C, FRIEND, at));
            at += ANSWER_GAP;
        }
        assert_eq!(given, ANSWERS_PER_DAY);
        assert!(l.answer(C, FRIEND, DAY + 1));
    }

    #[test]
    fn a_copy_carries_the_newest_lines_and_a_day_adopts_no_more_than_two_copies() {
        let entries: Vec<HistoryEntry> = (0..SHARE_MAX as i64 + 50).map(|i| line(&format!("e{i}"), FRIEND, i)).collect();
        let batches = share(entries);
        let sent: Vec<HistoryEntry> = batches.into_iter().flat_map(|b| if let Content::History { entries, .. } = b { entries } else { Vec::new() }).collect();
        assert_eq!(sent.len(), SHARE_MAX);
        assert_eq!(sent.first().unwrap().id, "e50");
        let mut l = Limits::default();
        let flood = |from: usize| Content::History { id: "h".into(), entries: (from..from + SHARE_MAX).map(|i| line(&format!("f{i}"), FRIEND, i as i64)).collect() };
        let count = |c: Content| if let Content::History { entries, .. } = c { entries.len() } else { 0 };
        assert_eq!(count(l.admit(C, &members(), |_| false, flood(0), 0)), SHARE_MAX);
        assert_eq!(count(l.admit(C, &members(), |_| false, flood(SHARE_MAX), 1)), SHARE_MAX);
        assert_eq!(count(l.admit(C, &members(), |_| false, flood(2 * SHARE_MAX), 2)), 0);
        assert_eq!(count(l.admit(C, &members(), |_| false, flood(3 * SHARE_MAX), DAY + 2)), SHARE_MAX);
        assert_eq!(count(l.admit(C, &members(), |_| true, flood(0), DAY + 3)), 0, "lines already here cost nothing");
    }
}
