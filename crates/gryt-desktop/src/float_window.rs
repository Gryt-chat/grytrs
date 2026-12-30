use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{prelude::*, px};

// Left, top, width and height, inside the app's window.
pub type Rect = (f32, f32, f32, f32);

// Which sides follow the mouse, as -1 or 1. With neither, the whole thing moves.
type Edge = (i8, i8);

#[derive(Clone, Copy)]
struct Grab {
    mouse: (f32, f32),
    from: Rect,
    edge: Edge,
    least: (f32, f32),
}

#[derive(Default)]
struct Frame {
    // Where it was dropped, and the size it was given. Until then it's at home.
    at: Option<(f32, f32)>,
    size: Option<(f32, f32)>,
    room: (f32, f32),
    grab: Option<Grab>,
}

impl Frame {
    // Always whole inside the window, also after the window got smaller.
    fn rect(&self, home: Rect) -> Rect {
        let (w, h) = self.size.map_or((home.2, home.3), |(w, h)| (w.min(self.room.0), h.min(self.room.1)));
        let (x, y) = self.at.unwrap_or((home.0, home.1));
        (x.clamp(0.0, (self.room.0 - w).max(0.0)), y.clamp(0.0, (self.room.1 - h).max(0.0)), w, h)
    }

    fn moved(&mut self, mouse: (f32, f32)) {
        let Some(Grab { mouse: start, from: (x, y, w, h), edge, least }) = self.grab else { return };
        let (dx, dy) = (mouse.0 - start.0, mouse.1 - start.1);
        if edge == (0, 0) {
            self.at = Some((x + dx, y + dy));
            return;
        }
        let side = |edge: i8, at: f32, len: f32, by: f32, least: f32, room: f32| match edge {
            0 => (at, len),
            1 => (at, (len + by).min(room - at).max(least)),
            _ => {
                let long = (len - by).min(at + len).max(least);
                (at + len - long, long)
            }
        };
        let ((x, w), (y, h)) = (side(edge.0, x, w, dx, least.0, self.room.0), side(edge.1, y, h, dy, least.1, self.room.1));
        (self.at, self.size) = (Some((x, y)), Some((w, h)));
    }
}

thread_local! {
    static FRAMES: RefCell<HashMap<&'static str, Frame>> = RefCell::new(HashMap::new());
}

fn with<R>(key: &'static str, f: impl FnOnce(&mut Frame) -> R) -> R {
    FRAMES.with_borrow_mut(|m| f(m.entry(key).or_default()))
}

// Shown again, it starts at home.
pub fn forget(key: &'static str) {
    FRAMES.with_borrow_mut(|m| m.remove(key));
}

// `home` gets the size of the app's window.
pub fn rect(key: &'static str, home: impl FnOnce((f32, f32)) -> Rect) -> Rect {
    with(key, |f| f.rect(home(f.room)))
}

pub fn grab(key: &'static str, from: Rect, edge: Edge, least: (f32, f32)) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    move |e, _, cx| {
        cx.stop_propagation();
        with(key, |f| f.grab = Some(Grab { mouse: (e.position.x.into(), e.position.y.into()), from, edge, least }));
    }
}

// Goes behind the window, over the whole app: it measures the room and follows the mouse, also outside the window.
pub fn tracker(key: &'static str) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let room = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if with(key, |f| std::mem::replace(&mut f.room, room)) != room {
                window.refresh();
            }
        },
        move |_, _, window, _| {
            window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, _| {
                if phase == gpui::DispatchPhase::Bubble && with(key, |f| f.grab.is_some()) {
                    with(key, |f| f.moved((e.position.x.into(), e.position.y.into())));
                    window.refresh();
                }
            });
            window.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, _, _| {
                if phase == gpui::DispatchPhase::Bubble && e.button == gpui::MouseButton::Left {
                    with(key, |f| f.grab = None);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

const EDGES: [(Edge, gpui::CursorStyle); 8] = {
    use gpui::CursorStyle::{ResizeLeftRight as X, ResizeUpDown as Y, ResizeUpLeftDownRight as Down, ResizeUpRightDownLeft as Up};
    [((0, -1), Y), ((0, 1), Y), ((-1, 0), X), ((1, 0), X), ((-1, -1), Down), ((1, 1), Down), ((1, -1), Up), ((-1, 1), Up)]
};

// The corners come last, so they win over the sides.
pub fn edges(key: &'static str, from: Rect, least: (f32, f32)) -> Vec<gpui::AnyElement> {
    EDGES
        .iter()
        .enumerate()
        .map(|(i, (edge, cursor))| {
            let thick = px(if edge.0 != 0 && edge.1 != 0 { 18.0 } else { 8.0 });
            let out = px(-5.0);
            gpui::div()
                .id((key, i))
                .absolute()
                .cursor(*cursor)
                .map(|d| match edge.0 { -1 => d.left(out).w(thick), 1 => d.right(out).w(thick), _ => d.left_0().right_0() })
                .map(|d| match edge.1 { -1 => d.top(out).h(thick), 1 => d.bottom(out).h(thick), _ => d.top_0().bottom_0() })
                .on_mouse_down(gpui::MouseButton::Left, grab(key, from, *edge, least))
                .into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Rect = (100.0, 100.0, 400.0, 300.0);

    fn pulled(edge: Edge, by: (f32, f32)) -> Rect {
        let mut f = Frame { room: (1000.0, 600.0), ..Default::default() };
        f.grab = Some(Grab { mouse: (0.0, 0.0), from: HOME, edge, least: (300.0, 200.0) });
        f.moved(by);
        f.rect(HOME)
    }

    #[test]
    fn a_side_that_is_pulled_moves_and_the_other_stays() {
        assert_eq!(pulled((0, 0), (50.0, -30.0)), (150.0, 70.0, 400.0, 300.0));
        assert_eq!(pulled((1, 1), (60.0, 40.0)), (100.0, 100.0, 460.0, 340.0));
        assert_eq!(pulled((-1, -1), (-60.0, 40.0)), (40.0, 140.0, 460.0, 260.0));
        assert_eq!(pulled((-1, 0), (900.0, 0.0)), (200.0, 100.0, 300.0, 300.0), "no smaller than it may be");
        assert_eq!(pulled((1, 1), (5000.0, 5000.0)), (100.0, 100.0, 900.0, 500.0), "no larger than the window");
        assert_eq!(pulled((0, 0), (5000.0, 5000.0)), (600.0, 300.0, 400.0, 300.0));
    }

    #[test]
    fn a_smaller_window_keeps_it_inside() {
        let f = Frame { at: Some((600.0, 300.0)), size: Some((400.0, 300.0)), room: (500.0, 250.0), grab: None };
        assert_eq!(f.rect(HOME), (100.0, 0.0, 400.0, 250.0));
    }
}
