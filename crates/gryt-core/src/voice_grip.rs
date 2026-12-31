use crate::lang::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Hidden,
    Full,
    // As wide as the call goes with the chat still beside it, so it follows the window.
    Widest,
    At(i64),
}

impl Default for Stop {
    fn default() -> Self {
        Stop::At(PRESET_1)
    }
}

// Wide enough for the whole control bar: three split buttons, share, sharing audio and leave.
pub const PRESET_1: i64 = 448;
// The narrowest the chat gets beside the call. It's never covered at rest: past this the call is Full.
pub const CHAT_FADES_UNDER: i64 = 360;
const SNAP_PX: i64 = 8;
const MARK_GAP: i64 = 64;

pub fn widest(room: i64) -> Option<i64> {
    let w = room - 16 - CHAT_FADES_UNDER;
    (w >= PRESET_1).then_some(w)
}

pub fn stop_width(stop: Stop, room: i64) -> Option<i64> {
    match stop {
        Stop::Hidden | Stop::Full => None,
        Stop::Widest => Some(widest(room).unwrap_or(PRESET_1)),
        Stop::At(px) => Some(px),
    }
}

pub fn next_stop(current: Stop, room: i64) -> Stop {
    let Some(most) = widest(room) else {
        return if current == Stop::Hidden { Stop::Full } else { Stop::Hidden };
    };
    match current {
        Stop::Hidden => Stop::At(PRESET_1),
        Stop::At(px) if px + SNAP_PX < most => Stop::Widest,
        Stop::Full => Stop::Hidden,
        _ => Stop::Full,
    }
}

// Between Narrow and Wide a release stays where it is; outside it lands on the nearer end.
pub fn dragged_stop(x: i64, room: i64) -> Stop {
    let Some(most) = widest(room) else {
        return if x * 2 < room { Stop::Hidden } else { Stop::Full };
    };
    if x < PRESET_1 {
        return if x * 2 < PRESET_1 { Stop::Hidden } else { Stop::At(PRESET_1) };
    }
    if x + SNAP_PX >= most {
        return if x - most <= room - x { Stop::Widest } else { Stop::Full };
    }
    Stop::At(x)
}

pub fn shown_width(stop: Stop, room: i64) -> i64 {
    let w = match stop {
        Stop::At(px) => widest(room).map_or(PRESET_1, |most| px.clamp(PRESET_1, most)),
        other => stop_width(other, room).unwrap_or(PRESET_1),
    };
    w + 16
}

pub fn forced_full(room: i64) -> bool {
    room > 0 && widest(room).is_none()
}

pub fn drag_width(x: i64, room: i64) -> i64 {
    x.clamp(0, room)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub stop: Stop,
    pub x: i64,
    pub label: &'static str,
}

pub fn stop_marks(room: i64) -> Vec<Mark> {
    let mut out = vec![Mark { stop: Stop::Hidden, x: 0, label: tr("Hidden") }];
    if let Some(most) = widest(room) {
        if most - PRESET_1 >= MARK_GAP {
            out.push(Mark { stop: Stop::At(PRESET_1), x: PRESET_1, label: tr("Narrow") });
        }
        out.push(Mark { stop: Stop::Widest, x: most, label: tr("Wide") });
    }
    out.push(Mark { stop: Stop::Full, x: room, label: tr("Full") });
    out
}

