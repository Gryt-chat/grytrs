use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::notification_prefs as np;

use crate::sidebar_menu::{item_in, item_with_chips, level_menu, rule};
use crate::server_settings::{danger_chip, warning_chip};
use crate::{icons, theme as t, Client, Shared};

pub const TRIGGER: &str = "server-menu-trigger";

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.server_menu {
        return None;
    }
    let anchor = crate::probe::bounds(TRIGGER)?;
    let close: fn(&Client) = Client::close_server_menu;
    let can_manage = view.role == "owner" || view.role == "admin";
    let may_channels = view.permissions.iter().any(|p| p == "manage_channels");
    let host = view.host.clone();
    let manage = crate::embedded_server::hosted_at(&host).map(|s| s.id);

    let mut items: Vec<AnyElement> = Vec::new();
    if can_manage {
        items.push(item_in("server-menu-invites", Some((icons::USER_PLUS_FILL, 16.0, 8.0)), "Invite people".into(), t::TEXT, true, close, |this, _, cx| this.open_server_settings("invites", cx), cx));
    }
    if view.overview.join == gryt_core::server_overview::JoinPolicy::Open {
        items.push(item_in("server-menu-open-link", Some((icons::LINK_SIMPLE_BOLD, 16.0, 8.0)), "Copy invite link".into(), t::TEXT, true, close, |this, _, cx| this.copy_open_link(cx), cx));
    }
    if !host.is_empty() {
        let address = host.clone();
        items.push(item_in("server-menu-address", Some((icons::COPY_SIMPLE_BOLD, 16.0, 8.0)), "Copy server address".into(), t::TEXT, true, close, move |this, _, cx| this.copy_server_address(&address, cx), cx));
        items.push(rule());
        items.push(level_menu(view, view.host.clone(), np::Scope::Server, Some(icons::BELL_FILL), cx));
        let waiting = gryt_core::mark_read::waiting_in(&gryt_core::mark_read::Scope::Server, &crate::sidebar_menu::tallies(view));
        items.push(item_in("server-menu-read", Some((icons::CHECKS_BOLD, 16.0, 8.0)), "Mark as read".into(), t::TEXT, waiting > 0, close, |this, _, _| this.mark_read(&gryt_core::mark_read::Scope::Server), cx));
        if view.discord_live {
            items.push(item_in("server-menu-discord", Some((icons::DISCORD_LOGO, 16.0, 8.0)), gryt_core::discord_bridge::LINK_MENU.into(), t::TEXT, true, close, |this, _, cx| this.open_discord_link(cx), cx));
        }
    }

    if may_channels || can_manage || manage.is_some() {
        items.push(rule());
    }
    if may_channels {
        items.push(item_in("server-menu-channel", Some((icons::HASH_BOLD, 16.0, 8.0)), "Create channel".into(), t::TEXT, true, close, |this, window, cx| this.open_create_channel(gryt_core::channel_kind::Kind::Chat, None, window, cx), cx));
        items.push(item_in("server-menu-folder", Some((icons::FOLDER_FILL, 16.0, 8.0)), "Create folder".into(), t::TEXT, true, close, |this, window, cx| this.open_new_folder(window, cx), cx));
    }
    if can_manage {
        let update = view.version_status.as_ref().is_some_and(|v| v.server.update_available || v.sfu.as_ref().is_some_and(|c| c.update_available) || v.worker.as_ref().is_some_and(|c| c.update_available));
        let waiting_bots = view.bots.iter().flatten().filter(|b| gryt_core::bots::is_waiting(gryt_core::bots::Status::parse(&b.status), &b.more)).count();
        let waiting = view.reports.len() + view.user_reports.len() + waiting_bots;
        let chips = update.then(|| warning_chip("!".into()).into_any_element()).into_iter().chain((waiting > 0).then(|| danger_chip(waiting.to_string()).into_any_element())).collect();
        items.push(item_with_chips("server-menu-settings", Some((icons::GEAR_SIX_FILL, 16.0, 8.0)), "Server settings".into(), chips, t::TEXT, true, close, |this, _, cx| this.open_server_settings("", cx), cx));
    }
    if let Some(id) = manage.filter(|_| !can_manage) {
        items.push(item_in("server-menu-manage", Some((icons::HARD_DRIVES_FILL, 16.0, 8.0)), "Manage server".into(), t::TEXT, true, close, move |this, _, _| crate::user_settings::manage_server(&mut this.shared.lock().expect("ui state"), &id), cx));
    }

    items.push(rule());
    if !host.is_empty() {
        items.push(item_in("server-menu-plugins", Some((icons::PUZZLE_PIECE_FILL, 16.0, 8.0)), "Plugins".into(), t::TEXT, true, close, |this, _, _| this.shared.lock().expect("ui state").plugins_open = true, cx));
    }
    let (remove_host, leave_host) = (host.clone(), host);
    items.push(item_in("server-menu-remove", Some((icons::MINUS_CIRCLE_FILL, 16.0, 8.0)), "Remove from sidebar".into(), t::TEXT, true, close, move |this, _, _| this.shared.lock().expect("ui state").leave_server = Some((remove_host.clone(), false)), cx));
    items.push(item_in("server-menu-leave", Some((icons::DOOR_OPEN_BOLD, 16.0, 8.0)), "Leave server".into(), t::DANGER, true, close, move |this, _, _| this.shared.lock().expect("ui state").leave_server = Some((leave_host.clone(), true)), cx));

    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_server_menu());
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_server_menu();
        cx.notify();
    };
    Some(
        crate::ui::backdrop("server-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                crate::ui::edge_padded(
                    gpui::point(anchor.center().x, anchor.bottom() + px(8.0)),
                    gpui::Anchor::TopCenter,
                    div()
                        .id("server-menu")
                        .child(crate::ui::popup_mark())
                        .flex()
                        .flex_col()
                        .flex_none()
                        .min_w(px(176.0))
                        .p_2()
                        .rounded(px(t::radius_popup()))
                        .map(|d| t::glass_bg(d, "menu", t::SURFACE))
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
