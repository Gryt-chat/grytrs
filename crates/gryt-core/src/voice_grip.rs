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
const KEY_GAP: i64 = 64;
const LAND_SLACK: i64 = 32;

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

pub fn dragged_stop(x: i64, room: i64) -> Stop {
    let hidden_under = PRESET_1 - LAND_SLACK;
    let Some(most) = widest(room) else {
        return if x < hidden_under.min(room - LAND_SLACK) { Stop::Hidden } else { Stop::Full };
    };
    match x {
        _ if x < hidden_under => Stop::Hidden,
        _ if x < PRESET_1 => Stop::At(PRESET_1),
        _ if x > most + LAND_SLACK => Stop::Full,
        _ if x >= most => Stop::Widest,
        _ => Stop::At(x),
    }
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

pub fn held_width(px: i64, room: i64) -> i64 {
    (px.max(0) + 16).min(room)
}

pub fn members_side(stop: Stop, held: Option<Stop>, forced: bool, room: i64, grip_room: i64) -> (i64, bool) {
    let rest = held.unwrap_or(stop);
    if rest != Stop::Hidden && (rest == Stop::Full || forced) {
        return (room + 16, true);
    }
    (shown_width(rest, grip_room).min(room), false)
}

fn key_stops(room: i64) -> Vec<(Stop, i64)> {
    let mut out = vec![(Stop::Hidden, 0)];
    if let Some(most) = widest(room) {
        if most - PRESET_1 >= KEY_GAP {
            out.push((Stop::At(PRESET_1), PRESET_1));
        }
        out.push((Stop::Widest, most));
    }
    out.push((Stop::Full, room));
    out
}

pub fn step(stop: Stop, by: i64, room: i64) -> Option<Stop> {
    let stops = key_stops(room);
    let x = match stop {
        Stop::Hidden => 0,
        Stop::Full => room,
        other => stop_width(other, room)?,
    };
    if let Some(at) = stops.iter().position(|&(s, sx)| s == stop || sx == x) {
        let next = (at as i64 + by).clamp(0, stops.len() as i64 - 1) as usize;
        return stops.get(next).map(|&(s, _)| s);
    }
    let next = if by > 0 { stops.iter().find(|&&(_, sx)| sx > x) } else { stops.iter().rev().find(|&&(_, sx)| sx < x) };
    next.map(|&(s, _)| s)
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
    fn an_arrow_key_walks_one_stop_and_stops_at_each_end() {
        assert_eq!(step(Stop::Hidden, -1, WIDE), Some(Stop::Hidden));
        assert_eq!(step(Stop::Hidden, 1, WIDE), Some(Stop::At(448)));
        assert_eq!(step(Stop::At(448), 1, WIDE), Some(Stop::Widest));
        assert_eq!(step(Stop::Widest, 1, WIDE), Some(Stop::Full));
        assert_eq!(step(Stop::Full, 1, WIDE), Some(Stop::Full));
        assert_eq!(step(Stop::Full, -1, WIDE), Some(Stop::Widest));
    }

    #[test]
    fn an_arrow_key_from_a_dragged_width_goes_to_the_stop_on_that_side() {
        assert_eq!(step(Stop::At(800), 1, WIDE), Some(Stop::Widest));
        assert_eq!(step(Stop::At(800), -1, WIDE), Some(Stop::At(448)));
    }

    #[test]
    fn an_arrow_key_skips_the_narrowest_when_the_widest_is_right_next_to_it() {
        let room = PRESET_1 + 16 + 360 + 40;
        assert_eq!(step(Stop::Hidden, 1, room), Some(Stop::Widest));
    }

    #[test]
    fn with_no_room_beside_an_arrow_key_is_hidden_or_full() {
        assert_eq!(step(Stop::Hidden, 1, 600), Some(Stop::Full));
        assert_eq!(step(Stop::Full, -1, 600), Some(Stop::Hidden));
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
    fn a_release_lands_where_the_pointer_already_is() {
        assert_eq!(dragged_stop(20, WIDE), Stop::Hidden);
        assert_eq!(dragged_stop(300, WIDE), Stop::Hidden);
        assert_eq!(dragged_stop(PRESET_1 - 33, WIDE), Stop::Hidden);
        assert_eq!(dragged_stop(PRESET_1 - 32, WIDE), Stop::At(PRESET_1));
        assert_eq!(dragged_stop(PRESET_1, WIDE), Stop::At(PRESET_1));
        assert_eq!(dragged_stop(620, WIDE), Stop::At(620));
        assert_eq!(dragged_stop(1120, WIDE), Stop::At(1120));
        assert_eq!(dragged_stop(1124, WIDE), Stop::Widest);
        assert_eq!(dragged_stop(1156, WIDE), Stop::Widest);
        assert_eq!(dragged_stop(1157, WIDE), Stop::Full);
        assert_eq!(dragged_stop(1250, WIDE), Stop::Full);
    }

    #[test]
    fn with_no_room_beside_a_release_is_hidden_or_full() {
        assert_eq!(dragged_stop(200, 600), Stop::Hidden);
        assert_eq!(dragged_stop(PRESET_1 - 33, 600), Stop::Hidden);
        assert_eq!(dragged_stop(PRESET_1 - 32, 600), Stop::Full);
        assert_eq!(dragged_stop(367, 400), Stop::Hidden);
        assert_eq!(dragged_stop(368, 400), Stop::Full);
    }

    #[test]
    fn a_held_grip_draws_the_call_under_the_pointer_all_the_way_to_the_edge() {
        assert_eq!(held_width(700, WIDE), 716);
        assert_eq!(held_width(PRESET_1, WIDE), PRESET_1 + 16);
        assert_eq!(held_width(PRESET_1 - 1, WIDE), PRESET_1 + 15);
        assert_eq!(held_width(200, WIDE), 216);
        assert_eq!(held_width(0, WIDE), 16);
        assert_eq!(held_width(-40, WIDE), 16);
        assert_eq!(held_width(WIDE, WIDE), WIDE);
    }

    #[test]
    fn the_members_list_looks_the_same_while_dragging_as_after_letting_go() {
        use crate::narrow_layout::member_list_mode;
        for window in [1100, 1400, 1700, 2200] {
            let room = window - 600;
            for x in (0..=room).step_by(4) {
                let lands = dragged_stop(x, room);
                let (w, full) = members_side(Stop::At(drag_width(x, room)), Some(lands), false, room, room);
                let dragging = member_list_mode(window, w, full, 0, true);
                let (w, full) = members_side(lands, None, false, room, room);
                assert_eq!(dragging, member_list_mode(window, w, full, 0, true), "{x} in {window}");
            }
        }
    }

    #[test]
    fn a_held_grip_lays_the_members_out_for_the_landing_not_the_pointer() {
        let x = 1300;
        let lands = dragged_stop(x, WIDE);
        assert_eq!(lands, Stop::Full);
        assert_eq!(members_side(Stop::At(x), Some(lands), false, WIDE, WIDE), (WIDE + 16, true));
        assert_ne!(members_side(Stop::At(x), Some(lands), false, WIDE, WIDE), members_side(Stop::At(x), None, false, WIDE, WIDE));
        assert_eq!(members_side(Stop::At(700), Some(Stop::At(700)), false, WIDE, WIDE), (716, false));
    }

    #[test]
    fn a_hidden_landing_is_never_laid_out_as_full() {
        assert_eq!(members_side(Stop::At(0), Some(Stop::Hidden), true, WIDE, WIDE), (shown_width(Stop::Hidden, WIDE), false));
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
