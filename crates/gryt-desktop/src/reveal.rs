use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::spring::{Preset, Spring};

thread_local! {
    static OPEN: RefCell<HashMap<String, (Spring, i64)>> = RefCell::new(HashMap::new());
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

// Motion's `height: auto` on a tween; a first sight doesn't move, as `initial={false}`.
pub fn reveal_tween(key: &str, open: bool, ms: f32, ease: impl Fn(f32) -> f32, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    let a = crate::call_motion::glide(&format!("reveal-tween:{key}"), if open { 1.0 } else { 0.0 }, ms, crate::now_ms(), ease);
    shape(key, open, a, gap, content)
}

fn shape(key: &str, open: bool, a: f32, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    if !open && a <= 0.0 {
        return None;
    }
    let probe = format!("reveal:{key}");
    let measured = div().relative().flex_none().w_full().child(crate::probe::probe(probe.clone())).child(content());
    if open && a == 1.0 {
        return Some(measured.into_any_element());
    }
    let full = crate::probe::bounds(&probe).map_or(0.0, |b| f32::from(b.size.height));
    let a = a.max(0.0);
    Some(
        div()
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
}
