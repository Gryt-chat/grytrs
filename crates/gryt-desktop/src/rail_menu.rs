//! The right-click menu on a server in the rail, from `sidebar.tsx`. Base UI's
//! context menu opens 2px off the pointer and stays 8px inside the window.
//!
//! Missing, because the port can't back them yet: the contact privacy
//! submenus, "I've used this
//! server before" and Merge. Settings, invites and Doctor act on the server on
//! screen, so for another server they switch to it first.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton, Pixels, Point};
use gryt_core::notification_prefs as np;

use crate::sidebar_menu::{group_label, item_in, level_menu, rule};
use crate::{icons, theme as t, Client, Shared};

#[derive(Clone, Debug)]
pub struct Open {
    pub host: String,
    pub name: String,
    pub at: Point<Pixels>,
}

/// A `CheckboxItem`: pressing it leaves the menu open.
fn check_item(id: &'static str, label: &'static str, on: bool, toggle: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::RADIUS_MD))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(crate::ui::lift(label))
        .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::ACCENT_11)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                toggle(this, !on);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.rail_menu.clone()?;
    let close: fn(&Client) = Client::close_rail_menu;
    let here = open.host == view.host;
    let host = open.host.clone();
    let go = move |this: &mut Client, host: &str| this.go_to_host(host);

    let mut items: Vec<AnyElement> = vec![group_label(&open.name)];
    let h = host.clone();
    items.push(item_in("rail-menu-invite", None, "Invite to server".into(), t::TEXT, true, close, move |this, _, _| {
        go(this, &h);
        this.open_server_settings("invites");
    }, cx));
    if here && view.overview.join == gryt_core::server_overview::JoinPolicy::Open {
        items.push(item_in("rail-menu-open-link", None, "Copy invite link".into(), t::TEXT, true, close, |this, _, cx| this.copy_open_link(cx), cx));
    }
    items.push(rule());

    items.push(level_menu(view, host.clone(), np::Scope::Server, None, close, cx));
    let h = host.clone();
    items.push(check_item("rail-menu-hide-muted", "Hide muted channels", crate::notify_prefs::hide_muted(&host), move |_, on| crate::notify_prefs::set_hide_muted(&h, on), cx));
    let h = host.clone();
    items.push(check_item("rail-menu-suppress", "Suppress @everyone and @here", crate::notify_prefs::suppress_everyone(&host), move |this, on| this.set_suppress_everyone(&h, on), cx));
    // The port counts unread for the server on screen only.
    let waiting = if here {
        gryt_core::mark_read::waiting_in(&gryt_core::mark_read::Scope::Server, &crate::sidebar_menu::tallies(view))
    } else {
        0
    };
    items.push(item_in("rail-menu-read", None, "Mark as read".into(), t::TEXT, waiting > 0, close, |this, _, _| this.mark_read(&gryt_core::mark_read::Scope::Server), cx));
    items.push(rule());

    let h = host.clone();
    items.push(item_in("rail-menu-settings", None, "Server settings".into(), t::TEXT, true, close, move |this, _, _| {
        go(this, &h);
        this.open_server_settings("");
    }, cx));
    let h = host.clone();
    items.push(item_in("rail-menu-doctor", None, "Doctor".into(), t::TEXT, true, close, move |this, _, _| {
        go(this, &h);
        this.run_doctor();
    }, cx));
    items.push(rule());

    let h = host.clone();
    items.push(item_in("rail-menu-remove", None, "Remove from sidebar".into(), t::TEXT, true, close, move |this, _, _| {
        this.shared.lock().expect("ui state").leave_server = Some((h.clone(), false));
    }, cx));
    let h = host.clone();
    items.push(item_in("rail-menu-leave", None, "Leave server".into(), t::DANGER, true, close, move |this, _, _| {
        this.shared.lock().expect("ui state").leave_server = Some((h.clone(), true));
    }, cx));
    items.push(rule());
    items.push(item_in("rail-menu-address", None, "Copy server address".into(), t::TEXT, true, close, move |this, _, cx| this.copy_server_address(&host, cx), cx));

    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_rail_menu();
        cx.notify();
    };
    Some(
        div()
            .id("rail-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                gpui::anchored()
                    .position(open.at + gpui::point(px(2.0), px(2.0)))
                    .snap_to_window_with_margin(px(8.0))
                    .child(
                        div()
                            .id("rail-menu")
                            .flex()
                            .flex_col()
                            .min_w(px(176.0))
                            .p_2()
                            .rounded(px(t::RADIUS_POPUP))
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
