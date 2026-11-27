//! The call's small motion: things popping in when they mount, and fades that turn round from
//! wherever they are. All of it runs off the clock and asks for frames while it moves.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::spring::{Preset, Spring};

use crate::theme as t;

/// `CallBubbles`' spring.
pub const BUBBLE: Preset = Preset { stiffness: 420.0, damping: 30.0, mass: 1.0 };
/// `MobileSheet`'s panel.
pub const SHEET: Preset = Preset { stiffness: 400.0, damping: 36.0, mass: 1.0 };
/// `VoiceSheetButton`'s pop.
pub const SHEET_BUTTON: Preset = Preset { stiffness: 400.0, damping: 24.0, mass: 1.0 };

thread_local! {
    static MOUNTED: RefCell<HashMap<String, (i64, i64)>> = RefCell::new(HashMap::new());
    static FADES: RefCell<HashMap<String, (bool, f32, i64)>> = RefCell::new(HashMap::new());
}

fn keep_drawing(now: i64) {
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
}

/// When `key` was first drawn. Not drawn for 200ms counts as gone, so it pops in again next time.
pub fn mounted(key: &str, now: i64) -> i64 {
    MOUNTED.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, (_, seen)| now - *seen < 200);
        let e = m.entry(key.to_string()).or_insert((now, now));
        e.1 = now;
        e.0
    })
}

/// A 0 to 1 spring started at `since`, as motion's `initial` to `animate`.
pub fn sprung(preset: Preset, since: i64, now: i64) -> f32 {
    let mut s = Spring::new(0.0, preset);
    s.set_target(1.0);
    let (v, speed) = s.at((now - since).max(0) as f64 / 1000.0);
    if speed != 0.0 || v != 1.0 {
        keep_drawing(now);
    }
    v as f32
}

/// A tween of `ms` from `since`, on `ease`, 0 to 1.
pub fn tween(since: i64, ms: f32, now: i64, ease: impl Fn(f32) -> f32) -> f32 {
    let p = ((now - since) as f32 / ms).clamp(0.0, 1.0);
    if p < 1.0 {
        keep_drawing(now);
    }
    ease(p)
}

/// motion's `backOut`: `cubic-bezier(0.33, 1.53, 0.69, 0.99)`.
pub fn back_out(p: f32) -> f32 {
    t::cubic_bezier(0.33, 1.53, 0.69, 0.99, p)
}

/// `MiniControls`' entrance: each button from 15px to the left and clear, 0.2s `backOut`, 75ms apart.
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

/// How far `name` is towards on, 0 to 1, fading over `ms` on `ease` and turning round from where
/// it is when `on` flips mid-fade, as a CSS transition does.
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
    fn a_mount_is_remembered_while_drawn_and_forgotten_after() {
        assert_eq!(mounted("a", 0), 0);
        assert_eq!(mounted("a", 150), 0);
        assert_eq!(mounted("a", 300), 0);
        assert_eq!(mounted("a", 600), 600, "gone for 300ms, so it mounts again");
    }

    #[test]
    fn the_pops_settle_at_one() {
        assert!(sprung(BUBBLE, 0, 30) < 0.8);
        assert_eq!(sprung(BUBBLE, 0, 2000), 1.0);
        assert_eq!(sprung(SHEET_BUTTON, 0, 2000), 1.0);
        assert!((back_out(1.0) - 1.0).abs() < 1e-3 && back_out(0.5) > 1.0);
    }
}
