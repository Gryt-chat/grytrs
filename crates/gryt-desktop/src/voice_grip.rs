//! `VoiceGrip.tsx`: the handle in the gap after the call panel. Drag it
//! anywhere and it lands on the nearest stop on release.
//!
//! The arithmetic is `gryt_core::voice_grip`, which went in with the panel.
//! This is the part you can put a pointer on.
//!
//! Geometry. The grip sits in a zero-width box so it takes no room of its
//! own: a 22x56 pill at radius 11 on `--gryt-neutral-5` behind
//! `--gryt-neutral-7`, three 4px `--gryt-neutral-10` dots at gap 4, held at
//! `top: 50%` and pulled back by half its height. It sits at `left: -19`,
//! the middle of the 16px gap, except at Full where there is no gap and it
//! moves to `-3`.
//!
//! While a drag is going, every stop gets a 2px rule down the whole area at
//! its own x plus 8, accent for the one you would land on and
//! `--gryt-neutral-7` for the rest, with a label pill 120px above the middle.
//! Full's pill hangs off the left of its rule rather than the right, which is
//! what keeps it on screen at the far edge.
//!
//! One thing GPUI does differently. A pointer capture there keeps the
//! pointer's own coordinates coming; here it is `on_drag` to start and
//! `on_drag_move` on the row, which GPUI's own docs name as the way to build
//! a resize handle. The 3px threshold is GPUI's own rather than
//! `DRAG_THRESHOLD_PX`, since the drag does not begin until it passes one.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Render, Window};
use crate::theme::{rgb};

use crate::{theme as t, Client, Shared};

use gryt_core::voice_grip::{self as grip, Stop};

/// What a grip drag carries. Nothing: the pointer's x is the whole state,
/// and it arrives on the move event.
#[derive(Clone, Debug)]
pub struct GripDrag;

/// GPUI wants a view to draw under the pointer. A resize handle has none, so
/// this is an empty one.
pub struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The handle. `left` is relative to the gap it sits in.
pub fn handle(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let dragging = view.grip_target.is_some();
    let at_full = view.voice_stop == Stop::Full;
    div()
        .relative()
        .w(px(0.0))
        .flex_none()
        .child(
            div()
                .id("voice-grip")
                .absolute()
                .top(px(crate::voice_view::PANEL_HEIGHT / 2.0 - 28.0))
                .left(px(if at_full { -3.0 } else { -19.0 }))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .w(px(22.0))
                .h(px(56.0))
                .rounded(px(11.0))
                .bg(rgb(t::NEUTRAL_5))
                .border_1()
                .border_color(rgb(t::NEUTRAL_7))
                .when(dragging, |d| d.cursor_grabbing())
                .when(!dragging, |d| d.cursor_grab())
                .children((0..3).map(|_| {
                    div().size(px(4.0)).rounded(px(2.0)).bg(rgb(t::NEUTRAL_10))
                }))
                .on_drag(GripDrag, |_, _, _, cx| cx.new(|_| NoGhost))
                // Enter and Space are `nextVoiceStop`; the arrow keys step a
                // mark at a time. A click is the same as Enter, because this
                // window has no focus ring to tab to yet.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.grip_press();
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// The rules and their labels, over the whole middle area, while a drag is
/// going. Drawn by the row rather than by the grip, because the grip's own
/// box is zero wide.
pub fn marks(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let target = view.grip_target?;
    let _ = cx;
    let room = crate::voice_view::ROOM;
    Some(
        div()
            .absolute()
            .inset_0()
            .children(grip::stop_marks(room).into_iter().map(|m| {
                let on = m.stop == target;
                // Held 2px inside each edge, so the rule at Hidden and the
                // one at Full are both visible rather than half off.
                let left = crate::voice_view::MIDDLE_LEFT
                    + (m.x + 8).clamp(2, room - 2) as f32;
                let pill = div()
                    .absolute()
                    .top(px(crate::voice_view::PANEL_HEIGHT / 2.0 - 120.0))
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
                    .top_0()
                    .bottom_0()
                    .left(px(left))
                    .w(px(2.0))
                    .rounded(px(1.0))
                    .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_7 }))
                    // Full's pill hangs off the left of its rule; every
                    // other one hangs off the right.
                    .child(if m.stop == Stop::Full {
                        pill.right(px(8.0))
                    } else {
                        pill.left(px(8.0))
                    })
            }))
            .into_any_element(),
    )
}
