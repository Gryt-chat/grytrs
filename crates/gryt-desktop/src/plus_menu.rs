//! `ChatEditor`'s + menu: Attach files and Poll, above the button and lined up with its left
//! edge (`side="top" align="start" sideOffset={8}`), in `.chat-editor-plus-menu`'s sizes.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::theme::rgb;
use crate::{icons, theme as t, Client, Shared};

pub const TRIGGER: &str = "composer-plus";

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.plus_menu {
        return None;
    }
    let anchor = crate::probe::bounds(TRIGGER)?;
    let item = |id: &'static str, glyph: &'static str, label: &'static str, on: fn(&mut Client, &mut gpui::Window, &mut Context<Client>), cx: &mut Context<Client>| {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(14.0))
            .h(px(50.0))
            .px(px(12.0))
            .rounded(px(12.0))
            .text_size(px(15.0))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(34.0))
                    .rounded_full()
                    .bg(rgb(t::ACCENT_9))
                    // `--gryt-accent-contrast`'s fallback.
                    .child(icons::icon(glyph, 18.0, 0x14161d)),
            )
            .child(crate::ui::lift(label.to_string()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.shared.lock().expect("ui state").plus_menu = false;
                on(this, window, cx);
                cx.notify();
            }))
    };
    let attach = item("plus-attach", icons::FILE_PLUS_FILL, "Attach files", |this, _, cx| this.choose_attachments(cx), cx);
    let poll = item("plus-poll", icons::CHART_BAR_FILL, "Poll", |this, window, cx| this.open_poll(window, cx), cx);
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.shared.lock().expect("ui state").plus_menu = false;
        cx.notify();
    };
    Some(
        div()
            .id("plus-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(gpui::anchored().position(gpui::point(anchor.left(), anchor.top() - px(8.0))).anchor(gpui::Anchor::BottomLeft).child(
                div()
                    .id("plus-menu")
                    .flex()
                    .flex_col()
                    .min_w(px(260.0))
                    .p(px(6.0))
                    .rounded(px(18.0))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(attach)
                    .child(poll),
            ))
            .into_any_element(),
    )
}
