use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::theme::editor as ed;
use gryt_core::theme::picker::{at_square, at_strip, hex_to_hsv, hsv_to_hex, Hsv, STRIP_STOPS};

use crate::theme::{self as t, rgb};
use crate::{icons, ui, Client};

pub type OnPick = fn(&mut Client, &'static str, String, &mut Context<Client>);

struct Pick {
    key: &'static str,
    hsv: Hsv,
    drag: Option<Part>,
    on_pick: OnPick,
    last: Option<std::time::Instant>,
    pending: bool,
    scheduled: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Square,
    Strip,
}

static PICK: Mutex<Option<Pick>> = Mutex::new(None);
static PICK_AREAS: Mutex<[Option<gpui::Bounds<gpui::Pixels>>; 2]> = Mutex::new([None, None]);
const COMMIT_EVERY: std::time::Duration = std::time::Duration::from_millis(50);
const SQUARE_W: f32 = 224.0;
const STRIP_W: f32 = SQUARE_W - 36.0;
const SQUARE_H: f32 = 160.0;

fn with_pick<R>(f: impl FnOnce(&mut Pick) -> R) -> Option<R> {
    PICK.lock().expect("colour picker").as_mut().map(f)
}

pub fn is_open(key: &str) -> bool {
    PICK.lock().expect("colour picker").as_ref().is_some_and(|p| p.key == key)
}

pub fn dragging() -> bool {
    with_pick(|p| p.drag.is_some()).unwrap_or(false)
}

pub fn live(key: &str) -> Option<String> {
    PICK.lock().expect("colour picker").as_ref().filter(|p| p.key == key).map(|p| hsv_to_hex(p.hsv))
}

pub fn close() {
    *PICK.lock().expect("colour picker") = None;
}

pub fn toggle(key: &'static str, value: &str, on_pick: OnPick) {
    let mut held = PICK.lock().expect("colour picker");
    if held.as_ref().is_some_and(|p| p.key == key) {
        *held = None;
        return;
    }
    let hsv = hex_to_hsv(value).unwrap_or(Hsv { h: 0.0, s: 0.0, v: 0.0 });
    *held = Some(Pick { key, hsv, drag: None, on_pick, last: None, pending: false, scheduled: false });
}

pub fn pick_at(c: &mut Client, part: Part, x: f64, y: f64, cx: &mut Context<Client>) {
    let (commit, schedule) = {
        let mut held = PICK.lock().expect("colour picker");
        let Some(p) = held.as_mut() else { return };
        p.hsv = match part {
            Part::Square => at_square(p.hsv.h, x, y),
            Part::Strip => Hsv { h: at_strip(x), ..p.hsv },
        };
        if p.drag.is_some() && p.last.is_some_and(|t| t.elapsed() < COMMIT_EVERY) {
            p.pending = true;
            (None, !std::mem::replace(&mut p.scheduled, true))
        } else {
            p.last = Some(std::time::Instant::now());
            p.pending = false;
            (Some((p.key, hsv_to_hex(p.hsv), p.on_pick)), false)
        }
    };
    if let Some((key, hex, on_pick)) = commit {
        on_pick(c, key, hex, cx);
    }
    if schedule {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COMMIT_EVERY).await;
            let _ = this.update(cx, |c, cx| flush(c, cx));
        })
        .detach();
    }
}

fn flush(c: &mut Client, cx: &mut Context<Client>) {
    let (key, hex, on_pick) = {
        let mut held = PICK.lock().expect("colour picker");
        let Some(p) = held.as_mut() else { return };
        p.scheduled = false;
        if !std::mem::take(&mut p.pending) {
            return;
        }
        p.last = Some(std::time::Instant::now());
        (p.key, hsv_to_hex(p.hsv), p.on_pick)
    };
    on_pick(c, key, hex, cx);
}

fn end_drag(c: &mut Client, cx: &mut Context<Client>) {
    with_pick(|p| p.drag = None);
    flush(c, cx);
}

fn pick_from(c: &mut Client, part: Part, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Client>) {
    let Some(b) = PICK_AREAS.lock().expect("picker areas")[part as usize] else { return };
    let x = f32::from(at.x - b.origin.x) / f32::from(b.size.width);
    let y = f32::from(at.y - b.origin.y) / f32::from(b.size.height);
    pick_at(c, part, x as f64, y as f64, cx);
}

fn area(part: Part) -> gpui::Canvas<()> {
    gpui::canvas(move |b, _, _| PICK_AREAS.lock().expect("picker areas")[part as usize] = Some(b), |_, _, _, _| {})
}

fn colour_of(hex: &str) -> gpui::Rgba {
    crate::member_card::css_colour(hex).unwrap_or_else(|| gpui::rgb(0x000000))
}

pub fn take_eyedropper(cx: &mut Context<Client>) {
    let Some(hex) = crate::eyedropper::take() else { return };
    let Some((key, on_pick)) = with_pick(|p| {
        if let Some(hsv) = hex_to_hsv(&hex) {
            p.hsv = hsv;
        }
        (p.key, p.on_pick)
    }) else {
        return;
    };
    let me = cx.entity();
    cx.defer(move |cx| {
        me.update(cx, |c, cx| {
            on_pick(c, key, hex, cx);
            cx.notify();
        })
    });
}

