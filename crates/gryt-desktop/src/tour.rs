//! `OnboardingTour` and `TourCursor`. A control the tour can point at carries
//! an `anchor`, which writes its bounds each frame the way `data-tour` lets
//! Gryt look one up. The route's presses aren't walked: most of them open
//! settings or the add-server dialog, which aren't ported.

use crate::{theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Bounds, Context, MouseButton, Pixels};
use crate::theme::{rgb, rgba};
use gryt_core::tour::{self as tr, Rect};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct State {
    pub index: usize,
    pub started: i64,
    pub found: Option<i64>,
    pub from: (f32, f32),
    pub to: (f32, f32),
}

static ANCHORS: Mutex<Option<HashMap<&'static str, (Bounds<Pixels>, i64)>>> = Mutex::new(None);

/// Put inside a `relative` control. It draws nothing.
pub fn anchor(name: &'static str) -> AnyElement {
    gpui::canvas(
        move |bounds, _, _| {
            ANCHORS.lock().expect("tour anchors").get_or_insert_with(HashMap::new).insert(name, (bounds, crate::now_ms()));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// A target counts while it was drawn in the last few frames.
fn rect(name: &str, now: i64) -> Option<Rect> {
    let held = ANCHORS.lock().expect("tour anchors");
    let (b, at) = held.as_ref()?.get(name)?;
    (now - at < 100).then(|| Rect { left: f32::from(b.origin.x), top: f32::from(b.origin.y) - crate::titlebar::HEIGHT, width: f32::from(b.size.width), height: f32::from(b.size.height) })
}

pub fn start(st: &mut Shared, window: (f32, f32)) {
    let centre = (window.0 / 2.0, window.1 / 2.0);
    st.tour = Some(State { index: 0, started: crate::now_ms(), found: None, from: centre, to: centre });
}

fn go_to(tour: &mut State, index: usize) {
    let at = cursor(tour, crate::now_ms());
    *tour = State { index, started: crate::now_ms(), found: None, from: at, to: at };
}

fn cursor(tour: &State, now: i64) -> (f32, f32) {
    let f = tr::frame(now - tour.started, tour.found.map(|f| f - tour.started));
    let e = 1.0 - (1.0 - f.travel).powi(3);
    (tour.from.0 + (tour.to.0 - tour.from.0) * e, tour.from.1 + (tour.to.1 - tour.from.1) * e)
}

fn advance(st: &mut Shared) {
    let Some(tour) = st.tour.as_mut() else { return };
    if tour.index + 1 >= tr::STEPS.len() {
        st.tour = None;
    } else {
        let next = tour.index + 1;
        go_to(tour, next);
    }
}

/// Once a frame: find the target when it's time, or give up on it.
pub fn tick(st: &mut Shared) {
    let now = crate::now_ms();
    let Some(tour) = st.tour.as_mut() else { return };
    let elapsed = now - tour.started;
    if tour.found.is_none() && elapsed >= tr::LOOK_AT_MS {
        if let Some(r) = rect(tr::STEPS[tour.index].target, now) {
            tour.from = cursor(tour, now);
            tour.to = r.centre();
            tour.found = Some(now);
        } else if tr::frame(elapsed, None).give_up {
            advance(st);
        }
    }
}

thread_local! {
    static GLIDE: std::cell::Cell<Option<(Rect, Rect, i64)>> = const { std::cell::Cell::new(None) };
}

fn mix(a: Rect, b: Rect, k: f32) -> Rect {
    let m = |x: f32, y: f32| x + (y - x) * k;
    Rect { left: m(a.left, b.left), top: m(a.top, b.top), width: m(a.width, b.width), height: m(a.height, b.height) }
}

/// The spotlight's `transition-[top,left,width,height]` on `--gryt-dur-spring` `ease-spring`: from
/// where it was drawn to the next step's cut.
fn gliding(to: Rect, now: i64) -> Rect {
    let along = |since: i64| t::ease_spring(((now - since) as f32 / t::DUR_SPRING_MS as f32).min(1.0));
    GLIDE.with(|g| {
        let (from, aim, since) = g.get().unwrap_or((to, to, now));
        let (from, since) = if aim == to { (from, since) } else { (mix(from, aim, along(since)), now) };
        g.set(Some((from, to, since)));
        mix(from, to, along(since))
    })
}

fn shade() -> gpui::Div {
    div().absolute().bg(rgba(0x00000080))
}

pub fn overlay(view: &Shared, window: (f32, f32), cx: &mut Context<Client>) -> Option<AnyElement> {
    let tour = view.tour.as_ref()?;
    let now = crate::now_ms();
    let step = tr::STEPS[tour.index];
    let f = tr::frame(now - tour.started, tour.found.map(|x| x - tour.started));
    let (w, h) = window;
    let mut layer = div().absolute().inset_0();
    if let Some(target) = tour.found.and_then(|_| rect(step.target, now)) {
        let (card_left, card_top) = tr::card_at(tr::cut(target), step.side, w, h);
        let c = gliding(tr::cut(target), now);
        // `shadow-[0_0_0_9999px_rgb(0_0_0/0.5)]` as four panes around the cut.
        let scrim = div()
            .absolute()
            .inset_0()
            .opacity(f.focus)
            .child(shade().left_0().top_0().w(px(w)).h(px(c.top.max(0.0))))
            .child(shade().left_0().top(px(c.top + c.height)).w(px(w)).bottom_0())
            .child(shade().left_0().top(px(c.top)).w(px(c.left.max(0.0))).h(px(c.height)))
            .child(shade().left(px(c.left + c.width)).top(px(c.top)).right_0().h(px(c.height)))
            .child(
                div()
                    .absolute()
                    .left(px(c.left))
                    .top(px(c.top))
                    .w(px(c.width))
                    .h(px(c.height))
                    .rounded(px(t::radius_lg()))
                    .border_2()
                    .border_color(rgb(t::ACCENT)),
            );
        let last = tour.index + 1 == tr::STEPS.len();
        let card = div()
            .id("tour-card")
            .absolute()
            .left(px(card_left))
            .top(px(card_top))
            .w(px(tr::CARD_WIDTH))
            .p_4()
            .rounded(px(t::radius_xl()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE))
            .opacity(f.focus)
            .when(f.focus > 0.0, |d| d.occlude())
            .child(div().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::ACCENT)).child(tr::step_label(tour.index)))
            .child(
                div()
                    .mt_2()
                    .mb_1()
                    .text_size(px(t::TEXT_BASE))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(t::TEXT))
                    .child(step.title),
            )
            .child(div().text_size(px(t::TEXT_SM)).line_height(px(24.0)).text_color(rgb(t::MUTED)).child(step.body))
            .child(
                div()
                    .mt_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(ui::button("tour-skip", ui::Tone::Ghost, ui::Size::Small).child(tr::SKIP).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.shared.lock().expect("ui state").tour = None;
                            cx.notify();
                        }),
                    ))
                    .child(ui::button("tour-next", ui::Tone::Primary, ui::Size::Small).child(if last { tr::DONE } else { tr::NEXT }).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            advance(&mut this.shared.lock().expect("ui state"));
                            cx.notify();
                        }),
                    )),
            );
        layer = layer.child(scrim).child(card);
    }
    let (x, y) = cursor(tour, now);
    let lean = if f.travel > 0.0 && (now - tour.found.unwrap_or(now)) < 390 {
        let (dx, dy) = (tour.to.0 - tour.from.0, tour.to.1 - tour.from.1);
        let d = (dx * dx + dy * dy).sqrt();
        if d >= 24.0 { (dx / d * 6.0, dy / d * 6.0) } else { (0.0, 0.0) }
    } else {
        (0.0, 0.0)
    };
    // `--gryt-tour-cursor`: pale-rimmed red, so it reads over the accent.
    let cursor_el = div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .opacity(if f.cursor_shown { 1.0 } else { 0.0 })
        .child(div().absolute().left(px(-19.0)).top(px(-19.0)).size(px(38.0)).rounded_full().bg(rgba(0xff4d4f61)).border_1().border_color(rgba(0x00000040)))
        .child(
            div()
                .absolute()
                .left(px(-7.0 + lean.0))
                .top(px(-7.0 + lean.1))
                .size(px(14.0))
                .rounded_full()
                .bg(rgb(0xff4d4f))
                .border_1()
                .border_color(rgba(0xffffffbf))
                .shadow_md(),
        );
    Some(layer.child(cursor_el).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spotlight_glides_to_the_next_cut_and_turns_from_where_it_is() {
        let r = |left: f32| Rect { left, top: 0.0, width: 10.0, height: 10.0 };
        let ms = t::DUR_SPRING_MS as i64;
        assert_eq!(gliding(r(0.0), 0), r(0.0));
        assert_eq!(gliding(r(100.0), 0), r(0.0), "starts where it was");
        assert_eq!(gliding(r(100.0), ms), r(100.0));
        gliding(r(200.0), ms);
        let mid = gliding(r(0.0), ms + ms / 4).left;
        assert!(mid > 100.0, "a retarget carries on from {mid}, not from the start");
        assert_eq!(gliding(r(0.0), 3 * ms).left, 0.0);
    }
}
