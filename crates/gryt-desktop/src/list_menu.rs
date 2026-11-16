//! `ChannelList`'s own right-click, on the list rather than on a row: how loud
//! the server is for everyone, and for `manage_channels` the palette too.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Pixels, Point};
use crate::theme::{rgb};
use gryt_core::notification_prefs as np;

use crate::sidebar_menu::{check_item, group_label, item_in, level_menu, rule};
use crate::{theme as t, Client, Shared};

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let at: Point<Pixels> = view.list_menu?;
    let close: fn(&Client) = Client::close_list_menu;
    let host = view.host.clone();
    let may_manage = view.permissions.iter().any(|p| p == "manage_channels");

    let mut items: Vec<AnyElement> = vec![group_label("This server")];
    items.push(level_menu(view, host.clone(), np::Scope::Server, None, cx));
    let h = host.clone();
    items.push(check_item("list-menu-hide-muted", "Hide muted channels", crate::notify_prefs::hide_muted(&host), move |_, on| crate::notify_prefs::set_hide_muted(&h, on), cx));
    let h = host.clone();
    items.push(check_item("list-menu-suppress", "Suppress @everyone and @here", crate::notify_prefs::suppress_everyone(&host), move |this, on| this.set_suppress_everyone(&h, on), cx));
    items.push(rule());
    items.extend(crate::sidebar_menu::contact_menus(&view.contact_prefs, &host, cx));
    if may_manage {
        items.push(rule());
        items.push(item_in("list-menu-channel", None, "Add channel".into(), t::TEXT, true, close, |this, window, cx| this.open_create_channel(gryt_core::channel_kind::Kind::Chat, None, window, cx), cx));
        items.push(item_in("list-menu-folder", None, "Add folder".into(), t::TEXT, true, close, |this, window, cx| this.open_new_folder(window, cx), cx));
        items.push(rule());
        items.push(item_in("list-menu-separator", None, "Add separator".into(), t::TEXT, true, close, |this, _, _| this.add_from_palette("separator"), cx));
        items.push(item_in("list-menu-spacer", None, "Add spacer".into(), t::TEXT, true, close, |this, _, _| this.add_from_palette("spacer"), cx));
    }

    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_list_menu();
        cx.notify();
    };
    Some(
        div()
            .id("list-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                gpui::anchored()
                    .position(at + gpui::point(px(2.0), px(2.0)))
                    .snap_to_window_with_margin(px(8.0))
                    .child(
                        div()
                            .id("list-menu")
                            .flex()
                            .flex_col()
                            .min_w(px(176.0))
                            .p_2()
                            .rounded(px(t::radius_popup()))
                            .bg(rgb(t::SURFACE))
                            .border_1()
                            .border_color(rgb(t::BORDER))
                            .text_color(rgb(t::TEXT))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(items),
                    ),
            )
            .into_any_element(),
    )
}
