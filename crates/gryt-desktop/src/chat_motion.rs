use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gryt_core::protocol::Reaction;
use gryt_core::spring::{Preset, Spring};

pub const ROOM: Preset = Preset { stiffness: 500.0, damping: 30.0, mass: 1.0 };

const GLIDE_TAU_MS: f32 = 50.0;
const GLIDE_MAX_MS: i64 = 600;

thread_local! {
    static GLIDE: Cell<Option<(i64, f32, i64)>> = const { Cell::new(None) };
    static POPS: RefCell<HashMap<String, (Spring, i64)>> = RefCell::new(HashMap::new());
    static CHIPS: RefCell<HashMap<String, Vec<(Reaction, Spring, i64)>>> = RefCell::new(HashMap::new());
    static HOVERED: RefCell<Option<(String, u8)>> = const { RefCell::new(None) };
    static LEFT_UNTIL: Cell<i64> = const { Cell::new(0) };
}

fn step(spring: &mut Spring, at: &mut i64, now: i64) {
    spring.step((now - *at).max(0) as f64 / 1000.0);
    *at = now;
    if !spring.is_settled() {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
}

fn spring_to(key: &str, open: bool, preset: Preset, mount_open: bool) -> f32 {
    let now = crate::now_ms();
    POPS.with(|pops| {
        let mut pops = pops.borrow_mut();
        let start = if mount_open && open { 1.0 } else { 0.0 };
        let (spring, at) = pops.entry(key.to_string()).or_insert((Spring::new(start, preset), now));
        spring.preset = crate::theme::timed(preset);
        spring.set_target(if open { 1.0 } else { 0.0 });
        step(spring, at, now);
        let v = spring.value as f32;
        if !mount_open && v == 0.0 && spring.is_settled() {
            pops.remove(key);
        }
        v
    })
}

pub fn amount(key: &str, open: bool, preset: Preset) -> f32 {
    spring_to(key, open, preset, false)
}

pub fn follow(key: &str, open: bool, preset: Preset) -> f32 {
    spring_to(key, open, preset, true)
}

// A bubble's bar can stick out past it, so leaving a bubble holds on for the way there.
const REACH_MS: i64 = 200;

pub fn set_hovered(id: &str, part: u8, on: bool) {
    set_parts(id, part, on, if crate::chat::bubbles::on() { REACH_MS } else { 0 });
}

fn set_parts(id: &str, part: u8, on: bool, reach: i64) {
    HOVERED.with(|h| {
        let mut h = h.borrow_mut();
        let mut parts = match h.as_ref() {
            Some((held, p)) if held == id => *p,
            _ if on => 0,
            _ => return,
        };
        parts = if on { parts | part } else { parts & !part };
        if parts == 0 {
            let until = crate::now_ms() + reach;
            LEFT_UNTIL.set(until);
            crate::ANIMATE_UNTIL.fetch_max(until + 50, std::sync::atomic::Ordering::Relaxed);
        }
        *h = (parts != 0 || reach > 0).then(|| (id.to_string(), parts));
    });
    crate::wake();
}

pub fn hovered(id: &str) -> bool {
    HOVERED.with(|h| h.borrow().as_ref().is_some_and(|(held, parts)| held == id && (*parts != 0 || crate::now_ms() < LEFT_UNTIL.get())))
}

pub fn on_bar(id: &str) -> bool {
    HOVERED.with(|h| h.borrow().as_ref().is_some_and(|(held, parts)| held == id && parts & 2 != 0))
}

pub fn chips(message: &str, now_live: &[Reaction]) -> Vec<(Reaction, f32, bool)> {
    let now = crate::now_ms();
    CHIPS.with(|all| {
        let mut all = all.borrow_mut();
        let first = !all.contains_key(message);
        let held = all.entry(message.to_string()).or_default();
        let mut next: Vec<(Reaction, Spring, i64)> = Vec::with_capacity(now_live.len());
        for r in now_live {
            let (spring, at) = match held.iter().position(|(h, ..)| h.src == r.src) {
                Some(i) => {
                    let (_, s, at) = held.remove(i);
                    (s, at)
                }
                None => (Spring::new(if first { 1.0 } else { 0.0 }, gryt_core::spring::BOUNCY), now),
            };
            next.push((r.clone(), spring, at));
        }
        for (i, gone) in held.drain(..).enumerate() {
            next.insert(i.min(next.len()), gone);
        }
        let mut out = Vec::with_capacity(next.len());
        next.retain_mut(|(r, spring, at)| {
            let on = now_live.iter().any(|l| l.src == r.src);
            spring.set_target(if on { 1.0 } else { 0.0 });
            step(spring, at, now);
            let keep = on || !spring.is_settled();
            if keep {
                out.push((r.clone(), spring.value as f32, on));
            }
            keep
        });
        *all.get_mut(message).expect("just held") = next;
        out
    })
}

pub struct Ghost<T>(RefCell<Option<T>>);

impl<T: Clone> Ghost<T> {
    pub const fn new() -> Self {
        Self(RefCell::new(None))
    }

    pub fn hold(&self, now: Option<T>, amount: f32) -> Option<T> {
        let mut last = self.0.borrow_mut();
        if now.is_some() {
            *last = now;
        } else if amount <= 0.0 {
            *last = None;
        }
        last.clone()
    }
}

// As in Gryt: a message landing at the bottom glides into view, following the bottom as rows measure. Scrolling up ends it.
pub fn start_glide(list: &gpui::ListState) {
    if gliding() {
        return;
    }
    let (at, max) = top(list);
    if max <= 0.0 || gryt_core::spring::reduced() {
        list.scroll_to_end();
        return;
    }
    list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: gpui::px(0.0) });
    list.scroll_by(gpui::px(at));
    let now = crate::now_ms();
    GLIDE.with(|g| g.set(Some((now, at, now))));
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
}

