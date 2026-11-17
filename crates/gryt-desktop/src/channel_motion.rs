//! The channel list moving the way Gryt's `ChannelList` does with motion/react: a new row fades in from
//! 8px up, a row that goes fades out to 8px up out of the flow (`popLayout`), and a row that stays but
//! lands somewhere else springs there (`layout`, stiffness 350, damping 30). Opacity and y take 200ms
//! on `easeInOut`.
//!
//! GPUI lays out before anything can be measured, so on the frame the rows change the new ones are
//! drawn invisible and the old ones are drawn where they were. The next frame knows both places.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels};
use gryt_core::sidebar::Row;

use crate::ChannelRow;
use crate::theme as t;

const LAYOUT_SPRING: (f32, f32) = (350.0, 30.0);

#[derive(Clone)]
pub struct Ghost {
    pub row: Row,
    pub channel: Option<ChannelRow>,
    /// Where it sat in the list, relative to the list's top-left.
    pub at: Bounds<Pixels>,
    pub opacity: f32,
    pub dy: f32,
}

/// How to draw this frame: one entry per row, in order, and the rows that left.
pub struct Plan {
    pub rows: Vec<(f32, f32)>,
    pub ghosts: Vec<Ghost>,
}

#[derive(Clone)]
struct Placed {
    key: String,
    row: Row,
    channel: Option<ChannelRow>,
    at: Bounds<Pixels>,
}

#[derive(Default)]
struct State {
    drawn: bool,
    last: Vec<Placed>,
    this: Vec<(String, Row, Option<ChannelRow>)>,
    applied: Vec<f32>,
    measuring: Option<Vec<Placed>>,
    moving: HashMap<String, (f32, Instant)>,
    entering: HashMap<String, Instant>,
    leaving: Vec<(Placed, Instant)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn fade() -> Duration {
    Duration::from_millis(t::ROW_FADE_MS)
}

fn eased(since: Instant) -> f32 {
    t::motion_ease_in_out(since.elapsed().as_secs_f32() / fade().as_secs_f32())
}

impl State {
    fn offset(&self, key: &str) -> f32 {
        self.moving.get(key).map_or(0.0, |(dy, since)| {
            let (x, rest) = t::spring(LAYOUT_SPRING.0, LAYOUT_SPRING.1, since.elapsed().as_secs_f32());
            if rest { 0.0 } else { dy * (1.0 - x) }
        })
    }

    fn leaving_ghosts(&self) -> Vec<Ghost> {
        self.leaving
            .iter()
            .filter(|(_, since)| since.elapsed() < fade())
            .map(|(p, since)| {
                let v = eased(*since);
                Ghost { row: p.row.clone(), channel: p.channel.clone(), at: p.at, opacity: 1.0 - v, dy: -8.0 * v }
            })
            .collect()
    }

    fn plan(&mut self, rows: &[(String, Row, Option<ChannelRow>)]) -> Plan {
        let keys: Vec<&str> = rows.iter().map(|(k, ..)| k.as_str()).collect();
        let last: Vec<&str> = self.last.iter().map(|p| p.key.as_str()).collect();
        self.this = rows.to_vec();
        if self.drawn && !self.last.is_empty() && keys != last {
            // Measure first: the new rows unseen, the old ones where they were.
            let mut ghosts: Vec<Ghost> = self
                .last
                .iter()
                .map(|p| Ghost { row: p.row.clone(), channel: p.channel.clone(), at: p.at, opacity: 1.0, dy: self.offset(&p.key) })
                .collect();
            ghosts.extend(self.leaving_ghosts());
            self.measuring = Some(self.last.clone());
            self.applied = vec![0.0; rows.len()];
            return Plan { rows: vec![(0.0, 0.0); rows.len()], ghosts };
        }
        let rows_plan: Vec<(f32, f32)> = keys
            .iter()
            .map(|k| match self.entering.get(*k) {
                Some(since) if since.elapsed() < fade() => {
                    let v = eased(*since);
                    (v, -8.0 * (1.0 - v))
                }
                _ => (1.0, self.offset(k)),
            })
            .collect();
        self.applied = rows_plan.iter().map(|(_, dy)| *dy).collect();
        Plan { rows: rows_plan, ghosts: self.leaving_ghosts() }
    }

