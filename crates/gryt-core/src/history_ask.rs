use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::dm_archive::{self, Content, HistoryEntry};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

pub const TRIES: u32 = 3;
const KEEP: i64 = 7 * DAY;
const AGAIN: [i64; TRIES as usize] = [10 * MINUTE, HOUR, 6 * HOUR];
const UNHEARD_AGAIN: i64 = 6 * HOUR;
const ONLINE_GAP: i64 = MINUTE;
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
    pub unheard: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Asks {
    asks: BTreeMap<String, Ask>,
    #[serde(skip)]
    sent: VecDeque<i64>,
}

impl Asks {
    pub fn want(&mut self, conversation_id: &str, peer: &str, now: i64) {
        self.asks.entry(conversation_id.into()).or_insert_with(|| Ask { peer: peer.into(), since: now, tries: 0, next: now, last: 0, unheard: false });
    }

    // Asked by hand: tried again from the start, and it goes now rather than from `due`.
    pub fn again(&mut self, conversation_id: &str, peer: &str, now: i64) {
        self.asks.insert(conversation_id.into(), Ask { peer: peer.into(), since: now, tries: 0, next: now + UNHEARD_AGAIN, last: now, unheard: false });
        self.sent.push_back(now);
    }

    pub fn due(&mut self, now: i64, online: impl Fn(&str) -> bool) -> Vec<String> {
        self.asks.retain(|_, a| now - a.since < KEEP && (a.tries < TRIES || now < a.next));
        while self.sent.front().is_some_and(|t| now - t >= MINUTE) {
            self.sent.pop_front();
        }
        let mut out = Vec::new();
        for (conversation_id, a) in self.asks.iter_mut() {
            if self.sent.len() >= PER_MINUTE {
                break;
            }
            let came_online = a.unheard && now - a.last >= ONLINE_GAP && online(&a.peer);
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
        a.unheard = !heard;
        if heard {
            a.tries += 1;
            a.next = now + AGAIN[(a.tries as usize - 1).min(AGAIN.len() - 1)];
        } else {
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
        self.asks.is_empty()
    }
}

pub fn may_answer(members: &[String], me: &str, from: &str, trusted: bool) -> bool {
    members.len() == 2 && members.iter().any(|m| m == me) && members.iter().any(|m| m == from) && (from == me || trusted)
}

pub fn share(mut entries: Vec<HistoryEntry>) -> Vec<Content> {
    entries.sort_by_key(|e| e.sent_at);
    let newest = entries.split_off(entries.len().saturating_sub(SHARE_MAX));
    dm_archive::history_batches(newest, || crate::bug_report::uuid_v4(crate::seed::generate_seed()[..16].try_into().expect("16 of 32")))
}

#[derive(Debug, Default)]
pub struct Limits {
    answers: HashMap<(String, String), VecDeque<i64>>,
    adopted: HashMap<String, (i64, usize)>,
}

impl Limits {
    pub fn answer(&mut self, conversation_id: &str, from: &str, now: i64) -> bool {
        let given = self.answers.entry((conversation_id.into(), from.into())).or_default();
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
    const C: &str = "dm_c";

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
            if !may_answer(&members(), self.me, from, trusted) || !self.limits.answer(C, from, now) {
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
        assert_eq!(phone.asks.get(C).map(|a| (a.tries, a.unheard)), Some((0, true)), "an ask nobody heard isn't a try");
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
        assert!(may_answer(&m, ME, FRIEND, true));
        assert!(!may_answer(&m, ME, FRIEND, false), "a key nobody has checked gets nothing");
        assert!(may_answer(&m, ME, ME, false));
        assert!(!may_answer(&m, ME, "stranger", true));
        assert!(!may_answer(&[ME.into(), "stranger".into()], ME, FRIEND, true));
        assert!(!may_answer(&[ME.into(), FRIEND.into(), "third".into()], ME, FRIEND, true), "groups aren't on MLS");
        let mut friend = Device::new(FRIEND);
        friend.say(FRIEND, "secret", 1);
        assert!(friend.answer("stranger", true, 0).is_empty());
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
