//! `AnimatePresence` round a block that opens with `height: 0 → "auto"` and opacity: the block is
//! measured on a probe, drawn in a clip that springs to that height, and kept while it shuts.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, AnyElement};
use gryt_core::spring::{Preset, Spring};

thread_local! {
    static OPEN: RefCell<HashMap<String, (Spring, i64)>> = RefCell::new(HashMap::new());
}

/// How far open `key` is, 0 to 1. Without `animate_mount` (motion's `initial={false}`), open on first sight is just open.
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

/// `content` opening or shutting under `key`, or `None` once it's shut. `gap` is the parent's gap,
/// taken back as it shuts so the blocks round it close up with no jump at the end.
pub fn reveal(key: &str, open: bool, preset: Preset, animate_mount: bool, gap: f32, content: impl FnOnce() -> AnyElement) -> Option<AnyElement> {
    let a = amount(key, open, preset, animate_mount);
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
