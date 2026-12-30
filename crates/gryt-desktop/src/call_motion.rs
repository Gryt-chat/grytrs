use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::spring::{Preset, Spring};

use crate::theme as t;

pub const BUBBLE: Preset = Preset { stiffness: 420.0, damping: 30.0, mass: 1.0 };
pub const SHEET: Preset = Preset { stiffness: 400.0, damping: 36.0, mass: 1.0 };
pub const SHEET_BUTTON: Preset = Preset { stiffness: 400.0, damping: 24.0, mass: 1.0 };

thread_local! {
    static MOUNTED: RefCell<HashMap<String, (i64, u64)>> = RefCell::new(HashMap::new());
    static FRAME: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static FADES: RefCell<HashMap<String, (bool, f32, i64)>> = RefCell::new(HashMap::new());
    static GLIDES: RefCell<HashMap<String, (f32, f32, i64, i64)>> = RefCell::new(HashMap::new());
    static SCROLLS: RefCell<HashMap<&'static str, ScrollGlide>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
struct ScrollGlide {
    from: f32,
    to: f32,
    since: i64,
    ms: f32,
    last: f32,
}

// Chromium's smooth scrollIntoView centring `row`, measured on Electron 40: sqrt(distance) / 60 s on cubic-bezier(0.4, 0, 0, 1).
pub fn scroll_centre(key: &'static str, scroll: &gpui::ScrollHandle, row: gpui::Bounds<gpui::Pixels>) {
    let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.origin.y + b.size.height / 2.0);
    glide_scroll(key, scroll, mid(row) - mid(scroll.bounds()));
}

pub fn scroll_nearest(key: &'static str, scroll: &gpui::ScrollHandle, row: gpui::Bounds<gpui::Pixels>, margin: f32) {
    let view = scroll.bounds();
    let above = f32::from(row.top() - view.top()) - margin;
    let below = f32::from(row.bottom() - view.bottom()) + margin;
    let by = if above < 0.0 { above } else if below > 0.0 { below.min(above) } else { return };
    glide_scroll(key, scroll, by);
}

fn glide_scroll(key: &'static str, scroll: &gpui::ScrollHandle, by: f32) {
    let from = f32::from(scroll.offset().y);
    let to = (from - by).clamp(-f32::from(scroll.max_offset().y), 0.0);
    let ms = (to - from).abs().sqrt() / 60.0 * 1000.0;
    SCROLLS.with(|s| s.borrow_mut().insert(key, ScrollGlide { from, to, since: crate::now_ms(), ms, last: from }));
    crate::wake();
}

// Call from render; a scroll by the user since the last step ends the glide.
pub fn step_scroll(key: &'static str, scroll: &gpui::ScrollHandle) {
    let Some(g) = SCROLLS.with(|s| s.borrow().get(key).copied()) else { return };
    let at = scroll.offset();
    let now = crate::now_ms();
    let p = ((now - g.since) as f32 / g.ms.max(1.0)).clamp(0.0, 1.0);
    let y = g.from + (g.to - g.from) * t::cubic_bezier(0.4, 0.0, 0.0, 1.0, p);
    let done = (f32::from(at.y) - g.last).abs() > 0.5 || p >= 1.0;
    if (f32::from(at.y) - g.last).abs() <= 0.5 {
        scroll.set_offset(gpui::point(at.x, gpui::px(y)));
    }
    SCROLLS.with(|s| {
        let mut s = s.borrow_mut();
        if done {
            s.remove(key);
        } else {
            s.insert(key, ScrollGlide { last: y, ..g });
        }
    });
    if !done {
        keep_drawing(now);
    }
}

pub(crate) fn keep_drawing(now: i64) {
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
}

pub fn next_frame() {
    FRAME.with(|f| f.set(f.get() + 1));
}

// Counted in frames, not ms: an idle window draws nothing for seconds, and that is not an unmount.
pub fn mounted(key: &str, now: i64) -> i64 {
    let frame = FRAME.with(|f| f.get());
    MOUNTED.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, (_, seen)| frame - *seen <= 1);
        let e = m.entry(key.to_string()).or_insert((now, frame));
        e.1 = frame;
        e.0
    })
}

pub fn sprung(preset: Preset, since: i64, now: i64) -> f32 {
    let mut s = Spring::new(0.0, preset);
    s.set_target(1.0);
    let (v, speed) = s.at((now - since).max(0) as f64 / 1000.0);
    if speed != 0.0 || v != 1.0 {
        keep_drawing(now);
    }
    v as f32
}

pub fn tween(since: i64, ms: f32, now: i64, ease: impl Fn(f32) -> f32) -> f32 {
    let p = ((now - since) as f32 / ms).clamp(0.0, 1.0);
    if p < 1.0 {
        keep_drawing(now);
    }
    ease(p)
}

