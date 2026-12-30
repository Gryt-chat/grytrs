use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;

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
                    .child(icons::icon(glyph, 18.0, t::ON_ACCENT)),
            )
            .child(crate::ui::lift(label.to_string()))
            .on_pick(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.shared.lock().expect("ui state").plus_menu = false;
                on(this, window, cx);
                cx.notify();
            }))
    };
    let attach = item("plus-attach", icons::FILE_PLUS_FILL, tr("Attach files"), |this, _, cx| this.choose_attachments(this.composer.clone(), cx), cx);
    let poll = item("plus-poll", icons::CHART_BAR_FILL, tr("Poll"), |this, window, cx| this.open_poll(window, cx), cx);
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.shared.lock().expect("ui state").plus_menu = false);
    let dismiss = |this: &mut Client, e: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        // The plus button toggles the menu itself; shutting it here too would reopen it.
        if crate::probe::bounds(TRIGGER).is_some_and(|b| b.contains(&e.position)) {
            return;
        }
        this.shared.lock().expect("ui state").plus_menu = false;
        cx.notify();
    };
    Some(
        crate::ui::backdrop("plus-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(gpui::anchored().position(gpui::point(anchor.left(), anchor.top() - px(8.0))).anchor(gpui::Anchor::BottomLeft).child(
                div()
                    .id("plus-menu")
                    .occlude()
                    .child(crate::ui::popup_mark())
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
