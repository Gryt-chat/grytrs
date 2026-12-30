use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Pixels, Point};
use crate::theme::{rgb};

use crate::sidebar_menu::{item_in, rule};
use crate::{theme as t, Client, Shared};

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let at: Point<Pixels> = view.list_menu?;
    let close: fn(&Client) = Client::close_list_menu;
    // Server-wide settings live on the server icon's menu; this one only adds to the list.
    if !view.permissions.iter().any(|p| p == "manage_channels") {
        return None;
    }
    let items: Vec<AnyElement> = vec![
        item_in("list-menu-channel", None, tr("Add channel").into(), t::TEXT, true, close, |this, window, cx| this.open_create_channel(gryt_core::channel_kind::Kind::Chat, None, window, cx), cx),
        item_in("list-menu-folder", None, tr("Add folder").into(), t::TEXT, true, close, |this, window, cx| this.open_new_folder(window, cx), cx),
        rule(),
        item_in("list-menu-separator", None, tr("Add separator").into(), t::TEXT, true, close, |this, _, _| this.add_from_palette("separator"), cx),
        item_in("list-menu-spacer", None, tr("Add spacer").into(), t::TEXT, true, close, |this, _, _| this.add_from_palette("spacer"), cx),
    ];

    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_list_menu());
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_list_menu();
        cx.notify();
    };
    Some(
        crate::ui::backdrop("list-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                crate::ui::edge_padded(
                    at + gpui::point(px(2.0), px(2.0)),
                    gpui::Anchor::TopLeft,
                    div()
                        .id("list-menu")
                        .child(crate::ui::popup_mark())
                        .flex()
                        .flex_col()
                        .min_w(px(176.0))
                        .p_2()
                        .rounded(px(t::radius_popup()))
                        .map(crate::ui::glass)
                        .text_color(rgb(t::TEXT))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(items),
                ),
            )
            .into_any_element(),
    )
}
