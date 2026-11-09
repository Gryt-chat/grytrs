//! `CallControlButton.tsx` and `controlState.ts`: one state language for the
//! call bar.
//!
//! Neutral is where each control rests, red is you cut off from the call,
//! green is you sending more than your voice, and a lock is an admin's no.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    /// Where each control rests.
    #[default]
    Idle,
    /// Your own off: muted, deafened, camera down.
    Off,
    /// Sending more than your voice.
    Live,
    /// An admin's no, which you cannot press past.
    Blocked,
}

/// `controlState`. Blocked by a server admin wins over the person's own off.
pub fn control_state(blocked: bool, off: bool) -> State {
    if blocked {
        return State::Blocked;
    }
    if off { State::Off } else { State::Idle }
}

/// What a blocked control says when it is pressed anyway. The real bar puts
/// these in a toast rather than refusing silently.
pub fn blocked_reason(which: Which) -> &'static str {
    match which {
        Which::Mic => "You are server muted by an admin.",
        Which::Headset => "You are server deafened by an admin.",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Mic,
    Headset,
}

/// The leave button's word, which is not the same thing twice. A call is hung
/// up; a voice channel is only left (GRYT-1785).
pub fn leave_label(in_a_call: bool) -> &'static str {
    if in_a_call { "Hang up" } else { "Leave" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_admins_no_wins_over_your_own_off() {
        assert_eq!(control_state(true, true), State::Blocked);
        assert_eq!(control_state(true, false), State::Blocked);
        assert_eq!(control_state(false, true), State::Off);
        assert_eq!(control_state(false, false), State::Idle);
    }

    #[test]
    fn live_is_not_reachable_from_the_two_flags() {
        // `controlState` only ever returns three of the four. Green is set by
        // the camera and the share, which know they are sending.
        for blocked in [true, false] {
            for off in [true, false] {
                assert_ne!(control_state(blocked, off), State::Live);
            }
        }
    }

    #[test]
    fn leaving_a_channel_is_not_hanging_up() {
        assert_eq!(leave_label(true), "Hang up");
        assert_eq!(leave_label(false), "Leave");
    }

    #[test]
    fn a_blocked_control_says_which_admin_action_it_was() {
        assert!(blocked_reason(Which::Mic).contains("muted"));
        assert!(blocked_reason(Which::Headset).contains("deafened"));
    }
}
