//! The chat's small things coming and going the way `AnimatePresence` moves them in Gryt: the
//! format bar, the typing line, the hover bar, reaction chips and the room they take.

use std::cell::RefCell;
use std::collections::HashMap;

use gryt_core::protocol::Reaction;
use gryt_core::spring::{Preset, Spring};

/// `MessageRow`'s room for reactions: its own spring, a little stiffer in the damping than `BOUNCY`.
pub const ROOM: Preset = Preset { stiffness: 500.0, damping: 30.0, mass: 1.0 };

thread_local! {
    static POPS: RefCell<HashMap<String, (Spring, i64)>> = RefCell::new(HashMap::new());
    static CHIPS: RefCell<HashMap<String, Vec<(Reaction, Spring, i64)>>> = RefCell::new(HashMap::new());
    static HOVERED: RefCell<Option<(String, u8)>> = const { RefCell::new(None) };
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
        spring.set_target(if open { 1.0 } else { 0.0 });
        step(spring, at, now);
        let v = spring.value as f32;
        // Shut and still is the same as never opened, so per-message keys don't pile up.
        if !mount_open && v == 0.0 && spring.is_settled() {
            pops.remove(key);
        }
        v
    })
}

/// How far in `key` is, 0 to 1, springing towards `open` from 0. Keeps the frames coming while it moves.
pub fn amount(key: &str, open: bool, preset: Preset) -> f32 {
    spring_to(key, open, preset, false)
}

/// Like `amount`, but what's there the first time it's drawn is just there (`initial={false}`).
pub fn follow(key: &str, open: bool, preset: Preset) -> f32 {
    spring_to(key, open, preset, true)
}

/// The message row under the pointer, which GPUI's `group_hover` can't animate. `part` is a bit:
/// the bar sits above the row's bounds, so moving onto it must not count as leaving.
pub fn set_hovered(id: &str, part: u8, on: bool) {
    HOVERED.with(|h| {
        let mut h = h.borrow_mut();
        let mut parts = match h.as_ref() {
            Some((held, p)) if held == id => *p,
            _ if on => 0,
            _ => return,
        };
        parts = if on { parts | part } else { parts & !part };
        *h = (parts != 0).then(|| (id.to_string(), parts));
    });
    crate::wake();
}

pub fn hovered(id: &str) -> bool {
    HOVERED.with(|h| h.borrow().as_ref().is_some_and(|(held, _)| held == id))
}

/// `message`'s reaction chips with how far in each is, 0 to 1 on `BOUNCY`. One that went keeps its
/// place while it shrinks; those there when the message is first drawn don't pop, so call it for every row.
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
        set_hovered("m", 1, true);
        set_hovered("m", 1, false);
        set_hovered("m", 2, true);
        assert!(hovered("m"));
        set_hovered("m", 1, true);
        set_hovered("m", 2, true);
        set_hovered("m", 1, false);
        assert!(hovered("m"));
        set_hovered("m", 2, false);
        assert!(!hovered("m"));
    }

    #[test]
    fn a_ghost_outlives_its_value_until_the_spring_shuts() {
        let g = Ghost::new();
        assert_eq!(g.hold(Some(1), 0.0), Some(1));
        assert_eq!(g.hold(None, 0.4), Some(1));
        assert_eq!(g.hold(None, 0.0), None);
    }
}