    /// The rows' bounds as laid out this frame, in order. Says whether anything is still moving.
    fn measured(&mut self, bounds: &[Bounds<Pixels>]) -> bool {
        self.drawn = true;
        let Some(top) = bounds.first() else {
            self.last.clear();
            return false;
        };
        let origin = gpui::point(top.origin.x, top.origin.y - gpui::px(*self.applied.first().unwrap_or(&0.0)));
        let placed: Vec<Placed> = self
            .this
            .iter()
            .zip(bounds)
            .zip(&self.applied)
            .map(|(((key, row, channel), b), dy)| Placed {
                key: key.clone(),
                row: row.clone(),
                channel: channel.clone(),
                at: Bounds { origin: gpui::point(b.origin.x - origin.x, b.origin.y - origin.y - gpui::px(*dy)), size: b.size },
            })
            .collect();
        if let Some(old) = self.measuring.take() {
            let now = Instant::now();
            for p in &placed {
                match old.iter().find(|o| o.key == p.key) {
                    Some(o) => {
                        let dy = f32::from(o.at.origin.y - p.at.origin.y) + self.offset(&p.key);
                        if dy.abs() > 0.5 {
                            self.moving.insert(p.key.clone(), (dy, now));
                        }
                    }
                    // A row in a folder that was already there opens with its folder, not on its own.
                    None if !p.row.item.parent_item_id.as_ref().is_some_and(|f| old.iter().any(|o| &o.key == f)) => {
                        self.entering.insert(p.key.clone(), now);
                    }
                    None => {}
                }
            }
            for o in old.into_iter().filter(|o| !placed.iter().any(|p| p.key == o.key)) {
                self.leaving.push((o, now));
            }
        }
        self.last = placed;
        self.leaving.retain(|(_, since)| since.elapsed() < fade());
        self.entering.retain(|_, since| since.elapsed() < fade());
        self.moving.retain(|_, (_, since)| !t::spring(LAYOUT_SPRING.0, LAYOUT_SPRING.1, since.elapsed().as_secs_f32()).1);
        !self.leaving.is_empty() || !self.entering.is_empty() || !self.moving.is_empty()
    }
}

/// What to draw this frame for these rows, keyed by sidebar item id.
pub fn plan(rows: &[(String, Row, Option<ChannelRow>)]) -> Plan {
    STATE.lock().unwrap().get_or_insert_with(State::default).plan(rows)
}

/// Feed back where the rows landed: the first `rows` of the list's children.
pub fn measured(bounds: &[Bounds<Pixels>], window: &mut gpui::Window) {
    if STATE.lock().unwrap().get_or_insert_with(State::default).measured(bounds) {
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, parent: Option<&str>) -> (String, Row, Option<ChannelRow>) {
        let item = gryt_core::sidebar::Item {
            id: id.into(),
            kind: gryt_core::sidebar::Kind::Channel,
            position: None,
            channel_id: None,
            spacer_height: None,
            label: None,
            parent_item_id: parent.map(Into::into),
        };
        (id.into(), Row { item, depth: 0 }, None)
    }

    fn at(y: f32) -> Bounds<Pixels> {
        Bounds { origin: gpui::point(gpui::px(6.0), gpui::px(y)), size: gpui::size(gpui::px(200.0), gpui::px(36.0)) }
    }

    #[test]
    fn a_switch_measures_once_then_moves_enters_and_leaves() {
        let mut s = State::default();
        let first = [row("general", None), row("design", None)];
        assert!(s.plan(&first).ghosts.is_empty());
        s.measured(&[at(10.0), at(58.0)]);
        // Same rows: nothing to do.
        assert!(s.plan(&first).rows.iter().all(|(o, dy)| *o == 1.0 && *dy == 0.0));
        s.measured(&[at(10.0), at(58.0)]);
        // A switch: general stays but drops 48px, design goes, rust comes.
        let next = [row("rust", None), row("general", None)];
        let p = s.plan(&next);
        assert_eq!(p.rows, vec![(0.0, 0.0), (0.0, 0.0)], "unseen while measured");
        assert_eq!(p.ghosts.len(), 2, "the old rows stand in");
        assert!(s.measured(&[at(10.0), at(58.0)]));
        assert!((s.moving["general"].0 + 48.0).abs() < 1e-3, "starts 48px up, where it was");
        assert!(s.entering.contains_key("rust"));
        assert_eq!(s.leaving.len(), 1);
        assert_eq!(s.leaving[0].0.key, "design");
    }

    #[test]
    fn opening_a_folder_does_not_drop_its_rows_in() {
        let mut s = State::default();
        let shut = [row("folder", None)];
        s.plan(&shut);
        s.measured(&[at(10.0)]);
        s.plan(&shut);
        s.measured(&[at(10.0)]);
        s.plan(&[row("folder", None), row("child", Some("folder"))]);
        s.measured(&[at(10.0), at(40.0)]);
        assert!(!s.entering.contains_key("child"));
    }
}
