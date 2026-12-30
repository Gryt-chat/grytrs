use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Render, Window};
use crate::theme::{rgb};

use crate::{theme as t, Client, Shared};

use gryt_core::voice_grip::{self as grip, Stop};

#[derive(Clone, Debug)]
pub struct GripDrag;

pub struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub fn handle(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let dragging = view.grip_from.is_some();
    div()
        .relative()
        .w(px(0.0))
        .flex_none()
        // Deferred: the chat paints after this column and would cover the grip's right half.
        .child(gpui::deferred(crate::fade::fill(
            div()
                .id("voice-grip")
                .absolute()
                .top(px(crate::voice_view::panel_height() / 2.0 - 28.0))
                // On the panel's edge at every stop: past it, the members rail draws over the grip at Full.
                .left(px(-19.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .w(px(22.0))
                .h(px(56.0))
                .rounded(px(11.0))
                .border_1()
                .border_color(rgb(t::NEUTRAL_7))
                // Windows has no grab cursor, so it gets its own left-right resize cursor.
                .when(cfg!(windows), |d| d.cursor_ew_resize())
                .when(!cfg!(windows) && dragging, |d| d.cursor_grabbing())
                .when(!cfg!(windows) && !dragging, |d| d.cursor_grab())
                .children((0..3).map(|_| {
                    div().size(px(4.0)).rounded(px(2.0)).bg(rgb(t::NEUTRAL_10))
                }))
                .on_drag(GripDrag, |_, _, _, cx| cx.new(|_| NoGhost))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                        this.grip_held(f32::from(e.position.x));
                        cx.notify();
                    }),
                ),
            rgb(t::NEUTRAL_5),
            rgb(t::NEUTRAL_6),
        )
        .press(crate::press_scale::Scales { rest: 1.0, hover: 1.1, press: 0.92 })))
        .into_any_element()
}

pub fn marks(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let _ = cx;
    let now = crate::now_ms();
    let shown = crate::call_motion::fade("grip-marks", view.grip_from.is_some(), 150.0, now, |p| t::cubic_bezier(0.4, 0.0, 0.2, 1.0, p));
    if shown <= 0.0 {
        return None;
    }
    let room = view.grip_room();
    let target = view.grip_target.unwrap_or(match view.voice_stop {
        Stop::At(px) => grip::dragged_stop(px, room),
        other => other,
    });
    let ease = |p| t::cubic_bezier(0.4, 0.0, 0.2, 1.0, p);
    let to = match target {
        Stop::Hidden => 0.0,
        Stop::Full => room as f32,
        stop => grip::stop_width(stop, room).unwrap_or(0) as f32,
    };
    let slot_w = crate::call_motion::glide("grip-slot", to, 180.0, now, ease);
    let (left, height) = (view.middle_left(), crate::voice_view::panel_height());
    // Where the panel lands on release: its own shape, outlined.
    let slot = (slot_w > 1.0).then(|| {
        div()
            .absolute()
            .left(px(left))
            .bottom(px(crate::voice_view::GUTTER))
            .w(px(slot_w))
            .h(px(height))
            .rounded(px(t::radius_lg()))
            .border_2()
            .border_color(t::rgba((t::ACCENT_9 << 8) | 0xcc))
            .bg(t::rgba((t::ACCENT_9 << 8) | 0x14))
    });
    let mid = crate::voice_view::GUTTER + height / 2.0 + 120.0;
    Some(
        div()
            .absolute()
            .inset_0()
            .opacity(shown)
            .children(slot)
            .children(grip::stop_marks(room).into_iter().map(|m| {
                let on = m.stop == target;
                let x = left + (m.x + 8).clamp(4, room + 4) as f32;
                let dot = div()
                    .absolute()
                    .top(px(-4.0))
                    .left(px(-4.0))
                    .size(px(8.0))
                    .rounded_full()
                    .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_8 }));
                let pill = div()
                    .absolute()
                    .top(px(-10.0))
                    .whitespace_nowrap()
                    .rounded_full()
                    .px_2()
                    .py(px(2.0))
                    .text_size(px(t::TEXT_XS))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                    .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_5 }))
                    .text_color(rgb(if on { t::ON_ACCENT } else { t::NEUTRAL_11 }))
                    .child(m.label);
                div()
                    .absolute()
                    .bottom(px(mid))
                    .left(px(x))
                    .child(dot)
                    .child(if m.stop == Stop::Full { pill.right(px(10.0)) } else { pill.left(px(10.0)) })
            }))
            .into_any_element(),
    )
}
