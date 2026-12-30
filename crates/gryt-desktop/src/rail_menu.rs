use gryt_core::lang::tr;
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

#[derive(Default)]
pub struct Target {
    pub contact: gryt_core::contact_prefs::Stored,
    pub open_join: bool,
    pub owner: bool,
    pub waiting: usize,
}

impl Target {
    pub fn of(st: &Shared) -> Target {
        Target {
            contact: st.contact_prefs.clone(),
            owner: st.cannot_leave(),
            open_join: st.overview.join == gryt_core::server_overview::JoinPolicy::Open,
            waiting: gryt_core::mark_read::waiting_in(&gryt_core::mark_read::Scope::Server, &crate::sidebar_menu::tallies(st)),
        }
    }
}

// The main owner can't leave their own server, so theirs only goes off the sidebar.
pub fn way_out(id: &'static str, icon: Option<(&'static str, f32, f32)>, host: String, owner: bool, close: fn(&Client), cx: &mut Context<Client>) -> AnyElement {
    let ink = if owner { t::TEXT } else { t::DANGER_11 };
    item_in(id, icon, gryt_core::invite_dialog::leave_confirm(!owner).into(), ink, true, close, move |this, _, _| this.shared.lock().expect("ui state").leave_server = Some((host.clone(), !owner)), cx)
}

pub fn menu(view: &Shared, target: &Target, hosts: &[String], cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.rail_menu.clone()?;
    let close: fn(&Client) = Client::close_rail_menu;
    let host = open.host.clone();
    let go = move |this: &mut Client, host: &str| this.go_to_host(host);

    let mut items: Vec<AnyElement> = vec![group_label(&open.name)];
    let h = host.clone();
    items.push(item_in("rail-menu-invite", None, tr("Invite to server").into(), t::TEXT, true, close, move |this, _, cx| {
        go(this, &h);
        this.open_server_settings("invites", cx);
    }, cx));
    if target.open_join {
        let h = host.clone();
        items.push(item_in("rail-menu-open-link", None, tr("Copy invite link").into(), t::TEXT, true, close, move |this, _, cx| this.copy_open_link_at(&h, cx), cx));
    }
    items.push(rule());

    items.push(level_menu(view, host.clone(), np::Scope::Server, None, cx));
    let h = host.clone();
    items.push(check_item("rail-menu-hide-muted", tr("Hide muted channels"), crate::notify_prefs::hide_muted(&host), move |_, on| crate::notify_prefs::set_hide_muted(&h, on), cx));
    let h = host.clone();
    items.push(check_item("rail-menu-suppress", tr("Suppress @everyone and @here"), crate::notify_prefs::suppress_everyone(&host), move |this, on| this.set_suppress_everyone(&h, on), cx));
    if crate::server_theme_ui::has_theme(&host) {
        let h = host.clone();
        items.push(check_item("rail-menu-theme", tr(gryt_core::server_theme::MENU_ITEM), crate::server_theme_ui::wearing(&host), move |_, on| crate::server_theme_ui::choose_from_menu(&h, on), cx));
    }
    let h = host.clone();
    items.push(item_in("rail-menu-read", None, tr("Mark as read").into(), t::TEXT, target.waiting > 0, close, move |this, _, _| this.mark_host_read(&h), cx));
    items.push(rule());
    items.extend(crate::sidebar_menu::contact_menus(&target.contact, &host, cx));
    items.push(rule());

    let h = host.clone();
    items.push(item_in("rail-menu-settings", None, tr("Server settings").into(), t::TEXT, true, close, move |this, _, cx| {
        go(this, &h);
        this.open_server_settings("", cx);
    }, cx));
    if let Some(id) = crate::embedded_server::hosted_at(&host).map(|s| s.id) {
        items.push(item_in("rail-menu-manage", None, tr("Manage server").into(), t::TEXT, true, close, move |this, _, _| {
            crate::user_settings::manage_server(&mut this.shared.lock().expect("ui state"), &id);
        }, cx));
    }
    if crate::guest_claim::can_claim(&host) {
        let h = host.clone();
        items.push(item_in("rail-menu-claim", None, tr("I\u{2019}ve used this server before").into(), t::TEXT, true, close, move |this, _, _| {
            crate::guest_claim::answer(this, &h, gryt_core::guest_claims::Decision::Yes);
        }, cx));
    }
    let h = host.clone();
    items.push(item_in("rail-menu-doctor", None, tr("Doctor").into(), t::TEXT, true, close, move |this, _, _| {
        go(this, &h);
        this.run_doctor();
    }, cx));
    let dups = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).duplicates_of(hosts, &host);
    if !dups.is_empty() {
        let (h, label) = (host.clone(), gryt_core::server_order::merge_label(dups.len()));
        items.push(item_in("rail-menu-merge", None, label.into(), t::TEXT, true, close, move |this, _, _| {
            this.shared.lock().expect("ui state").merge_confirm = Some((h.clone(), dups.clone()));
        }, cx));
    }
    items.push(rule());

    let h = host.clone();
    items.push(way_out("rail-menu-leave", None, h, target.owner, close, cx));
    items.push(rule());
    items.push(item_in("rail-menu-address", None, tr("Copy server address").into(), t::TEXT, true, close, move |this, _, cx| this.copy_server_address(&host, cx), cx));

    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_rail_menu());
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_rail_menu();
        cx.notify();
    };
    Some(
        crate::ui::backdrop("rail-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                crate::ui::edge_padded(
                    open.at + gpui::point(px(2.0), px(2.0)),
                    gpui::Anchor::TopLeft,
                    div()
                        .id("rail-menu")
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
