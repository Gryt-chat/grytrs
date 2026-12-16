use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{div, prelude::*, px, SharedString};

use crate::theme as t;

#[derive(Clone, Copy)]
pub struct Scales {
    pub rest: f32,
    pub hover: f32,
    pub press: f32,
}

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
    fn at(&self, now: i64, still: bool) -> f32 {
        if still {
            return self.to;
        }
        let p = (now - self.since) as f32 / t::DUR_SPRING_MS as f32;
        self.from + (self.to - self.from) * t::ease_spring(p)
    }
}

thread_local! {
    static ALL: RefCell<HashMap<SharedString, Entry>> = RefCell::new(HashMap::new());
}

fn scale(id: &SharedString, s: Scales, now: i64, still: bool) -> f32 {
    ALL.with(|all| {
        let mut all = all.borrow_mut();
        let e = all.entry(id.clone()).or_insert(Entry { hover: false, press: false, from: s.rest, to: s.rest, since: 0 });
        let to = if e.press { s.press } else if e.hover { s.hover } else { s.rest };
        if to != e.to {
            *e = Entry { from: e.at(now, still), to, since: now, ..*e };
            crate::ANIMATE_UNTIL.fetch_max(now + t::DUR_SPRING_MS as i64, std::sync::atomic::Ordering::Relaxed);
        }
        e.at(now, still)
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

pub fn wrap(id: SharedString, size: f32, s: Scales, face: gpui::Stateful<gpui::Div>) -> gpui::Div {
    let k = now(&id, s);
    div().relative().flex_none().size(px(size)).child(crate::ui::scaled(k, listen(id, face.size(px(size)))))
}

pub fn now(id: &SharedString, s: Scales) -> f32 {
    scale(id, s, crate::now_ms(), gryt_core::spring::reduced())
}

pub fn listen(id: SharedString, face: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    let (h, d, u, o) = (id.clone(), id.clone(), id.clone(), id);
    face.on_hover(move |on: &bool, _, _| set(&h, |e| e.hover = *on))
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| set(&d, |e| e.press = true))
        .on_mouse_up(gpui::MouseButton::Left, move |_, _, _| set(&u, |e| e.press = false))
        .on_mouse_up_out(gpui::MouseButton::Left, move |_, _, _| set(&o, |e| e.press = false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovering_springs_to_the_hover_scale_and_back_from_wherever_it_is() {
        let id = SharedString::from("t");
        let s = tile(false);
        assert_eq!(scale(&id, s, 0, false), 1.0);
        set(&id, |e| e.hover = true);
        assert_eq!(scale(&id, s, 1000, false), 1.0);
        let mid = scale(&id, s, 1000 + 135, false);
        assert!(mid > 1.03, "overshoots on the way: {mid}");
        assert!((scale(&id, s, 1000 + 500, false) - 1.03).abs() < 1e-6);
        set(&id, |e| e.press = true);
        assert!((scale(&id, s, 2000, false) - 1.03).abs() < 1e-6);
        assert!((scale(&id, s, 2500, false) - 0.96).abs() < 1e-6);
    }

    #[test]
    fn with_reduced_motion_it_lands_on_the_scale_at_once() {
        let id = SharedString::from("still");
        let s = tile(false);
        assert_eq!(scale(&id, s, 0, true), 1.0);
        set(&id, |e| e.hover = true);
        assert_eq!(scale(&id, s, 1000, true), 1.03);
        set(&id, |e| e.press = true);
        assert_eq!(scale(&id, s, 1001, true), 0.96);
    }
}
