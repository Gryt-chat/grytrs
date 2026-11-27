//! `MobileSheet.tsx` and `VoiceSheetButton.tsx`: the way back to a call from
//! a layout with no room to draw one.
//!
//! The sheet slides in from a side over a `rgba(0,0,0,0.5)` backdrop, on
//! `--gryt-neutral-1` under a `0 0 24px rgba(0,0,0,0.3)` shadow. From the
//! bottom it is the full width and 75% of the window tall with 12px top
//! corners; from a side it is 280px and the full height, square. Escape
//! closes it, and so does the backdrop.
//!
//! The button is a 56px circle at `bottom: 80, right: 16` under a
//! `0 4px 16px rgba(0,0,0,0.25)` shadow, with a 26px phone glyph. It is only
//! drawn while this device is in a call on this server.
//!
//! What decides "no room to draw one" is `narrow_layout`, which went into
//! Core with this. The window here is wider than every step of it, so the
//! button is reachable from the debug socket rather than by resizing —
//! `findings/narrow-layout.md` has what the steps are.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, Client, Shared};

/// All three, because the sheet takes all three. `MobileServerView` opens
/// the channel list from the left and the member list from the right; the
/// call is the only one that comes up from the bottom, and the only one
/// ported so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Side {
    Left,
    Right,
    Bottom,
}

/// `defaultSize`: the full width and 75% of the height from the bottom, or
/// 280px and the full height from a side.
const SIDE_WIDTH: f32 = 280.0;
/// The window's own width, which the sheet spans. Measured rather than
/// queried, for the same reason the grid's box is.
const WINDOW_WIDTH: f32 = 1282.0;
const BOTTOM_FRACTION: f32 = 0.75;

/// `sheet` draws the backdrop and the panel; the caller fills the panel.
pub fn sheet(side: Side, body: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let window_h = crate::voice_view::WINDOW_HEIGHT;
    // The backdrop fades over 0.2s and the panel comes in from its edge on the 400/36 spring.
    let now = crate::now_ms();
    let since = crate::call_motion::mounted("sheet", now);
    let shade = crate::call_motion::tween(since, 200.0, now, |p| t::cubic_bezier(0.0, 0.0, 0.58, 1.0, p));
    let out = 1.0 - crate::call_motion::sprung(crate::call_motion::SHEET, since, now);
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

/// `VoiceSheetButton`. Only while this device is in a call on this server:
/// the real one is inside an `AnimatePresence` that mounts on `connected`.
pub fn button(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    // `MobileServerView` is what draws this, and that view is only used at a
    // tiny window. A wide one has the panel beside the chat, so the way back
    // to the call is already on screen.
    if !gryt_core::narrow_layout::is_tiny_window(view.window_width(), true) {
        return None;
    }
    if view.in_voice.is_none() || view.voice_sheet {
        return None;
    }
    // `scale: 0` to 1 with the opacity on the 400/24 spring, drawn growing round its centre.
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

/// The sheet with the call in it. `display: flex` on the box around
/// `VoiceView` is load-bearing there: without it the box sizes to content and
/// the panel collapses.
pub fn voice_sheet(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.voice_sheet {
        return None;
    }
    let body = div()
        .flex()
        .flex_1()
        .overflow_hidden()
        .p_3()
        // `voiceWidth="100%"`: the sheet is the whole width, less its own
        // `p-3` either side.
        .children(crate::voice_view::panel(
            view,
            view.in_voice.as_deref(),
            WINDOW_WIDTH - 24.0,
            // The sheet's own box, less its `p-3` either side.
            crate::voice_view::WINDOW_HEIGHT * BOTTOM_FRACTION - 24.0,
            false,
            cx,
        ))
        .into_any_element();
    Some(sheet(Side::Bottom, body, cx))
}
