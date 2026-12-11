use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, Client, Shared};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Side {
    Left,
    Right,
    Bottom,
}

const SIDE_WIDTH: f32 = 280.0;
const WINDOW_WIDTH: f32 = 1282.0;
const BOTTOM_FRACTION: f32 = 0.75;
const CLOSE_MS: f32 = 300.0;

pub fn sheet(side: Side, body: AnyElement, closing: f32, cx: &mut Context<Client>) -> AnyElement {
    let window_h = crate::voice_view::WINDOW_HEIGHT;
    let now = crate::now_ms();
    let since = crate::call_motion::mounted("sheet", now);
    let shade = crate::call_motion::tween(since, 200.0, now, |p| t::cubic_bezier(0.0, 0.0, 0.58, 1.0, p)) * (1.0 - closing);
    let out = (1.0 - crate::call_motion::sprung(crate::call_motion::SHEET, since, now)).max(closing);
    let panel = div()
        .absolute()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_1))
        .shadow_lg()
        .child(body);
    let panel = match side {
        Side::Bottom => panel
            .left_0()
            .right_0()
            .bottom(px(-out * window_h * BOTTOM_FRACTION))
            .h(px(window_h * BOTTOM_FRACTION))
            .rounded_tl(px(12.0))
            .rounded_tr(px(12.0)),
        Side::Left => panel.top_0().left(px(-out * SIDE_WIDTH)).bottom_0().w(px(SIDE_WIDTH)),
        Side::Right => panel.top_0().right(px(-out * SIDE_WIDTH)).bottom_0().w(px(SIDE_WIDTH)),
    };

    div()
        .id("sheet")
        .absolute()
        .inset_0()
        .child(
            div()
                .id("sheet-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000080))
                .opacity(shade)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_voice_sheet();
                        cx.notify();
                    }),
                ),
        )
        .child(panel)
        .into_any_element()
}

pub fn button(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !gryt_core::narrow_layout::is_tiny_window(view.window_width(), true) {
        return None;
    }
    if view.in_voice.is_none() || view.voice_sheet {
        return None;
    }
    let now = crate::now_ms();
    let k = crate::call_motion::sprung(crate::call_motion::SHEET_BUTTON, crate::call_motion::mounted("voice-sheet-button", now), now);
    let size = 56.0 * k;
    Some(
        div()
            .id("voice-sheet-button")
            .absolute()
            .bottom(px(80.0 + (56.0 - size) / 2.0))
            .right(px(16.0 + (56.0 - size) / 2.0))
            .opacity(k.clamp(0.0, 1.0))
            .flex()
            .size(px(size))
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(rgb(t::ACCENT_9))
            .shadow_lg()
            .child(icons::icon(icons::PHONE_CALL_FILL, 26.0 * k, t::ON_ACCENT))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.open_voice_sheet();
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

pub fn voice_sheet(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let held = crate::call_motion::fade("voice-sheet", view.voice_sheet, CLOSE_MS, crate::now_ms(), |p| t::cubic_bezier(0.25, 0.1, 0.25, 1.0, p));
    if held <= 0.0 {
        return None;
    }
    let body = div()
        .flex()
        .flex_1()
        .overflow_hidden()
        .p_3()
        .children(crate::voice_view::panel(
            view,
            view.in_voice.as_deref(),
            WINDOW_WIDTH - 24.0,
            crate::voice_view::WINDOW_HEIGHT * BOTTOM_FRACTION - 24.0,
            false,
            cx,
        ))
        .into_any_element();
    Some(sheet(Side::Bottom, body, if view.voice_sheet { 0.0 } else { 1.0 - held }, cx))
}
