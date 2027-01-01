use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::channel_browser::{Can, TRACK};
use gryt_core::shared_input::{self as si, Action, Blob, Head, Inbox, Outbox};

const FORGET_STAMP: Duration = Duration::from_secs(5);
// Who somebody is can come a moment after the first thing they send.
const NAMED_WITHIN: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
pub enum HostEvent {
    Move { who: u32, at: (u16, u16) },
    Act { who: u32, at: (u16, u16), action: Action },
    // All of somebody's keys and presses up to this number have come before it.
    Heard { who: u32, seq: u32 },
    Left(u32),
}

// Who may do what. The server names them all, and a public browser has no owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rights {
    pub owner: Option<String>,
    pub users: BTreeMap<String, Can>,
}

#[derive(Default)]
struct Inner {
    rights: Rights,
    people: HashMap<u32, String>,
    out: HashMap<u32, Outbox>,
    inbox: HashMap<u32, Inbox>,
    owed: HashSet<u32>,
    me: Option<u32>,
    moved: HashMap<u32, (u32, Instant)>,
    // Those nobody has named yet, and when they were first heard.
    strange: HashMap<u32, Instant>,
    events: VecDeque<HostEvent>,
}

impl Inner {
    // None for somebody who may do nothing here.
    fn can(&self, who: u32) -> Option<Can> {
        self.rights.users.get(self.people.get(&who)?).copied()
    }

    fn may(&self, who: u32) -> bool {
        self.can(who).is_some()
    }

    fn may_press(&self, who: u32) -> bool {
        self.can(who).is_some_and(|c| c.has(Can::USE))
    }
}

#[derive(Default)]
pub struct Hub(Mutex<Inner>);

impl Hub {
    pub fn set_rights(&self, rights: Rights) {
        let mut h = self.0.lock().unwrap();
        let known: HashSet<u32> = h.people.keys().chain(h.inbox.keys()).copied().collect();
        let could: Vec<(u32, bool)> = known.into_iter().filter(|w| h.may(*w)).map(|w| (w, h.may_press(w))).collect();
        h.rights = rights;
        for (who, pressed) in could {
            if !h.may(who) || pressed && !h.may_press(who) {
                h.events.retain(|e| !matches!(e, HostEvent::Move { who: w, .. } | HostEvent::Act { who: w, .. } | HostEvent::Heard { who: w, .. } if *w == who));
                h.events.push_back(HostEvent::Left(who));
            }
        }
    }

    pub fn set_people(&self, people: &HashMap<u64, String>) {
        let mut h = self.0.lock().unwrap();
        let now: HashMap<u32, String> = people.iter().filter_map(|(id, user)| Some((u32::try_from(*id).ok()?, user.clone()))).collect();
        let gone: Vec<u32> = h.people.keys().filter(|id| !now.contains_key(id)).copied().collect();
        for who in gone {
            h.out.remove(&who);
            h.inbox.remove(&who);
            h.moved.remove(&who);
            h.events.push_back(HostEvent::Left(who));
        }
        h.strange.retain(|who, _| !now.contains_key(who));
        h.people = now;
    }

    pub fn incoming(&self, sender: u32, bytes: &[u8], now: Instant) {
        let Some((head, body)) = si::parse(bytes) else { return };
        let mut h = self.0.lock().unwrap();
        match head.kind {
            si::MOVE => {
                let old = h.moved.get(&sender).is_some_and(|(stamp, at)| head.seq.wrapping_sub(*stamp) as i32 <= 0 && now.duration_since(*at) < FORGET_STAMP);
                if old || !h.may_press(sender) || h.me.is_some_and(|me| me != head.to) {
                    return;
                }
                h.moved.insert(sender, (head.seq, now));
                if !gryt_core::cursor_look::Doing::read(body).new_tab {
                    h.events.push_back(HostEvent::Move { who: sender, at: (head.x, head.y) });
                }
            }
            // What someone without the right sends is answered all the same, or it would be sent again for ever.
            si::EVENT => {
                // Without an answer it's sent again, so nothing is lost while their name or their right is on its way.
                if !h.may(sender) && now.saturating_duration_since(*h.strange.entry(sender).or_insert(now)) < NAMED_WITHIN {
                    return;
                }
                let took = h.inbox.entry(sender).or_default().take(&head, body);
                (h.me, _) = (Some(head.to), h.owed.insert(sender));
                let can = h.can(sender);
                let heard = took.iter().any(|(_, a)| matches!(a, Action::KeyDown { .. } | Action::Down { .. })).then_some(()).filter(|_| can.is_some()).map(|()| HostEvent::Heard { who: sender, seq: h.inbox[&sender].done() });
                h.events.extend(took.into_iter().filter(|(_, a)| can.is_some_and(|c| c.has(a.needs()))).map(|(at, action)| HostEvent::Act { who: sender, at, action }).chain(heard));
            }
            si::ACK => {
                if let Some(o) = h.out.get_mut(&sender) {
                    o.acked(head.seq);
                }
            }
            _ => {}
        }
    }

