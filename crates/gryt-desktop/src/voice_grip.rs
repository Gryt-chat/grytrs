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

pub struct Column {
    pub voice_drawn: f32,
    pub voice_min: f32,
    pub chat_left: f32,
    pub covered: f32,
    pub chat_opacity: f32,
}

#[derive(Debug, PartialEq)]
pub struct GapStrip {
    pub gutter: (f32, f32),
    pub corners: (f32, f32),
    pub radius: f32,
    pub opacity: f32,
}

#[derive(Debug, PartialEq)]
pub enum Side {
    Full,
    Top(f32),
    Bottom(f32),
}

fn corner_radius() -> f32 {
    t::radius_lg().max(t::radius_surface())
}

// A rounded corner shows what lies under it; the strip fills only the covering card's corner boxes, as a fading chat shows the rest through.
pub fn gap_strip(c: Column) -> Option<GapStrip> {
    if c.voice_drawn < c.voice_min {
        (c.chat_opacity > 0.0).then(|| {
            let radius = corner_radius();
            let gap = GUTTER_WIDTH.min(c.chat_left);
            GapStrip { gutter: ((c.chat_left - gap).max(0.0), gap), corners: (c.chat_left, radius), radius, opacity: c.chat_opacity }
        })
    } else if c.covered > 0.0 {
        let radius = corner_radius();
        let gap = GUTTER_WIDTH.min(c.voice_drawn);
        let left = (c.voice_drawn - gap - radius).max(0.0);
        Some(GapStrip { gutter: (c.voice_drawn - gap, gap), corners: (left, c.voice_drawn - gap - left), radius, opacity: 1.0 })
    } else {
        None
    }
}

pub fn pieces(s: &GapStrip) -> [(Side, (f32, f32)); 3] {
    [(Side::Full, s.gutter), (Side::Top(s.radius), s.corners), (Side::Bottom(s.radius), s.corners)]
}

pub fn gap_strip_element(s: GapStrip) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .opacity(s.opacity)
        .children(pieces(&s).map(|(side, (left, w))| {
            let d = div().absolute().left(px(left)).w(px(w)).bg(rgb(t::BG));
            match side {
                Side::Full => d.top_0().bottom_0(),
                Side::Top(h) => d.top_0().h(px(h)),
                Side::Bottom(h) => d.bottom_0().h(px(h)),
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{gap_strip, pieces, Column, GapStrip, Side};
    use crate::theme as t;

    fn radii<R>(lg: u32, surface: u32, f: impl FnOnce() -> R) -> R {
        let vars = [("--gryt-radius-lg", lg), ("--gryt-radius-surface", surface)].map(|(k, v)| (k.to_string(), format!("{v}px"))).into_iter().collect();
        t::scoped(&vars, false, f)
    }

    fn strip(voice_drawn: f32, voice_min: f32, chat_left: f32, covered: f32) -> Option<GapStrip> {
        gap_strip(Column { voice_drawn, voice_min, chat_left, covered, chat_opacity: 1.0 - covered })
    }

    #[test]
    fn behind_the_chat_the_strip_follows_the_chat_edge_fills_its_corners_and_fades_with_it() {
        radii(20, 20, || {
            assert_eq!(strip(400.0, 464.0, 340.0, 0.25), Some(GapStrip { gutter: (324.0, 16.0), corners: (340.0, 20.0), radius: 20.0, opacity: 0.75 }));
            assert_eq!(strip(300.0, 464.0, 300.0, 0.0), Some(GapStrip { gutter: (284.0, 16.0), corners: (300.0, 20.0), radius: 20.0, opacity: 1.0 }));
            assert_eq!(strip(10.0, 464.0, 10.0, 0.0), Some(GapStrip { gutter: (0.0, 10.0), corners: (10.0, 20.0), radius: 20.0, opacity: 1.0 }));
        });
    }

    #[test]
    fn behind_a_chat_under_an_open_drawer_the_strip_takes_the_chat_opacity() {
        radii(20, 20, || {
            let under_drawer = Column { voice_drawn: 300.0, voice_min: 464.0, chat_left: 300.0, covered: 0.0, chat_opacity: 0.5 };
            assert_eq!(gap_strip(under_drawer).map(|s| s.opacity), Some(0.5));
            let over_chat = Column { voice_drawn: 600.0, voice_min: 464.0, chat_left: 340.0, covered: 0.5, chat_opacity: 0.25 };
            assert_eq!(gap_strip(over_chat).map(|s| s.opacity), Some(1.0), "over the chat it is the gap itself, so it stays solid");
        });
    }

    #[test]
    fn behind_a_chat_that_has_faded_out_there_is_no_strip() {
        radii(20, 20, || {
            assert_eq!(strip(200.0, 400.0, 40.0, 1.0), None);
            assert_eq!(strip(300.0, 300.0 + 1.0, 0.0, 1.0), None);
        });
    }

    #[test]
    fn over_a_covered_chat_the_strip_follows_the_call_edge_and_fills_the_call_corners() {
        radii(20, 20, || {
            assert_eq!(strip(600.0, 464.0, 340.0, 1.0), Some(GapStrip { gutter: (584.0, 16.0), corners: (564.0, 20.0), radius: 20.0, opacity: 1.0 }));
            assert_eq!(strip(464.0, 464.0, 400.0, 0.3), Some(GapStrip { gutter: (448.0, 16.0), corners: (428.0, 20.0), radius: 20.0, opacity: 1.0 }));
            assert_eq!(strip(30.0, 20.0, 0.0, 1.0), Some(GapStrip { gutter: (14.0, 16.0), corners: (0.0, 14.0), radius: 20.0, opacity: 1.0 }));
            assert_eq!(strip(10.0, 0.0, 0.0, 1.0), Some(GapStrip { gutter: (0.0, 10.0), corners: (0.0, 0.0), radius: 20.0, opacity: 1.0 }));
        });
    }

    #[test]
    fn with_the_real_gap_showing_there_is_no_strip() {
        radii(20, 20, || assert_eq!(strip(600.0, 464.0, 600.0, 0.0), None));
    }

    #[test]
    fn the_strip_reaches_the_larger_of_the_card_and_surface_radius() {
        for (lg, surface, want) in [(30, 24, 30.0), (12, 28, 28.0)] {
            let s = radii(lg, surface, || strip(400.0, 464.0, 400.0, 0.0)).expect("a strip behind the chat");
            assert_eq!((s.corners, s.radius), ((400.0, want), want));
            let s = radii(lg, surface, || strip(600.0, 464.0, 400.0, 1.0)).expect("a strip over the chat");
            assert_eq!((s.corners, s.radius), ((584.0 - want, want), want));
        }
    }

    #[test]
    fn the_strip_draws_a_full_height_gutter_and_one_radius_tall_box_at_each_end() {
        let s = GapStrip { gutter: (324.0, 16.0), corners: (340.0, 20.0), radius: 22.0, opacity: 0.5 };
        assert_eq!(pieces(&s), [(Side::Full, (324.0, 16.0)), (Side::Top(22.0), (340.0, 20.0)), (Side::Bottom(22.0), (340.0, 20.0))]);
    }
}
