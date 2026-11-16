//! `utils/friendButtonSteps.ts`: what a friend state offers next, and what
//! each offer should say (GRYT-1573).
//!
//! One step for most states, two for an incoming request, none once you are
//! friends. The hint is the longer explanation: a tooltip where there is no
//! room for a caption, a caption where there is.

use crate::friend_list::State;

/// Which icon a step draws. The component owns the mapping to a glyph.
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

/// Set only for an action that should not fire on the first click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub title: String,
    pub description: String,
    pub confirm_label: String,
    pub cancel_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// `friend:request`, `friend:accept`, `friend:decline`, `friend:cancel`,
    /// or `confirm` — which is not a server action at all, only
    /// `confirmServerFriend` on this device.
    pub action: &'static str,
    pub label: &'static str,
    pub icon: Icon,
    pub tone: Tone,
    pub hint: String,
    pub confirm: Option<Confirm>,
}

impl Step {
    /// Whether this one goes through a confirm dialog rather than firing.
    pub fn asks_first(&self) -> bool {
        self.confirm.is_some()
    }
}

/// `name` is the other person's nickname, or "them" where the caller has
/// none.
pub const NOBODY: &str = "them";

pub fn steps(state: State, name: &str) -> Vec<Step> {
    let name = if name.trim().is_empty() { NOBODY } else { name };
    match state {
        State::None => vec![Step {
            action: "request",
            label: "Add friend",
            icon: Icon::Add,
            tone: Tone::Ghost,
            hint: format!("Add {name} as a friend"),
            confirm: None,
        }],
        State::Outgoing => vec![Step {
            action: "cancel",
            label: "Requested",
            icon: Icon::Clock,
            tone: Tone::Ghost,
            hint: format!("Waiting for {name} to accept. Click to cancel."),
            confirm: Some(Confirm {
                title: "Cancel friend request?".into(),
                description: format!("Cancel your friend request to {name}?"),
                confirm_label: "Cancel request".into(),
                cancel_label: "Keep waiting".into(),
            }),
        }],
        State::Incoming => vec![
            Step {
                action: "accept",
                label: "Accept",
                icon: Icon::Check,
                tone: Tone::Primary,
                hint: format!("Accept {name}\u{2019}s friend request"),
                confirm: None,
            },
            Step {
                action: "decline",
                label: "Decline",
                icon: Icon::Close,
                tone: Tone::Ghost,
                hint: format!("Decline {name}\u{2019}s friend request"),
                confirm: None,
            },
        ],
        State::Unconfirmed => vec![Step {
            action: "confirm",
            label: "Confirm friend",
            icon: Icon::Confirm,
            tone: Tone::Ghost,
            hint: format!("{name} already has you as a friend on another device"),
            confirm: None,
        }],
        // Nothing left to offer.
        State::Friend => Vec::new(),
    }
}

/// The caption under a single step, which only appears where there is room
/// and only for a step that asks first. Today that is outgoing's cancel.
pub fn caption(steps: &[Step], compact: bool) -> Option<&str> {
    if compact || steps.len() != 1 {
        return None;
    }
    steps.first().filter(|s| s.asks_first()).map(|s| s.hint.as_str())
}

// ── `FriendRequestDialog` ───────────────────────────────────────────────────

pub fn request_title(nickname: Option<&str>) -> String {
    match nickname.map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => format!("{name} wants to be friends"),
        None => "Friend request".into(),
    }
}

pub fn request_server_line(server_name: &str) -> String {
    format!("On {server_name}")
}

/// A request already answered, from this device or another, still opens —
/// with this instead of the two buttons.
pub const ALREADY_ANSWERED: &str = "You\u{2019}ve already answered this one.";
pub const ACCEPT: &str = "Accept";
pub const DECLINE: &str = "Decline";

/// Whether the dialog still offers an answer. `None` is a state this device
/// has not worked out yet, which offers rather than refuses.
pub fn can_answer(state: Option<State>) -> bool {
    matches!(state, Some(State::Incoming) | None)
}

/// The toast a new request raises, and the button that opens their card
/// rather than nothing.
pub fn toast_line(name: &str, server_name: &str) -> String {
    format!("{name} wants to be friends, on {server_name}.")
}

pub const SEE_WHO: &str = "See who it is";
/// `useFriendsSync`: the name when the request carries no nickname.
pub const SOMEBODY: &str = "Somebody";
pub const TOAST_MS: i64 = 10_000;

#[cfg(test)]
mod tests {
    use super::*;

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
        // Neither asks first: the request is already in front of you.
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
        // The cancel button says what keeping it means rather than "Cancel",
        // which would be the same word for both answers.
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
        // A compact row has no room for a line under it.
        assert_eq!(caption(&outgoing, true), None);
        // Two steps share a row, so neither gets the caption.
        assert_eq!(caption(&steps(State::Incoming, "Kari"), false), None);
        // One step with nothing to confirm has nothing extra to say.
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
    fn the_toast_names_the_server_as_well_as_the_person() {
        assert_eq!(
            toast_line("Kari", "Bokhylla"),
            "Kari wants to be friends, on Bokhylla."
        );
    }
}
