use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Render, Window};
use crate::theme::{rgb};

use crate::{theme as t, voice_view::GUTTER_WIDTH, Client, Shared};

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

// A rounded corner shows what lies under it; the strip fills only the covering card's corner boxes, as a fading chat shows the rest through.
#[derive(Debug, PartialEq)]
pub struct GapStrip {
    pub gutter: (f32, f32),
    pub corners: (f32, f32),
    pub radius: f32,
}

pub fn gap_strip(voice_drawn: f32, voice_min: f32, chat_left: f32, covered: f32) -> Option<GapStrip> {
    let radius = t::radius_lg().max(t::radius_surface());
    if voice_drawn < voice_min {
        let gap = GUTTER_WIDTH.min(chat_left);
        Some(GapStrip { gutter: ((chat_left - gap).max(0.0), gap), corners: (chat_left, radius), radius })
    } else if covered > 0.0 {
        let gap = GUTTER_WIDTH.min(voice_drawn);
        let left = (voice_drawn - gap - radius).max(0.0);
        Some(GapStrip { gutter: (voice_drawn - gap, gap), corners: (left, voice_drawn - gap - left), radius })
    } else {
        None
    }
}

pub fn gap_strip_element(s: GapStrip) -> AnyElement {
    let bg = || div().absolute().bg(rgb(t::BG));
    let corner = || bg().left(px(s.corners.0)).w(px(s.corners.1)).h(px(s.radius));
    div()
        .absolute()
        .inset_0()
        .child(bg().top_0().bottom_0().left(px(s.gutter.0)).w(px(s.gutter.1)))
        .child(corner().top_0())
        .child(corner().bottom_0())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{gap_strip, GapStrip};
    use crate::theme as t;

    fn radii<R>(lg: u32, surface: u32, f: impl FnOnce() -> R) -> R {
        let vars = [("--gryt-radius-lg", lg), ("--gryt-radius-surface", surface)].map(|(k, v)| (k.to_string(), format!("{v}px"))).into_iter().collect();
        t::scoped(&vars, false, f)
    }

    #[test]
    fn behind_the_chat_the_strip_follows_the_chat_edge_and_fills_its_corners() {
        radii(20, 20, || {
            assert_eq!(gap_strip(400.0, 464.0, 340.0, 60.0 / 180.0), Some(GapStrip { gutter: (324.0, 16.0), corners: (340.0, 20.0), radius: 20.0 }));
            assert_eq!(gap_strip(300.0, 464.0, 300.0, 0.0), Some(GapStrip { gutter: (284.0, 16.0), corners: (300.0, 20.0), radius: 20.0 }));
            assert_eq!(gap_strip(10.0, 464.0, 10.0, 0.0), Some(GapStrip { gutter: (0.0, 10.0), corners: (10.0, 20.0), radius: 20.0 }));
        });
    }

    #[test]
    fn over_a_covered_chat_the_strip_follows_the_call_edge_and_fills_the_call_corners() {
        radii(20, 20, || {
            assert_eq!(gap_strip(600.0, 464.0, 340.0, 1.0), Some(GapStrip { gutter: (584.0, 16.0), corners: (564.0, 20.0), radius: 20.0 }));
            assert_eq!(gap_strip(464.0, 464.0, 400.0, 0.3), Some(GapStrip { gutter: (448.0, 16.0), corners: (428.0, 20.0), radius: 20.0 }));
            assert_eq!(gap_strip(30.0, 20.0, 0.0, 1.0), Some(GapStrip { gutter: (14.0, 16.0), corners: (0.0, 14.0), radius: 20.0 }));
            assert_eq!(gap_strip(10.0, 0.0, 0.0, 1.0), Some(GapStrip { gutter: (0.0, 10.0), corners: (0.0, 0.0), radius: 20.0 }));
        });
    }

    #[test]
    fn with_the_real_gap_showing_there_is_no_strip() {
        radii(20, 20, || assert_eq!(gap_strip(600.0, 464.0, 600.0, 0.0), None));
    }

    #[test]
    fn the_strip_reaches_the_larger_of_the_card_and_surface_radius() {
        for (lg, surface, want) in [(30, 24, 30.0), (12, 28, 28.0)] {
            let s = radii(lg, surface, || gap_strip(400.0, 464.0, 400.0, 0.0)).expect("a strip behind the chat");
            assert_eq!((s.corners, s.radius), ((400.0, want), want));
            let s = radii(lg, surface, || gap_strip(600.0, 464.0, 400.0, 1.0)).expect("a strip over the chat");
            assert_eq!((s.corners, s.radius), ((584.0 - want, want), want));
        }
    }
}
