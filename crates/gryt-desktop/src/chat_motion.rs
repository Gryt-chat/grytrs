//! Things over the composer coming and going the way `AnimatePresence` moves them in Gryt: the
//! format bar on `ComposerFormatBar`'s spring, the typing line on `TypingIndicator`'s 0.15s.

use std::cell::RefCell;
use std::collections::HashMap;

use gryt_core::spring::{Preset, Spring};

thread_local! {
    static POPS: RefCell<HashMap<&'static str, (Spring, i64)>> = RefCell::new(HashMap::new());
}

/// How far in `key` is, 0 to 1, springing towards `open`. Keeps the frames coming while it moves.
pub fn amount(key: &'static str, open: bool, preset: Preset) -> f32 {
    let now = crate::now_ms();
    POPS.with(|pops| {
        let mut pops = pops.borrow_mut();
        let (spring, at) = pops.entry(key).or_insert((Spring::new(0.0, preset), now));
        spring.step((now - *at).max(0) as f64 / 1000.0);
        *at = now;
        spring.set_target(if open { 1.0 } else { 0.0 });
        if !spring.is_settled() {
            crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
        }
        spring.value as f32
    })
}

/// What `key` last showed, kept while it shuts and dropped once it's gone.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ghost_outlives_its_value_until_the_spring_shuts() {
        let g = Ghost::new();
        assert_eq!(g.hold(Some(1), 0.0), Some(1));
        assert_eq!(g.hold(None, 0.4), Some(1));
        assert_eq!(g.hold(None, 0.0), None);
    }
}
