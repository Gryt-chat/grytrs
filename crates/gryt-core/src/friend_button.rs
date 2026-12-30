use crate::lang::{Msg, msg, tr};
use crate::trf;
use crate::friend_list::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Add,
    Clock,
    Check,
    Close,
    Confirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Ghost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub title: String,
    pub description: String,
    pub confirm_label: String,
    pub cancel_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub action: &'static str,
    pub label: &'static str,
    pub icon: Icon,
    pub tone: Tone,
    pub hint: String,
    pub confirm: Option<Confirm>,
}

impl Step {
    pub fn asks_first(&self) -> bool {
        self.confirm.is_some()
    }
}

pub const NOBODY: &str = "them";

pub fn steps(state: State, name: &str) -> Vec<Step> {
    let name = if name.trim().is_empty() { NOBODY } else { name };
    match state {
        State::None => vec![Step {
            action: "request",
            label: tr("Add friend"),
            icon: Icon::Add,
            tone: Tone::Ghost,
            hint: trf!("Add {name} as a friend", name),
            confirm: None,
        }],
        State::Outgoing => vec![Step {
            action: "cancel",
            label: tr("Requested"),
            icon: Icon::Clock,
            tone: Tone::Ghost,
            hint: trf!("Waiting for {name} to accept. Click to cancel.", name),
            confirm: Some(Confirm {
                title: tr("Cancel friend request?").into(),
                description: trf!("Cancel your friend request to {name}?", name),
                confirm_label: tr("Cancel request").into(),
                cancel_label: tr("Keep waiting").into(),
            }),
        }],
        State::Incoming => vec![
            Step {
                action: "accept",
                label: tr("Accept"),
                icon: Icon::Check,
                tone: Tone::Primary,
                hint: trf!("Accept {name}\u{2019}s friend request", name),
                confirm: None,
            },
            Step {
                action: "decline",
                label: tr("Decline"),
                icon: Icon::Close,
                tone: Tone::Ghost,
                hint: trf!("Decline {name}\u{2019}s friend request", name),
                confirm: None,
            },
        ],
        State::Unconfirmed => vec![Step {
            action: "confirm",
            label: tr("Confirm friend"),
            icon: Icon::Confirm,
            tone: Tone::Ghost,
            hint: trf!("{name} already has you as a friend on another device", name),
            confirm: None,
        }],
        State::Friend => Vec::new(),
    }
}

pub fn caption(steps: &[Step], compact: bool) -> Option<&str> {
    if compact || steps.len() != 1 {
        return None;
    }
    steps.first().filter(|s| s.asks_first()).map(|s| s.hint.as_str())
}

pub fn request_title(nickname: Option<&str>) -> String {
    match nickname.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => trf!(WANTS, name),
        None => tr("Friend request").into(),
    }
}

pub fn request_server_line(server_name: &str) -> String {
    trf!("On {server}", server = server_name)
}

pub const ALREADY_ANSWERED: Msg = msg("You\u{2019}ve already answered this one.");
pub const ACCEPT: Msg = msg("Accept");
pub const DECLINE: Msg = msg("Decline");

pub fn can_answer(state: Option<State>) -> bool {
    matches!(state, Some(State::Incoming) | None)
}

pub const SOMEBODY: Msg = msg("Somebody");
pub const TOAST_MS: i64 = 30_000;
pub const SETTLE_MS: i64 = 8_000;
pub const FRIEND_NOW_MS: i64 = 3_000;
pub const WANTS: Msg = msg("{name} wants to be friends");
pub const FRIEND_NOW: Msg = msg("{name} is your friend now");
pub const ACCEPTING: Msg = msg("Accepting");
pub const TRY_AGAIN: Msg = msg("Try again");
pub const NO_ANSWER: Msg = msg("Couldn\u{2019}t reach the server. Try again.");
pub const STILL_WAITING: Msg = msg("Still waiting for the server to answer.");

