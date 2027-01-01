use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Render, Window};
use crate::theme::{rgb};

use crate::{theme as t, Client, Shared};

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

// A card's rounded corner shows whatever lies under it, so the strip reaches one corner radius under the covering card.
pub fn gap_strip(edge: f32, gap: f32, radius: f32, behind: bool) -> (f32, f32) {
    if behind {
        (edge - gap, gap + radius)
    } else {
        (edge - gap - radius, gap + radius)
    }
}

#[cfg(test)]
mod tests {
    use super::gap_strip;

    #[test]
    fn the_gap_strip_fills_the_corners_of_the_covering_card_and_stays_off_the_covered_one() {
        let (gap, radius) = (16.0, 20.0);
        for edge in [16.0, 200.0, 464.0, 900.0] {
            let (left, w) = gap_strip(edge, gap, radius, true);
            assert_eq!(left, edge - gap, "over a call behind the chat it starts where the call is cut off");
            assert!(left + w >= edge + radius, "it reaches past the chat card's corners");

            let (left, w) = gap_strip(edge, gap, radius, false);
            assert!(left <= edge - gap - radius, "it reaches past the voice card's corners");
            assert_eq!(left + w, edge, "over a covered chat it stops where the chat shows");
        }
    }
}
