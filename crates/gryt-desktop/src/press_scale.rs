//! `hover:scale-[…] active:scale-[0.96]` with `transition-[scale] duration-(--gryt-dur-spring) ease-spring`,
//! for a fixed-size tile. GPUI can't scale a div, so the tile is drawn bigger or smaller round its slot's centre.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, SharedString};

use crate::theme as t;

/// The scale at rest, under the pointer, and pressed.
#[derive(Clone, Copy)]
pub struct Scales {
    pub rest: f32,
    pub hover: f32,
    pub press: f32,
}

/// The option tiles: 1.03 under the pointer, 1.04 and 1.06 when it's the one worn.
pub fn tile(on: bool) -> Scales {
    if on {
        Scales { rest: 1.04, hover: 1.06, press: 0.96 }
    } else {
        Scales { rest: 1.0, hover: 1.03, press: 0.96 }
    }
}

#[derive(Clone, Copy)]
struct Entry {
    hover: bool,
    press: bool,
    from: f32,
    to: f32,
    since: i64,
}

impl Entry {
    fn at(&self, now: i64) -> f32 {
        let p = (now - self.since) as f32 / t::DUR_SPRING_MS as f32;
        self.from + (self.to - self.from) * t::ease_spring(p)
    }
}

thread_local! {
    static ALL: RefCell<HashMap<SharedString, Entry>> = RefCell::new(HashMap::new());
}

/// The scale to draw `id` at now, starting a transition from wherever it is when its target moved.
fn scale(id: &SharedString, s: Scales, now: i64) -> f32 {
    ALL.with(|all| {
        let mut all = all.borrow_mut();
        let e = all.entry(id.clone()).or_insert(Entry { hover: false, press: false, from: s.rest, to: s.rest, since: 0 });
        let to = if e.press { s.press } else if e.hover { s.hover } else { s.rest };
        if to != e.to {
            *e = Entry { from: e.at(now), to, since: now, ..*e };
            crate::ANIMATE_UNTIL.fetch_max(now + t::DUR_SPRING_MS as i64, std::sync::atomic::Ordering::Relaxed);
        }
        e.at(now)
    })
}

fn set(id: &SharedString, f: impl FnOnce(&mut Entry)) {
    ALL.with(|all| {
        if let Some(e) = all.borrow_mut().get_mut(id) {
            f(e);
        }
    });
    crate::wake();
}

/// `face` in a `size` slot, scaled. `face` gets the pointer handlers and must not set its own size.
pub fn wrap(id: SharedString, size: f32, s: Scales, face: gpui::Stateful<gpui::Div>) -> gpui::Div {
    let k = scale(&id, s, crate::now_ms());
    let drawn = size * k;
    let off = (size - drawn) / 2.0;
    let (h, d, u, o) = (id.clone(), id.clone(), id.clone(), id);
    div().relative().flex_none().size(px(size)).child(
        face.absolute()
            .top(px(off))
            .left(px(off))
            .size(px(drawn))
            .on_hover(move |on: &bool, _, _| set(&h, |e| e.hover = *on))
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| set(&d, |e| e.press = true))
            .on_mouse_up(gpui::MouseButton::Left, move |_, _, _| set(&u, |e| e.press = false))
            .on_mouse_up_out(gpui::MouseButton::Left, move |_, _, _| set(&o, |e| e.press = false)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovering_springs_to_the_hover_scale_and_back_from_wherever_it_is() {
        let id = SharedString::from("t");
        let s = tile(false);
        assert_eq!(scale(&id, s, 0), 1.0);
        set(&id, |e| e.hover = true);
        assert_eq!(scale(&id, s, 1000), 1.0);
        let mid = scale(&id, s, 1000 + 135);
        assert!(mid > 1.03, "overshoots on the way: {mid}");
        assert!((scale(&id, s, 1000 + 500) - 1.03).abs() < 1e-6);
        set(&id, |e| e.press = true);
        assert!((scale(&id, s, 2000) - 1.03).abs() < 1e-6);
        assert!((scale(&id, s, 2500) - 0.96).abs() < 1e-6);
    }
}