pub fn offline(server: &str, accepting: bool) -> String {
    if accepting {
        trf!("{server} is offline, so you can't accept this right now.", server)
    } else {
        trf!("{server} is offline, so you can't decline this right now.", server)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    pub accepted_at: Option<i64>,
    pub failed: bool,
    pub friend_since: Option<i64>,
}

impl Ask {
    pub fn busy(&self, waiting: bool) -> bool {
        self.accepted_at.is_some() && waiting && !self.failed
    }

    pub fn label(&self, waiting: bool) -> &'static str {
        if self.busy(waiting) {
            tr(ACCEPTING)
        } else if self.failed {
            tr(TRY_AGAIN)
        } else {
            tr(ACCEPT)
        }
    }

    pub fn accept(&mut self, now: i64) {
        self.accepted_at = Some(now);
        self.failed = false;
    }

    pub fn step(&mut self, waiting: bool, now: i64) -> bool {
        let Some(at) = self.accepted_at.filter(|_| !self.failed) else { return true };
        if waiting {
            self.failed = now - at >= SETTLE_MS;
            return true;
        }
        now - *self.friend_since.get_or_insert(now) < FRIEND_NOW_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepting_waits_for_the_server_then_closes() {
        let mut ask = Ask::default();
        assert_eq!(ask.label(true), tr(ACCEPT));
        ask.accept(1_000);
        assert!(ask.step(true, 8_999));
        assert_eq!(ask.label(true), tr(ACCEPTING));
        assert!(ask.step(false, 9_000));
        assert!(ask.friend_since.is_some());
        assert!(!ask.step(false, 12_000));
    }

    #[test]
    fn a_silent_server_offers_another_go() {
        let mut ask = Ask::default();
        ask.accept(0);
        ask.step(true, SETTLE_MS);
        assert_eq!((ask.failed, ask.label(true), ask.busy(true)), (true, tr(TRY_AGAIN), false));
        ask.accept(SETTLE_MS + 1);
        assert_eq!(ask.label(true), tr(ACCEPTING));
    }

    #[test]
    fn being_friends_already_offers_nothing() {
        assert!(steps(State::Friend, "Kari").is_empty());
    }

    #[test]
    fn a_stranger_is_offered_one_step_that_fires_at_once() {
        let s = steps(State::None, "Kari");
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].action, "request");
        assert_eq!(s[0].label, "Add friend");
        assert_eq!(s[0].hint, "Add Kari as a friend");
        assert!(!s[0].asks_first());
    }

    #[test]
    fn an_incoming_request_is_the_only_state_with_two_steps() {
        let s = steps(State::Incoming, "Kari");
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].action, "accept");
        assert_eq!(s[0].tone, Tone::Primary);
        assert_eq!(s[1].action, "decline");
        assert_eq!(s[1].tone, Tone::Ghost);
        assert!(s.iter().all(|step| !step.asks_first()));
    }

    #[test]
    fn cancelling_your_own_request_is_the_one_step_that_asks_first() {
        let s = steps(State::Outgoing, "Kari");
        assert_eq!(s.len(), 1);
        assert!(s[0].asks_first());
        let c = s[0].confirm.clone().unwrap();
        assert_eq!(c.title, "Cancel friend request?");
        assert_eq!(c.description, "Cancel your friend request to Kari?");
        assert_eq!(c.confirm_label, "Cancel request");
        assert_eq!(c.cancel_label, "Keep waiting");
    }

    #[test]
    fn confirming_is_not_a_server_action() {
        let s = steps(State::Unconfirmed, "Kari");
        assert_eq!(s[0].action, "confirm");
        assert_eq!(s[0].hint, "Kari already has you as a friend on another device");
    }

    #[test]
    fn a_name_the_caller_does_not_have_reads_as_them() {
        assert_eq!(steps(State::None, "")[0].hint, "Add them as a friend");
        assert_eq!(steps(State::None, "   ")[0].hint, "Add them as a friend");
        assert_eq!(
            steps(State::Outgoing, "")[0].confirm.clone().unwrap().description,
            "Cancel your friend request to them?"
        );
    }

    #[test]
    fn the_caption_only_shows_where_there_is_room_and_something_to_say() {
        let outgoing = steps(State::Outgoing, "Kari");
        assert_eq!(
            caption(&outgoing, false),
            Some("Waiting for Kari to accept. Click to cancel.")
        );
        assert_eq!(caption(&outgoing, true), None);
        assert_eq!(caption(&steps(State::Incoming, "Kari"), false), None);
        assert_eq!(caption(&steps(State::None, "Kari"), false), None);
        assert_eq!(caption(&[], false), None);
    }

    #[test]
    fn the_dialog_names_them_when_the_member_list_has_them() {
        assert_eq!(request_title(Some("Kari")), "Kari wants to be friends");
        assert_eq!(request_title(None), "Friend request");
        assert_eq!(request_title(Some("  ")), "Friend request");
        assert_eq!(request_server_line("Bokhylla"), "On Bokhylla");
    }

    #[test]
    fn a_state_this_device_has_not_worked_out_still_offers_an_answer() {
        assert!(can_answer(Some(State::Incoming)));
        assert!(can_answer(None));
        assert!(!can_answer(Some(State::Friend)));
        assert!(!can_answer(Some(State::None)));
        assert!(!can_answer(Some(State::Outgoing)));
        assert!(!can_answer(Some(State::Unconfirmed)));
    }

    #[test]
    fn an_offline_server_is_named_in_the_refusal() {
        assert_eq!(offline("Bokhylla", true), "Bokhylla is offline, so you can't accept this right now.");
    }
}
