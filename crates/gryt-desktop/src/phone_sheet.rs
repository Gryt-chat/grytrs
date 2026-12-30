use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use gpui::{div, prelude::*, px, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

use crate::pages::Held;
use crate::theme::{self as t, rgb};
use crate::ui;

static ON: AtomicBool = AtomicBool::new(false);
const TOP_RADIUS: f32 = 24.0;
// The strip a sheet is dragged down by.
const GRIP: f32 = 24.0;
const OUT_MS: f32 = 250.0;
// Until a sheet has been drawn once.
const GUESS: f32 = 600.0;

thread_local! {
    static PULL: RefCell<Option<(&'static str, Held)>> = const { RefCell::new(None) };
    // Where a sheet let go of was, for its way back or out.
    static LET_GO: RefCell<HashMap<&'static str, (f32, i64)>> = Default::default();
    static CLOSING: Cell<Option<f32>> = const { Cell::new(None) };
}

pub fn set(on: bool) {
    ON.store(on, Relaxed);
}

pub fn on() -> bool {
    ON.load(Relaxed)
}

// In a phone-sized window a dialog is the phone's sheet: full width, from the bottom edge, with a grabber.
pub fn shape<E: gpui::Styled + ParentElement>(e: E) -> E {
    if !on() {
        return e;
    }
    let grabber = div().w(px(36.0)).h(px(4.0)).rounded_full().bg(rgb(t::NEUTRAL_7));
    e.w_full().max_w_full().mx_0().rounded_b(px(0.0)).rounded_t(px(TOP_RADIUS)).child(div().absolute().top(px(6.0)).left_0().right_0().flex().justify_center().child(grabber))
}

fn height(id: &'static str) -> f32 {
    ui::popup_of(id).map_or(GUESS, |b| f32::from(b.size.height).max(1.0))
}

fn ease(p: f32) -> f32 {
    t::cubic_bezier(0.25, 0.1, 0.25, 1.0, p)
}

// How far below its place a sheet is drawn, and how much of the shade behind it shows.
pub fn lowered(id: &'static str) -> (f32, f32) {
    let height = height(id);
    let low = below(id, height);
    (low, 1.0 - (low / height).clamp(0.0, 1.0))
}

fn below(id: &'static str, height: f32) -> f32 {
    if let Some(y) = PULL.with_borrow(|p| p.as_ref().filter(|p| p.0 == id).map(|p| p.1.by)) {
        return y;
    }
    let now = crate::now_ms();
    let let_go = LET_GO.with_borrow(|l| l.get(id).copied());
    if let Some(gone) = CLOSING.get() {
        let from = let_go.map_or(0.0, |(y, _)| y);
        return from + (height - from) * ease(gone.min(1.0));
    }
    let since = crate::call_motion::mounted(&format!("sheet-{id}"), now);
    // One let go of on its way out is a new sheet the next time it opens.
    let let_go = let_go.filter(|(_, at)| since <= *at);
    if let Some((y, at)) = let_go {
        return y * (1.0 - crate::call_motion::tween(at, OUT_MS, now, ease));
    }
    LET_GO.with_borrow_mut(|l| l.remove(id));
    if gryt_core::spring::reduced() { 0.0 } else { (1.0 - crate::call_motion::sprung(crate::call_motion::SHEET, since, now)).max(0.0) * height }
}

// Set while a dialog that has closed is drawn on its way out.
pub fn closing(gone: Option<Duration>) {
    CLOSING.set(gone.map(|g| g.as_secs_f32() * 1000.0 / OUT_MS));
}

pub fn disappears_in() -> Duration {
    if on() && !gryt_core::spring::reduced() { Duration::from_millis(OUT_MS as u64) } else { ui::DISAPPEAR }
}

// Dragged down past a third, or on its way there when it's let go.
fn drops(y: f32, speed: f32, height: f32) -> bool {
    y + speed * 0.2 > height / 3.0
}

pub fn pull(id: &'static str) -> impl IntoElement {
    let take = move || PULL.with_borrow_mut(|p| p.take_if(|p| p.0 == id)).map(|p| p.1);
    let let_go = move |y: f32| LET_GO.with_borrow_mut(|l| l.insert(id, (y, crate::now_ms())));
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |e: &MouseDownEvent, phase, _, _| {
                let on_grip = ui::popup_of(id).is_some_and(|b| b.contains(&e.position) && e.position.y - b.origin.y < px(GRIP));
                if phase == DispatchPhase::Capture && e.button == MouseButton::Left && ui::on_top(id) && on_grip {
                    PULL.set(Some((id, Held::at(f32::from(e.position.y)))));
                }
            });
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                // Let go outside the window, where nobody said so.
                if e.pressed_button.is_none() && let Some(held) = take() {
                    let_go(held.by);
                }
                let moved = PULL.with_borrow_mut(|p| p.as_mut().filter(|p| p.0 == id).map(|p| p.1.to(f32::from(e.position.y))));
                if moved.is_some() {
                    cx.stop_propagation();
                    window.refresh();
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let Some(held) = take() else { return };
                let_go(held.by);
                if drops(held.by, held.thrown(), height(id)) {
                    crate::confirm_dialog::escape(window, cx);
                }
                window.refresh();
            });
        },
    )
    .absolute()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sheet_drops_past_a_third_or_on_its_way_there() {
        assert!(super::drops(210.0, 0.0, 600.0));
        assert!(!super::drops(150.0, 0.0, 600.0));
        assert!(super::drops(60.0, 900.0, 600.0));
        assert!(!super::drops(210.0, -300.0, 600.0));
    }
}