    pub fn events(&self) -> Vec<HostEvent> {
        self.0.lock().unwrap().events.drain(..).collect()
    }

    pub fn poll(&self, now: Instant) -> Vec<Vec<u8>> {
        let mut h = self.0.lock().unwrap();
        let owed = std::mem::take(&mut h.owed);
        let mut out: Vec<Vec<u8>> = h.out.values_mut().flat_map(|o| o.due(now)).collect();
        out.extend(owed.into_iter().filter_map(|to| Some(si::write(Head { kind: si::ACK, track: TRACK, to, seq: h.inbox.get(&to)?.done(), x: 0, y: 0 }, &[]))));
        out
    }

    pub fn may(&self, who: u32) -> bool {
        self.0.lock().unwrap().may(who)
    }

    pub fn owner(&self) -> Option<String> {
        self.0.lock().unwrap().rights.owner.clone()
    }

    // Who this is on the server. Empty for somebody it hasn't named yet.
    pub fn name(&self, who: u32) -> String {
        self.0.lock().unwrap().people.get(&who).cloned().unwrap_or_default()
    }

    pub fn act(&self, to: u32, action: &Action) {
        let overdue = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now);
        self.0.lock().unwrap().out.entry(to).or_default().push(to, TRACK, (0, 0), action, overdue);
    }

    pub fn give(&self, to: u32, what: Blob, bytes: &[u8]) -> bool {
        self.0.lock().unwrap().out.entry(to).or_default().push_blob(to, TRACK, what, bytes, Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::shared_input::Button;

    const HOST: u32 = 9;
    const DOWN: Action = Action::Down { button: Button::Left, clicks: 1, mods: 0 };

    fn people(all: &[(u64, &str)]) -> HashMap<u64, String> {
        all.iter().map(|(id, u)| (*id, u.to_string())).collect()
    }

    fn rights(owner: Option<&str>, users: &[&str]) -> Rights {
        Rights { owner: owner.map(String::from), users: users.iter().map(|u| (u.to_string(), if owner.is_none_or(|o| o == *u) { Can::ALL } else { Can::GUEST })).collect() }
    }

    fn hub(owner: Option<&str>, users: &[&str]) -> Hub {
        let h = Hub::default();
        h.set_people(&people(&[(1, "mia"), (2, "leo")]));
        h.set_rights(rights(owner, users));
        h
    }

    fn event(seq: u32, a: &Action) -> Vec<u8> {
        si::write(Head { kind: si::EVENT, track: TRACK, to: HOST, seq, x: 5, y: 6 }, &a.encode())
    }

    fn moving(seq: u32) -> Vec<u8> {
        si::write(Head { kind: si::MOVE, track: TRACK, to: HOST, seq, x: 5, y: 6 }, &[])
    }

    #[test]
    fn a_private_browser_only_obeys_its_owner() {
        let (h, t) = (hub(Some("mia"), &["mia"]), Instant::now());
        for from in [2, 3] {
            h.incoming(from, &event(1, &DOWN), t);
            h.incoming(from, &event(2, &Action::Goto("https://a.example".into())), t);
            h.incoming(from, &event(3, &Action::Copy { cut: false }), t);
            h.incoming(from, &moving(1), t);
        }
        assert_eq!(h.events(), []);
        for from in [2, 3] {
            h.incoming(from, &event(1, &DOWN), t + NAMED_WITHIN);
            assert_eq!((h.poll(t).len(), h.events().len()), (1, 0), "somebody who isn't allowed is answered in the end");
        }
        h.incoming(1, &event(1, &DOWN), t);
        assert_eq!(h.events(), [HostEvent::Act { who: 1, at: (5, 6), action: DOWN }, HostEvent::Heard { who: 1, seq: 1 }]);
    }

    #[test]
    fn what_someone_sends_before_they_have_a_name_isnt_lost() {
        let (h, t) = (hub(None, &["mia", "kim"]), Instant::now());
        h.incoming(3, &event(1, &Action::Reload), t);
        assert_eq!((h.events().len(), h.poll(t).len()), (0, 0));
        h.set_people(&people(&[(1, "mia"), (2, "leo"), (3, "kim")]));
        h.incoming(3, &event(1, &Action::Reload), t);
        assert_eq!((h.events().len(), h.poll(t).len()), (1, 1), "it came again");
    }

    #[test]
    fn what_someone_sends_before_the_rights_are_known_isnt_lost() {
        let (h, t) = (Hub::default(), Instant::now());
        h.set_people(&people(&[(1, "mia")]));
        let go = event(1, &Action::Goto("https://a.example".into()));
        h.incoming(1, &go, t);
        assert_eq!((h.events().len(), h.poll(t).len()), (0, 0));
        h.set_rights(rights(None, &["mia"]));
        h.incoming(1, &go, t);
        assert_eq!((h.events().len(), h.poll(t).len()), (1, 1), "it came again");
    }

    #[test]
    fn letting_others_in_and_out_again() {
        let (h, t) = (hub(Some("mia"), &["mia", "leo"]), Instant::now());
        h.incoming(2, &event(1, &DOWN), t);
        h.incoming(2, &event(2, &Action::ClearData), t);
        assert_eq!(h.events(), [HostEvent::Act { who: 2, at: (5, 6), action: DOWN }, HostEvent::Heard { who: 2, seq: 1 }], "only the owner clears their own data");
        h.incoming(2, &event(3, &Action::Reload), t);
        h.incoming(1, &event(1, &Action::Back), t);
        h.set_rights(rights(Some("mia"), &["mia"]));
        assert_eq!(h.events(), [HostEvent::Act { who: 1, at: (5, 6), action: Action::Back }, HostEvent::Left(2)], "what they had sent is dropped, and a held button let go");
        h.incoming(2, &event(4, &DOWN), t);
        assert_eq!(h.events(), []);
    }

    #[test]
    fn everybody_only_does_what_they_may() {
        let (h, t) = (hub(None, &["mia", "leo"]), Instant::now());
        let asks = [DOWN, Action::Back, Action::NewTab, Action::Wish(gryt_core::tab_book::Wish::Mark(1)), Action::Wish(gryt_core::tab_book::Wish::ClearPast), Action::Look(3)];
        let set = |can: Can| h.set_rights(Rights { owner: None, users: [("leo".to_string(), can)].into() });
        let mut seq = 0;
        let mut done = |can: Can| {
            set(can);
            h.events();
            for a in &asks {
                seq += 1;
                h.incoming(2, &event(seq, a), t);
            }
            h.events().into_iter().filter_map(|e| if let HostEvent::Act { action, .. } = e { asks.iter().position(|a| *a == action) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!([done(Can::USE), done(Can::GO), done(Can::TABS), done(Can::FAVORITES), done(Can::CLEAR), done(Can::ALL)], [vec![0, 5], vec![1, 5], vec![2, 5], vec![3, 5], vec![4, 5], vec![0, 1, 2, 3, 4, 5]]);
        h.incoming(2, &moving(1), t);
        assert_eq!(h.events().len(), 1);
        set(Can::CLEAR);
        assert_eq!(h.events(), [HostEvent::Left(2)], "a held button is let go");
        h.incoming(2, &moving(2), t);
        assert_eq!(h.events(), []);
    }

    #[test]
    fn a_public_browser_is_for_everyone() {
        let (h, t) = (hub(None, &["mia", "leo"]), Instant::now());
        h.incoming(2, &moving(7), t);
        h.incoming(2, &moving(6), t);
        h.incoming(1, &event(1, &Action::ClearData), t);
        assert_eq!(h.events(), [HostEvent::Move { who: 2, at: (5, 6) }, HostEvent::Act { who: 1, at: (5, 6), action: Action::ClearData }]);
        h.set_people(&people(&[(1, "mia")]));
        assert_eq!(h.events(), [HostEvent::Left(2)]);
    }
}
