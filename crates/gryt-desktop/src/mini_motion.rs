use std::cell::RefCell;

use gpui::{AnyElement, Bounds, IntoElement, Pixels};

const MS: f32 = 250.0;

#[derive(Default)]
struct State {
    tiny: Option<bool>,
    from: Option<Bounds<Pixels>>,
    start: i64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

// Switching mini mode, the chat starts at its old size and spot and grows or shrinks into the new one.
pub fn wrap(tiny: bool, chat: impl IntoElement, window: &mut gpui::Window) -> AnyElement {
    let now = crate::now_ms();
    // The probe still holds the last frame's layout, which on the switching frame is the old one.
    let slot = crate::probe::bounds("thread-slot");
    let grown = STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.tiny.is_some_and(|t| t != tiny) {
            s.from = slot;
            s.start = now;
        }
        s.tiny = Some(tiny);
        let p = ((now - s.start) as f32 / MS).clamp(0.0, 1.0);
        if p >= 1.0 {
            s.from = None;
        }
        s.from.zip(slot).and_then(|(from, to)| grow(from, to, crate::theme::cubic_bezier(0.4, 0.0, 0.2, 1.0, p)))
    });
    match grown {
        Some((scale, origin)) => {
            window.request_animation_frame();
            crate::ui::scaled_from(scale, origin, chat).into_any_element()
        }
        None => chat.into_any_element(),
    }
}

// One scale for both axes, about the point that maps `to`'s left and top edges onto `from`'s.
fn grow(from: Bounds<Pixels>, to: Bounds<Pixels>, p: f32) -> Option<(f32, (f32, f32))> {
    let f = f32::from;
    let s0 = f(from.size.width) / f(to.size.width).max(1.0);
    if (1.0 - s0).abs() < 0.01 {
        return None;
    }
    let x = (f(from.left()) - f(to.left()) * s0) / (1.0 - s0);
    let y = (f(from.top()) - f(to.top()) * s0) / (1.0 - s0);
    let origin = ((x - f(to.left())) / f(to.size.width).max(1.0), (y - f(to.top())) / f(to.size.height).max(1.0));
    Some((s0 + (1.0 - s0) * p, origin))
}

#[cfg(test)]
mod tests {
    use super::grow;
    use gpui::{point, px, size, Bounds};

    #[test]
    fn it_starts_on_the_old_spot_and_ends_on_the_new() {
        let from = Bounds::new(point(px(300.0), px(60.0)), size(px(500.0), px(800.0)));
        let to = Bounds::new(point(px(0.0), px(40.0)), size(px(1000.0), px(900.0)));
        let (s, (ox, oy)) = grow(from, to, 0.0).expect("scaled");
        let (px_, py_) = (ox * 1000.0, 40.0 + oy * 900.0);
        assert!((px_ + (0.0 - px_) * s - 300.0).abs() < 0.01);
        assert!((py_ + (40.0 - py_) * s - 60.0).abs() < 0.01);
        assert_eq!(grow(from, to, 1.0).expect("scaled").0, 1.0);
        assert!(grow(to, to, 0.0).is_none());
    }
}
