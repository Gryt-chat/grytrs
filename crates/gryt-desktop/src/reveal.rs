use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::spring::{Preset, Spring};

thread_local! {
    static OPEN: RefCell<HashMap<String, (Spring, i64)>> = RefCell::new(HashMap::new());
    static TWEENS: RefCell<HashMap<String, (f32, f32, i64)>> = RefCell::new(HashMap::new());
}

fn amount(key: &str, open: bool, preset: Preset, animate_mount: bool) -> f32 {
    let now = crate::now_ms();
    OPEN.with(|all| {
        let mut all = all.borrow_mut();
        let start = if open && !animate_mount { 1.0 } else { 0.0 };
        let (spring, at) = all.entry(key.to_string()).or_insert((Spring::new(start, preset), now));
        spring.set_target(if open { 1.0 } else { 0.0 });
        spring.step((now - *at).max(0) as f64 / 1000.0);
        *at = now;
        if !spring.is_settled() {
            crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
        }
        spring.value as f32
    })
}

pub fn reveal(key: &str, open: bool, preset: Preset, animate_mount: bool, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    shape(key, open, amount(key, open, preset, animate_mount), gap, content)
}

fn tween_at(from: f32, to: f32, start: i64, now: i64, ms: f32, ease: &impl Fn(f32) -> f32) -> f32 {
    match (now - start) as f32 / ms {
        p if p <= 0.0 => from,
        p if p >= 1.0 => to,
        p => from + (to - from) * ease(p),
    }
}

fn tween(key: &str, to: f32, ms: f32, now: i64, ease: impl Fn(f32) -> f32) -> f32 {
    tween_from(key, to, to, ms, now, ease)
}

// Pruned only by `forget`: GPUI draws nothing while idle, so a block opening after a pause must still know it was shut.
fn tween_from(key: &str, first: f32, to: f32, ms: f32, now: i64, ease: impl Fn(f32) -> f32) -> f32 {
    TWEENS.with(|all| {
        let mut all = all.borrow_mut();
        let (from, target, start) = all.entry(key.to_string()).or_insert((first, to, now));
        if *target != to {
            *from = tween_at(*from, *target, *start, now, ms, &ease);
            *target = to;
            *start = now;
        }
        if ((now - *start) as f32) < ms {
            crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
        }
        tween_at(*from, *target, *start, now, ms, &ease)
    })
}

// Motion's `height: auto` on a tween; a first sight doesn't move, as `initial={false}`.
pub fn reveal_tween(key: &str, open: bool, ms: f32, ease: impl Fn(f32) -> f32, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    let a = tween(key, if open { 1.0 } else { 0.0 }, ms, crate::now_ms(), ease);
    shape(key, open, a, gap, content)
}

// Motion's default for height and opacity, 0.3s (0.25, 0.1, 0.35, 1); a block there at mount (`forget`) grows in too.
pub fn reveal_default(key: &str, open: bool, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    let ease = |p| crate::theme::cubic_bezier(0.25, 0.1, 0.35, 1.0, p);
    let a = tween_from(key, 0.0, if open { 1.0 } else { 0.0 }, 300.0, crate::now_ms(), ease);
    shape(key, open, a, gap, content)
}

pub fn forget(prefix: &str) {
    TWEENS.with(|all| all.borrow_mut().retain(|key, _| !key.starts_with(prefix)));
}

fn shape(key: &str, open: bool, a: f32, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    if !open && a <= 0.0 {
        return None;
    }
    let probe = format!("reveal:{key}");
    let shown = crate::probe::probe(format!("shown:{key}"));
    let measured = div().relative().flex_none().w_full().child(crate::probe::probe(probe.clone())).child(content());
    if open && a == 1.0 {
        return Some(measured.child(shown).into_any_element());
    }
    let full = crate::probe::bounds(&probe).map_or(0.0, |b| f32::from(b.size.height));
    let a = a.max(0.0);
    Some(
        div()
            .relative()
            .child(shown)
            .flex_none()
            .w_full()
            .h(px(full * a))
            .mt(px(-gap * (1.0 - a.min(1.0))))
            .overflow_hidden()
            .opacity(a.min(1.0))
            .child(measured)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_on_first_sight_is_just_open_unless_the_mount_animates() {
        assert_eq!(amount("a", true, gryt_core::spring::QUICK, false), 1.0);
        assert_eq!(amount("b", true, gryt_core::spring::QUICK, true), 0.0);
        assert_eq!(amount("c", false, gryt_core::spring::QUICK, false), 0.0);
    }

    #[test]
    fn a_tween_opens_after_any_pause_and_turns_round_from_where_it_was() {
        let linear = |p: f32| p;
        assert_eq!(tween("t", 0.0, 300.0, 0, linear), 0.0);
        assert_eq!(tween("t", 1.0, 300.0, 10_000, linear), 0.0);
        assert!((tween("t", 1.0, 300.0, 10_150, linear) - 0.5).abs() < 0.01);
        assert!((tween("t", 0.0, 300.0, 10_150, linear) - 0.5).abs() < 0.01);
        assert!((tween("t", 0.0, 300.0, 10_300, linear) - 0.25).abs() < 0.01);
        assert_eq!(tween("t", 0.0, 300.0, 11_000, linear), 0.0);
    }

    #[test]
    fn a_presence_block_grows_in_on_mount_and_a_remount_starts_over() {
        let linear = |p: f32| p;
        assert_eq!(tween_from("p-a", 0.0, 1.0, 300.0, 0, linear), 0.0);
        assert!((tween_from("p-a", 0.0, 1.0, 300.0, 150, linear) - 0.5).abs() < 0.01);
        assert_eq!(tween_from("p-a", 0.0, 1.0, 300.0, 300, linear), 1.0);
        forget("p-");
        assert_eq!(tween_from("p-a", 0.0, 0.0, 300.0, 400, linear), 0.0);
        assert_eq!(tween_from("p-a", 0.0, 1.0, 300.0, 1_000, linear), 0.0);
    }
}