pub fn popup(value: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let mut held = PICK.lock().expect("colour picker");
    let p = held.as_mut()?;
    if p.drag.is_none() && !p.pending && hsv_to_hex(p.hsv) != value {
        if let Some(mut next) = hex_to_hsv(value) {
            if next.s == 0.0 || next.v == 0.0 {
                next.h = p.hsv.h;
            }
            p.hsv = next;
        }
    }
    let Hsv { h, s, v } = p.hsv;
    drop(held);
    let white = gpui::Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    let black = gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    let clear = |c: gpui::Rgba| gpui::Rgba { a: 0.0, ..c };
    let ring = |d: gpui::Div| d.rounded_full().border_2().border_color(gpui::white()).shadow_sm();
    let square = div()
        .id("theme-pick-square")
        .relative()
        .w(px(SQUARE_W))
        .h(px(SQUARE_H))
        .rounded(px(t::radius_sm()))
        .overflow_hidden()
        .cursor_crosshair()
        .bg(colour_of(&hsv_to_hex(Hsv { h, s: 1.0, v: 1.0 })))
        .child(area(Part::Square).absolute().inset_0())
        .child(div().absolute().inset_0().rounded(px(t::radius_sm())).bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(white, 0.0), gpui::linear_color_stop(clear(white), 1.0))))
        .child(div().absolute().inset_0().rounded(px(t::radius_sm())).bg(gpui::linear_gradient(180.0, gpui::linear_color_stop(clear(black), 0.0), gpui::linear_color_stop(black, 1.0))))
        .child(ring(div().absolute().size(px(12.0))).left(px(s as f32 * SQUARE_W - 6.0)).top(px((1.0 - v as f32) * SQUARE_H - 6.0)))
        .on_mouse_down(MouseButton::Left, cx.listener(|c, e: &gpui::MouseDownEvent, window, cx| {
            with_pick(|p| p.drag = Some(Part::Square));
            pick_from(c, Part::Square, e.position, cx);
            window.refresh();
        }));
    let last = STRIP_STOPS.len().saturating_sub(2);
    let pieces = STRIP_STOPS.windows(2).enumerate().map(move |(i, w)| {
        div().flex_1().h_full().when(i == 0, |d| d.rounded_l_full()).when(i == last, |d| d.rounded_r_full()).bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(colour_of(w[0]), 0.0), gpui::linear_color_stop(colour_of(w[1]), 1.0)))
    });
    let strip = div()
        .id("theme-pick-strip")
        .relative()
        .w(px(STRIP_W))
        .h(px(12.0))
        .cursor_pointer()
        .child(div().flex().size_full().rounded_full().overflow_hidden().children(pieces))
        .child(area(Part::Strip).absolute().inset_0())
        .child(ring(div().absolute().top(px(-2.0)).size(px(16.0))).left(px(h as f32 / 360.0 * STRIP_W - 8.0)).bg(colour_of(&hsv_to_hex(Hsv { h, s: 1.0, v: 1.0 }))))
        .on_mouse_down(MouseButton::Left, cx.listener(|c, e: &gpui::MouseDownEvent, window, cx| {
            with_pick(|p| p.drag = Some(Part::Strip));
            pick_from(c, Part::Strip, e.position, cx);
            window.refresh();
        }));
    Some(
        gpui::deferred(
            gpui::anchored().snap_to_window_with_margin(px(8.0)).child(
                div()
                    .id("theme-pick")
                    .mt_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .rounded(px(t::radius_popup()))
                    .map(|d| t::glass_bg(d, "menu", t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .shadow_lg()
                    .occlude()
                    .child(square)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("theme-pick-eyedropper")
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(28.0))
                                    .rounded(px(t::radius_sm()))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                                    .tooltip(ui::tip(ed::EYEDROPPER))
                                    .child(icons::icon(icons::EYEDROPPER_BOLD, 16.0, t::TEXT))
                                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                        cx.stop_propagation();
                                        crate::eyedropper::start(window.scale_factor(), cx);
                                    }),
                            )
                            .child(strip),
                    )
                    .on_mouse_move(cx.listener(|c, e: &gpui::MouseMoveEvent, window, cx| {
                        let Some(part) = with_pick(|p| p.drag).flatten() else { return };
                        if e.pressed_button != Some(MouseButton::Left) {
                            end_drag(c, cx);
                            return;
                        }
                        pick_from(c, part, e.position, cx);
                        window.refresh();
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|c, _, window, cx| {
                        end_drag(c, cx);
                        window.refresh();
                    }))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|c, _, window, cx| {
                        end_drag(c, cx);
                        window.refresh();
                    }))
                    .on_mouse_down_out(|_, window, _| {
                        *PICK.lock().expect("colour picker") = None;
                        window.refresh();
                    }),
            ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}
