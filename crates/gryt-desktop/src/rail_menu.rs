//! The right-click menu on a server in the rail, from `sidebar.tsx`. Base UI's
//! context menu opens 2px off the pointer and stays 8px inside the window.
//!
//! "I've used this server before" shows only signed in, as in Gryt. Settings, invites and
//! Doctor switch to the server first.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Pixels, Point};
use crate::theme::{rgb};
use gryt_core::notification_prefs as np;

use crate::sidebar_menu::{check_item, group_label, item_in, level_menu, rule};
use crate::{theme as t, Client, Shared};

#[derive(Clone, Debug)]
pub struct Open {
    pub host: String,
    pub name: String,
    pub at: Point<Pixels>,
}

/// `contact` is that server's own contact answers, read off its state by the caller.
pub fn menu(view: &Shared, contact: &gryt_core::contact_prefs::Stored, hosts: &[String], cx: &mut Context<Client>) -> Option<AnyElement> {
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

    items.push(level_menu(view, host.clone(), np::Scope::Server, None, cx));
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
    items.extend(crate::sidebar_menu::contact_menus(contact, &host, cx));
    items.push(rule());

    let h = host.clone();
    items.push(item_in("rail-menu-settings", None, "Server settings".into(), t::TEXT, true, close, move |this, _, _| {
        go(this, &h);
        this.open_server_settings("");
    }, cx));
    if crate::guest_claim::can_claim(&host) {
        let h = host.clone();
        items.push(item_in("rail-menu-claim", None, "I\u{2019}ve used this server before".into(), t::TEXT, true, close, move |this, _, _| {
            crate::guest_claim::answer(this, &h, gryt_core::guest_claims::Decision::Yes);
        }, cx));
    }
    let h = host.clone();
    items.push(item_in("rail-menu-doctor", None, "Doctor".into(), t::TEXT, true, close, move |this, _, _| {
        go(this, &h);
        this.run_doctor();
    }, cx));
    // Offered, never done for you: a merge deletes a rail entry.
    let dups = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).duplicates_of(hosts, &host);
    if !dups.is_empty() {
        let (h, label) = (host.clone(), gryt_core::server_order::merge_label(dups.len()));
        items.push(item_in("rail-menu-merge", None, label.into(), t::TEXT, true, close, move |this, _, _| {
            this.shared.lock().expect("ui state").merge_confirm = Some((h.clone(), dups.clone()));
        }, cx));
    }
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

/// The Merge confirmation: Gryt's ConfirmDialog with a primary "Keep {host}".
pub fn merge_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::server_order as so;
    let (keep, others) = view.merge_confirm.clone()?;
    let k = keep.clone();
    let on_confirm = cx.listener(move |this, _, _, cx| {
        this.shared.lock().expect("ui state").merge_confirm = None;
        this.merge_duplicates(&k);
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").merge_confirm = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("merge-confirm", so::merge_title(&keep), so::keep_label(&keep), Box::new(on_confirm), Box::new(on_cancel));
    c.tone = crate::ui::Tone::Primary;
    c.description = Some(div().child(so::merge_description(&keep, &others)).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}