pub fn step(marks: &[Mark], stop: Stop, by: i64, room: i64) -> Option<Stop> {
    let x = match stop {
        Stop::Hidden => 0,
        Stop::Full => room,
        other => stop_width(other, room)?,
    };
    if let Some(at) = marks.iter().position(|m| m.stop == stop || m.x == x) {
        let next = (at as i64 + by).clamp(0, marks.len() as i64 - 1) as usize;
        return marks.get(next).map(|m| m.stop);
    }
    let next = if by > 0 { marks.iter().find(|m| m.x > x) } else { marks.iter().rev().find(|m| m.x < x) };
    next.map(|m| m.stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: i64 = 1500;

    #[test]
    fn wide_leaves_the_chat_its_floor_and_follows_the_room() {
        assert_eq!(widest(WIDE), Some(WIDE - 16 - 360));
        assert_eq!(widest(1240), Some(864));
        assert_eq!(widest(PRESET_1 + 16 + 360), Some(PRESET_1));
        assert_eq!(widest(PRESET_1 + 16 + 359), None);
    }

    #[test]
    fn a_resting_call_never_covers_the_chat() {
        for room in [824, 900, 1100, 1240, WIDE, 2600] {
            for stop in [Stop::At(PRESET_1), Stop::At(700), Stop::At(5_000), Stop::Widest] {
                assert!(room - shown_width(stop, room) >= CHAT_FADES_UNDER, "{stop:?} in {room}");
            }
        }
    }

    #[test]
    fn a_dragged_width_is_kept_between_narrow_and_wide() {
        assert_eq!(shown_width(Stop::At(700), WIDE), 716);
        assert_eq!(shown_width(Stop::At(300), WIDE), PRESET_1 + 16);
        assert_eq!(shown_width(Stop::At(5_000), WIDE), WIDE - 360);
    }

    #[test]
    fn a_middle_with_no_room_beside_is_forced_full() {
        assert!(forced_full(600));
        assert!(forced_full(PRESET_1 + 16 + 359));
        assert!(!forced_full(WIDE));
        assert!(!forced_full(0));
    }

    #[test]
    fn the_panel_opens_narrow() {
        assert_eq!(Stop::default(), Stop::At(PRESET_1));
    }

    #[test]
    fn a_wide_middle_has_four_marks_in_order() {
        let marks = stop_marks(WIDE);
        assert_eq!(marks.iter().map(|m| m.label).collect::<Vec<_>>(), vec!["Hidden", "Narrow", "Wide", "Full"]);
        assert_eq!(marks.iter().map(|m| m.x).collect::<Vec<_>>(), vec![0, 448, 1124, WIDE]);
    }

    #[test]
    fn narrow_steps_aside_when_wide_is_right_next_to_it() {
        let marks = stop_marks(PRESET_1 + 16 + 360 + 40);
        assert_eq!(marks.iter().map(|m| m.label).collect::<Vec<_>>(), vec!["Hidden", "Wide", "Full"]);
    }

    #[test]
    fn a_narrow_middle_has_only_the_two_ends() {
        let marks = stop_marks(600);
        assert_eq!(marks.iter().map(|m| m.label).collect::<Vec<_>>(), vec!["Hidden", "Full"]);
    }

    #[test]
    fn an_arrow_key_walks_one_mark_and_stops_at_each_end() {
        let marks = stop_marks(WIDE);
        assert_eq!(step(&marks, Stop::Hidden, -1, WIDE), Some(Stop::Hidden));
        assert_eq!(step(&marks, Stop::Hidden, 1, WIDE), Some(Stop::At(448)));
        assert_eq!(step(&marks, Stop::At(448), 1, WIDE), Some(Stop::Widest));
        assert_eq!(step(&marks, Stop::Widest, 1, WIDE), Some(Stop::Full));
        assert_eq!(step(&marks, Stop::Full, 1, WIDE), Some(Stop::Full));
        assert_eq!(step(&marks, Stop::Full, -1, WIDE), Some(Stop::Widest));
    }

    #[test]
    fn an_arrow_key_from_a_dragged_width_goes_to_the_mark_on_that_side() {
        let marks = stop_marks(WIDE);
        assert_eq!(step(&marks, Stop::At(800), 1, WIDE), Some(Stop::Widest));
        assert_eq!(step(&marks, Stop::At(800), -1, WIDE), Some(Stop::At(448)));
    }

    #[test]
    fn clicking_walks_hidden_narrow_wide_full_and_back() {
        let mut stop = Stop::Hidden;
        let mut seen = vec![];
        for _ in 0..4 {
            stop = next_stop(stop, WIDE);
            seen.push(stop);
        }
        assert_eq!(seen, [Stop::At(448), Stop::Widest, Stop::Full, Stop::Hidden]);
        assert_eq!(next_stop(Stop::At(800), WIDE), Stop::Widest);
    }

    #[test]
    fn with_no_room_beside_a_click_is_hidden_or_full() {
        assert_eq!(next_stop(Stop::Hidden, 600), Stop::Full);
        assert_eq!(next_stop(Stop::At(300), 600), Stop::Hidden);
    }

    #[test]
    fn a_release_keeps_its_width_inside_and_snaps_outside() {
        assert_eq!(dragged_stop(20, WIDE), Stop::Hidden);
        assert_eq!(dragged_stop(300, WIDE), Stop::At(448));
        assert_eq!(dragged_stop(620, WIDE), Stop::At(620));
        assert_eq!(dragged_stop(1120, WIDE), Stop::Widest);
        assert_eq!(dragged_stop(1250, WIDE), Stop::Widest);
        assert_eq!(dragged_stop(1400, WIDE), Stop::Full);
        assert_eq!(dragged_stop(200, 600), Stop::Hidden);
        assert_eq!(dragged_stop(400, 600), Stop::Full);
    }

    #[test]
    fn a_drag_cannot_leave_the_middle() {
        assert_eq!(drag_width(-40, WIDE), 0);
        assert_eq!(drag_width(5_000, WIDE), WIDE);
        assert_eq!(drag_width(600, WIDE), 600);
    }

    #[test]
    fn hidden_and_full_have_no_width_of_their_own() {
        assert_eq!(stop_width(Stop::Hidden, WIDE), None);
        assert_eq!(stop_width(Stop::Full, WIDE), None);
        assert_eq!(stop_width(Stop::Widest, WIDE), Some(1124));
        assert_eq!(stop_width(Stop::Widest, 600), Some(PRESET_1));
    }
}
