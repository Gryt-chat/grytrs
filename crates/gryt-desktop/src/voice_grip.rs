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
    let gutter = crate::voice_view::GUTTER_WIDTH;
    let shown = crate::panel_motion::grip_band();
    let band = (shown > 0.0 && !crate::ui::over_picture()).then(|| {
        gpui::deferred(div().absolute().top_0().bottom_0().left(px(-gutter)).w(px(gutter)).bg(rgb(t::BG)).opacity(shown))
    });
    div()
        .relative()
        .w(px(0.0))
        .flex_none()
        .children(band)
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
