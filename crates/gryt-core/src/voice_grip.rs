use crate::lang::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Hidden,
    Full,
    Preset2,
    At(i64),
}

impl Default for Stop {
    fn default() -> Self {
        Stop::At(PRESET_1)
    }
}

pub const PRESET_1: i64 = 352;
pub const MIN_CHAT_WIDTH: i64 = 320;
const MIN_CHAT_BESIDE_PRESET: i64 = 360;
const SNAP_PX: i64 = 8;
const GOLDEN: f64 = 0.618;

pub fn presets(room: i64) -> Option<(i64, i64)> {
    let preset2 = (room as f64 * GOLDEN).round() as i64;
    if room - PRESET_1 - 16 < MIN_CHAT_BESIDE_PRESET {
        return None;
    }
    if preset2 > room - MIN_CHAT_WIDTH || preset2 < PRESET_1 + SNAP_PX {
        return None;
    }
    Some((PRESET_1, preset2))
}

pub fn stop_width(stop: Stop, room: i64) -> Option<i64> {
    match stop {
        Stop::Hidden | Stop::Full => None,
        Stop::Preset2 => Some(presets(room).map(|(_, two)| two).unwrap_or(PRESET_1)),
        Stop::At(px) => Some(px),
    }
}

pub fn next_stop(current: Stop, room: i64) -> Stop {
    if current == Stop::Full {
        return Stop::Hidden;
    }
    if current == Stop::Preset2 {
        return Stop::Full;
    }
    let Some((one, two)) = presets(room) else {
        return if current == Stop::Hidden { Stop::Full } else { Stop::Hidden };
    };
    if current == Stop::Hidden {
        return Stop::At(one);
    }
    let at = match current {
        Stop::At(px) => px,
        _ => 0,
    };
    if one > at + SNAP_PX {
        return Stop::At(one);
    }
    if two > at + SNAP_PX {
        Stop::Preset2
    } else {
        Stop::Full
    }
}

pub fn dragged_stop(x: i64, room: i64) -> Stop {
    let mut stops: Vec<(Stop, i64)> = vec![(Stop::Hidden, 0), (Stop::Full, room)];
    if let Some((one, two)) = presets(room) {
        stops.push((Stop::At(one), one));
        stops.push((Stop::Preset2, two));
    }
    stops
        .into_iter()
        .reduce(|best, s| if (x - s.1).abs() < (x - best.1).abs() { s } else { best })
        .map(|(stop, _)| stop)
        .unwrap_or(Stop::Hidden)
}

pub fn shown_width(stop: Stop, room: i64) -> i64 {
    let chosen = stop_width(stop, room).unwrap_or(PRESET_1) + 16;
    let most = (room - MIN_CHAT_WIDTH).max(0);
    if most > 0 { chosen.min(most) } else { chosen }
}

pub fn forced_full(room: i64) -> bool {
    room > 0 && presets(room).is_none()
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
    if let Some((one, two)) = presets(room) {
        out.push(Mark { stop: Stop::At(one), x: one, label: tr("Preset 1") });
        out.push(Mark { stop: Stop::Preset2, x: two, label: tr("Preset 2") });
    }
    out.push(Mark { stop: Stop::Full, x: room, label: tr("Full") });
    out
}