pub fn back_out(p: f32) -> f32 {
    t::cubic_bezier(0.33, 1.53, 0.69, 0.99, p)
}

pub fn stagger(items: Vec<AnyElement>) -> Vec<AnyElement> {
    if items.is_empty() {
        return items;
    }
    let now = crate::now_ms();
    let since = mounted("mini-controls", now);
    items
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            let p = tween(since + 75 * i as i64, 200.0, now, back_out);
            div().relative().left(px(-15.0 * (1.0 - p))).opacity(p.clamp(0.0, 1.0)).child(e).into_any_element()
        })
        .collect()
}

pub fn fade(name: &str, on: bool, ms: f32, now: i64, ease: impl Fn(f32) -> f32) -> f32 {
    FADES.with(|f| {
        let mut f = f.borrow_mut();
        let (was, from, since) = *f.entry(name.to_string()).or_insert((on, if on { 1.0 } else { 0.0 }, 0));
        let at = |since: i64, from: f32, to: bool| {
            let k = ease(((now - since) as f32 / ms).clamp(0.0, 1.0));
            from + (if to { 1.0 } else { 0.0 } - from) * k
        };
        let (from, since) = if was == on { (from, since) } else { (at(since, from, was), now) };
        f.insert(name.to_string(), (on, from, since));
        if now - since < ms as i64 {
            keep_drawing(now);
        }
        at(since, from, on)
    })
}

// Puts a fade where a finger or the mouse left it, so letting go carries on from there.
pub fn set_fade(name: &str, value: f32, now: i64) {
    FADES.with(|f| f.borrow_mut().insert(name.to_string(), (true, value, now)));
    keep_drawing(now);
}

// A CSS transition on one value: a new target starts from what's shown, and a first sight doesn't move.
pub fn glide(name: &str, to: f32, ms: f32, now: i64, ease: impl Fn(f32) -> f32) -> f32 {
    GLIDES.with(|g| {
        let mut g = g.borrow_mut();
        g.retain(|_, e| now - e.3 < 200);
        let (from, target, since, _) = *g.get(name).unwrap_or(&(to, to, 0, now));
        let at = |t: i64| from + (target - from) * ease(((t - since) as f32 / ms).clamp(0.0, 1.0));
        let (from, since) = if target == to { (from, since) } else { (at(now), now) };
        g.insert(name.to_string(), (from, to, since, now));
        let p = ((now - since) as f32 / ms).clamp(0.0, 1.0);
        if p < 1.0 {
            keep_drawing(now);
        }
        from + (to - from) * ease(p)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_turns_round_from_where_it_is() {
        let linear = |p: f32| p;
        assert_eq!(fade("t", true, 100.0, 0, linear), 1.0);
        assert_eq!(fade("t", false, 100.0, 1000, linear), 1.0);
        assert_eq!(fade("t", false, 100.0, 1050, linear), 0.5);
        assert_eq!(fade("t", true, 100.0, 1050, linear), 0.5, "turns at half");
        assert_eq!(fade("t", true, 100.0, 1100, linear), 0.75);
        assert_eq!(fade("t", true, 100.0, 1200, linear), 1.0);
    }

    #[test]
    fn a_glide_starts_where_it_shows_and_not_on_first_sight() {
        let linear = |p: f32| p;
        assert_eq!(glide("g", 40.0, 300.0, 1000, linear), 40.0);
        assert_eq!(glide("g", 100.0, 300.0, 1100, linear), 40.0);
        assert_eq!(glide("g", 100.0, 300.0, 1250, linear), 70.0);
        assert_eq!(glide("g", 0.0, 300.0, 1250, linear), 70.0, "turns from where it is");
        assert_eq!(glide("g", 0.0, 300.0, 1400, linear), 35.0);
        assert_eq!(glide("g", 0.0, 300.0, 1550, linear), 0.0);
        assert_eq!(glide("g", 50.0, 300.0, 9000, linear), 50.0, "unseen for a while counts as a first sight");
    }

    #[test]
    fn a_mount_is_remembered_while_drawn_and_forgotten_after() {
        assert_eq!(mounted("a", 0), 0);
        next_frame();
        assert_eq!(mounted("a", 5000), 0, "an idle gap between frames is not an unmount");
        next_frame();
        next_frame();
        assert_eq!(mounted("a", 6000), 6000, "skipped a frame, so it mounts again");
    }

    #[test]
    fn the_pops_settle_at_one() {
        assert!(sprung(BUBBLE, 0, 30) < 0.8);
        assert_eq!(sprung(BUBBLE, 0, 2000), 1.0);
        assert_eq!(sprung(SHEET_BUTTON, 0, 2000), 1.0);
        assert!((back_out(1.0) - 1.0).abs() < 1e-3 && back_out(0.5) > 1.0);
    }
}
