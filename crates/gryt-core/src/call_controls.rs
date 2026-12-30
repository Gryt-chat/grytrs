use crate::lang::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Off,
    Live,
    Blocked,
}

pub fn control_state(blocked: bool, off: bool) -> State {
    if blocked {
        return State::Blocked;
    }
    if off { State::Off } else { State::Idle }
}

pub fn blocked_reason(which: Which) -> &'static str {
    match which {
        Which::Mic => tr("You are server muted by an admin."),
        Which::Headset => tr("You are server deafened by an admin."),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Mic,
    Headset,
}

pub fn leave_label(in_a_call: bool) -> &'static str {
    if in_a_call { tr("Hang up") } else { tr("Leave") }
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