pub fn step(marks: &[Mark], stop: Stop, by: i64, room: i64) -> Option<Stop> {
    let from = match stop {
        Stop::At(px) => dragged_stop(px, room),
        other => other,
    };
    let at = marks.iter().position(|m| m.stop == from)? as i64;
    let next = (at + by).clamp(0, marks.len() as i64 - 1) as usize;
    marks.get(next).map(|m| m.stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: i64 = 1200;

    #[test]
    fn the_shown_width_carries_the_gutter_and_leaves_the_chat_its_floor() {
        assert_eq!(shown_width(Stop::At(PRESET_1), WIDE), 368);
        assert_eq!(shown_width(Stop::At(5_000), WIDE), WIDE - 320);
    }

    #[test]
    fn a_middle_with_no_presets_is_forced_full() {
        assert!(forced_full(600));
        assert!(!forced_full(WIDE));
        assert!(!forced_full(0));
    }

    #[test]
    fn the_panel_opens_at_preset_one() {
        assert_eq!(Stop::default(), Stop::At(PRESET_1));
    }

    #[test]
    fn a_wide_middle_has_four_marks_in_order() {
        let marks = stop_marks(WIDE);
        assert_eq!(
            marks.iter().map(|m| m.label).collect::<Vec<_>>(),
            vec!["Hidden", "Preset 1", "Preset 2", "Full"]
        );
        assert_eq!(marks.iter().map(|m| m.x).collect::<Vec<_>>(), vec![0, 352, 742, WIDE]);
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
        assert_eq!(step(&marks, Stop::Hidden, 1, WIDE), Some(Stop::At(352)));
        assert_eq!(step(&marks, Stop::At(352), 1, WIDE), Some(Stop::Preset2));
        assert_eq!(step(&marks, Stop::Preset2, 1, WIDE), Some(Stop::Full));
        assert_eq!(step(&marks, Stop::Full, 1, WIDE), Some(Stop::Full));
    }

    #[test]
    fn a_dragged_width_steps_from_the_mark_it_looks_like() {
        let marks = stop_marks(WIDE);
        assert_eq!(step(&marks, Stop::At(700), 1, WIDE), Some(Stop::Full));
        assert_eq!(step(&marks, Stop::At(700), -1, WIDE), Some(Stop::At(352)));
    }

    #[test]
    fn a_narrow_middle_has_no_presets() {
        assert_eq!(presets(727), None);
        assert!(presets(900).is_some());
    }

    #[test]
    fn preset_two_is_the_golden_cut() {
        assert_eq!(presets(WIDE), Some((352, 742)));
    }

    #[test]
    fn preset_two_is_dropped_when_it_crowds_either_side() {
        assert_eq!(presets(900), Some((352, 556)));
        assert_eq!(presets(760), None);
        assert_eq!(presets(500), None);
    }

    #[test]
    fn clicking_walks_hidden_one_two_full_and_back() {
        let mut stop = Stop::Hidden;
        stop = next_stop(stop, WIDE);
        assert_eq!(stop, Stop::At(352));
        stop = next_stop(stop, WIDE);
        assert_eq!(stop, Stop::Preset2);
        stop = next_stop(stop, WIDE);
        assert_eq!(stop, Stop::Full);
        stop = next_stop(stop, WIDE);
        assert_eq!(stop, Stop::Hidden);
    }

    #[test]
    fn with_no_presets_a_click_is_hidden_or_full() {
        assert_eq!(next_stop(Stop::Hidden, 600), Stop::Full);
        assert_eq!(next_stop(Stop::At(300), 600), Stop::Hidden);
    }

    #[test]
    fn a_dragged_width_goes_to_the_next_stop_up() {
        assert_eq!(next_stop(Stop::At(400), WIDE), Stop::Preset2);
        assert_eq!(next_stop(Stop::At(900), WIDE), Stop::Full);
        assert_eq!(next_stop(Stop::At(350), WIDE), Stop::Preset2);
    }

    #[test]
    fn a_release_lands_on_the_nearest_stop() {
        assert_eq!(dragged_stop(20, WIDE), Stop::Hidden);
        assert_eq!(dragged_stop(360, WIDE), Stop::At(352));
        assert_eq!(dragged_stop(700, WIDE), Stop::Preset2);
        assert_eq!(dragged_stop(1150, WIDE), Stop::Full);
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
        assert_eq!(stop_width(Stop::Preset2, WIDE), Some(742));
        assert_eq!(stop_width(Stop::Preset2, 600), Some(PRESET_1));
    }
}