pub fn gliding() -> bool {
    GLIDE.with(|g| g.get().is_some())
}

pub fn stop_glide() {
    GLIDE.with(|g| g.set(None));
}

fn top(list: &gpui::ListState) -> (f32, f32) {
    let max = f32::from(list.max_offset_for_scrollbar().y);
    ((-f32::from(list.scroll_px_offset_for_scrollbar().y)).min(max), max)
}

pub fn glide(list: &gpui::ListState) {
    let Some((since, last, then)) = GLIDE.with(|g| g.get()) else { return };
    let now = crate::now_ms();
    let (at, max) = top(list);
    if max <= 0.0 || now - since > GLIDE_MAX_MS {
        list.scroll_to_end();
        stop_glide();
        return;
    }
    if at < last - 1.0 && at < max - 1.0 {
        stop_glide();
        return;
    }
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    let left = max - at;
    // The new row measures a frame after it lands, so a glide that has not moved yet is not done.
    if left < 0.5 {
        if now - since > 64 {
            list.scroll_to_end();
            stop_glide();
        }
        return;
    }
    // Capped, so a stalled frame carries on from where it was rather than jumping to the end.
    let step = (now - then).min(20) as f32;
    let want = at + left * (1.0 - (-step / GLIDE_TAU_MS).exp());
    list.scroll_by(gpui::px(want - at));
    GLIDE.with(|g| g.set(Some((since, want, now))));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(src: &str) -> Reaction {
        Reaction { src: src.into(), amount: 1, users: vec![] }
    }

    #[test]
    fn chips_there_at_first_stay_put_and_new_ones_pop_in_and_out_in_place() {
        let first = chips("m1", &[r("a"), r("b")]);
        assert_eq!(first.iter().map(|(c, a, _)| (c.src.as_str(), *a)).collect::<Vec<_>>(), [("a", 1.0), ("b", 1.0)]);
        let added = chips("m1", &[r("a"), r("b"), r("c")]);
        assert_eq!(added[2].0.src, "c");
        assert!(added[2].1 < 0.5);
        let gone = chips("m1", &[r("b"), r("c")]);
        assert_eq!(gone.iter().map(|(c, ..)| c.src.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert!(!gone[0].2 && gone[1].2);
    }

    #[test]
    fn moving_from_the_row_onto_its_bar_keeps_it_hovered_in_either_order() {
        let set = |part, on| set_parts("m", part, on, 0);
        set(1, true);
        set(1, false);
        set(2, true);
        assert!(hovered("m"));
        set(1, true);
        set(2, true);
        set(1, false);
        assert!(hovered("m"));
        set(2, false);
        assert!(!hovered("m"));
    }

    #[test]
    fn a_bubble_waits_for_the_way_to_its_bar_but_gives_way_to_another_at_once() {
        set_parts("a", 1, true, 60_000);
        set_parts("a", 1, false, 60_000);
        assert!(hovered("a") && !on_bar("a"));
        set_parts("b", 1, true, 60_000);
        set_parts("a", 1, false, 60_000);
        assert!(hovered("b") && !hovered("a"));
        set_parts("b", 1, false, -1);
        assert!(!hovered("b"));
    }

    #[test]
    fn a_ghost_outlives_its_value_until_the_spring_shuts() {
        let g = Ghost::new();
        assert_eq!(g.hold(Some(1), 0.0), Some(1));
        assert_eq!(g.hold(None, 0.4), Some(1));
        assert_eq!(g.hold(None, 0.0), None);
    }
}
