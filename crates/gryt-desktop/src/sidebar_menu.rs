use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::notification_prefs as np;

use crate::{emoji, icons, theme as t, Client, Shared};

static SUB: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const NOTIFY: u8 = 1;
pub const MESSAGES: u8 = 2;
pub const CALLS: u8 = 3;
pub const ROLES: u8 = 4;
pub const ACCOUNTS: u8 = 5;

pub fn open_sub() {
    SUB.store(NOTIFY, std::sync::atomic::Ordering::Relaxed);
}

pub fn open_slot(slot: u8) {
    SUB.store(slot, std::sync::atomic::Ordering::Relaxed);
}

pub fn close_sub() {
    SUB.store(0, std::sync::atomic::Ordering::Relaxed);
}

static IN_SUB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// Counts every row pointed at, so only the last one's wait closes anything.
static TURN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// The way from a row to its submenu can cross other rows, so it closes only if the pointer hasn't got there in a moment.
fn leave_sub(cx: &mut Context<Client>) {
    use std::sync::atomic::Ordering::Relaxed;
    let turn = TURN.fetch_add(1, Relaxed) + 1;
    if SUB.load(Relaxed) == 0 {
        return;
    }
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
        let _ = this.update(cx, |_, cx| {
            if TURN.load(Relaxed) == turn && !IN_SUB.load(Relaxed) && !crate::accounts_menu::more_open() && SUB.swap(0, Relaxed) != 0 {
                cx.notify();
            }
        });
    })
    .detach();
}

pub fn hover_closes_sub(hovered: bool) -> bool {
    hovered && SUB.swap(0, std::sync::atomic::Ordering::Relaxed) != 0
}

#[derive(Clone, Debug)]
pub struct Open {
    pub at: gpui::Point<gpui::Pixels>,
    pub item_id: String,
    pub channel_id: Option<String>,
    pub folder: bool,
    pub name: String,
}

fn item(
    id: &'static str,
    label: String,
    colour: u32,
    enabled: bool,
    on: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    item_in(id, None, label, colour, enabled, Client::close_row_menu, on, cx)
}

#[allow(clippy::too_many_arguments)]
pub fn item_in(
    id: &'static str,
    icon: Option<(&'static str, f32, f32)>,
    label: String,
    colour: u32,
    enabled: bool,
    close: fn(&Client),
    on: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    item_with_chips(id, icon, label, Vec::new(), colour, enabled, close, on, cx)
}

#[allow(clippy::too_many_arguments)]
pub fn item_with_chips(
    id: &'static str,
    icon: Option<(&'static str, f32, f32)>,
    label: String,
    chips: Vec<AnyElement>,
    colour: u32,
    enabled: bool,
    close: fn(&Client),
    on: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    let row = div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .text_color(rgb(colour))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(icon.map_or(0.0, |i| i.2)))
                .children(icon.map(|(path, size, _)| icons::icon(path, size, colour)))
                .child(crate::ui::lift(label))
                .children(chips),
        );
    if !enabled {
        return row.opacity(0.5).into_any_element();
    }
    row.id(id)
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .on_hover(cx.listener(|_, hovered: &bool, _, cx| {
            if *hovered {
                leave_sub(cx);
            }
        }))
        .on_pick(
            cx.listener(move |this, _, window, cx| {
                on(this, window, cx);
                close(this);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn check_item(id: &'static str, label: &'static str, on: bool, toggle: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(crate::ui::lift(label))
        .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::ACCENT_11)))
        .on_hover(cx.listener(|_, hovered: &bool, _, cx| {
            if *hovered {
                leave_sub(cx);
            }
        }))
        .on_pick(
            cx.listener(move |this, _, _, cx| {
                toggle(this, !on);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn rule() -> AnyElement {
    div().my_1().h(px(1.0)).bg(rgb(t::BORDER)).into_any_element()
}

pub fn group_label(name: &str) -> AnyElement {
    div()
        .px_3()
        .pt(px(6.0))
        .pb_1()
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::MUTED))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(crate::ui::lift(emoji::shortcodes(name).into_owned()))
        .into_any_element()
}

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.row_menu.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_row_menu());
    let may_manage = view.permissions.iter().any(|p| p == "manage_channels");

    let scope = scope_for(view, &open);
    let waiting = gryt_core::mark_read::waiting_in(&scope, &tallies(view));

    let mut items: Vec<AnyElement> = vec![group_label(&open.name)];
    let level_scope = match (&open.channel_id, open.folder) {
        (Some(id), _) => Some(np::Scope::Channel(id.clone())),
        (None, true) => Some(np::Scope::Folder(open.item_id.clone())),
        _ => None,
    };
    if let Some(level_scope) = level_scope {
        items.push(level_menu(view, view.host.clone(), level_scope, None, cx));
    }

    let read_scope = scope.clone();
    items.push(item(
        "row-menu-read",
        tr("Mark as read").into(),
        t::TEXT,
        waiting > 0,
        move |this, _, _| this.mark_read(&read_scope),
        cx,
    ));

    if let Some(channel_id) = open.channel_id.clone() {
        let host = view.host.clone();
        items.push(item(
            "row-menu-mention",
            tr("Copy channel mention").into(),
            t::TEXT,
            true,
            move |this, _, cx| this.copy_channel_mention(&channel_id, &host, cx),
            cx,
        ));
    }

    if may_manage {
        items.push(rule());
        let edit_id = open.item_id.clone();
        items.push(item(
            "row-menu-edit",
            tr("Edit").into(),
            t::TEXT,
            true,
            move |this, window, cx| this.open_sidebar_edit(&edit_id, window, cx),
            cx,
        ));
        if open.folder {
            let folder_id = open.item_id.clone();
            items.push(item(
                "row-menu-in-folder",
                tr("Create channel in this folder").into(),
                t::TEXT,
                true,
                move |this, window, cx| this.create_channel_in_folder(&folder_id, window, cx),
                cx,
            ));
        } else {
            let after = open.item_id.clone();
            items.push(item(
                "row-menu-below",
                tr("Create channel below").into(),
                t::TEXT,
                true,
                move |this, window, cx| this.create_channel_below(&after, window, cx),
                cx,
            ));
        }
        items.push(item(
            "row-menu-folder",
            tr("Add folder").into(),
            t::TEXT,
            true,
            move |this, window, cx| this.open_new_folder(window, cx),
            cx,
        ));
        items.push(rule());
        for (id, label, up) in [("row-menu-up", tr("Move up"), true), ("row-menu-down", tr("Move down"), false)] {
            let moved = open.item_id.clone();
            let can = Client::sidebar_move(view, &open.item_id, up).is_some();
            items.push(item(id, label.into(), t::TEXT, can, move |this, _, _| this.move_sidebar_item(&moved, up), cx));
        }
        items.push(rule());
        let pending = crate::server_confirm::Pending::DeleteItem {
            item_id: open.item_id.clone(),
            channel: open.channel_id.clone().map(|id| (id, open.name.clone())),
        };
        items.push(item(
            "row-menu-delete",
            tr("Delete").into(),
            t::DANGER_11,
            true,
            move |this, window, cx| this.open_server_confirm(pending.clone(), window, cx),
            cx,
        ));
    }

    Some(
        crate::ui::backdrop("row-menu-backdrop")
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_row_menu();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.close_row_menu();
                    cx.notify();
                }),
            )
            .child(crate::ui::edge_padded(
                open.at + gpui::point(px(2.0), px(2.0)),
                gpui::Anchor::TopLeft,
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(176.0))
                    .max_w(px(260.0))
                    .p_2()
                    .rounded(px(t::radius_popup()))
                    .map(crate::ui::glass)
                    .text_color(rgb(t::TEXT))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(items),
            ))
            .into_any_element(),
    )
}

pub fn level_menu(view: &Shared, host: String, scope: np::Scope, icon: Option<&'static str>, cx: &mut Context<Client>) -> AnyElement {
    let open = SUB.load(std::sync::atomic::Ordering::Relaxed) == NOTIFY;
    let rows = if open { level_rows(view, &host, &scope, cx) } else { Vec::new() };
    submenu("row-menu-notify", NOTIFY, icon, tr("Notifications"), rows, cx)
}

pub fn level_rows(view: &Shared, host: &str, scope: &np::Scope, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let p = crate::notify_prefs::prefs().clone();
    let own = p.own_level(host, scope);
    let inherited = match scope {
        np::Scope::Channel(id) => p.inherited(host, Some(&crate::notify_prefs::placement(view, id))),
        _ => p.own_level(host, &np::Scope::Server).unwrap_or_default(),
    };
    let overruled = np::global_overrules(p.global, own.unwrap_or(inherited));
    let mut rows: Vec<AnyElement> = Vec::new();
    for (n, (label, level)) in np::menu_choices(inherited).into_iter().enumerate() {
        let (host, scope) = (host.to_string(), scope.clone());
        rows.push(radio_row(("notify-choice", n), label, own == level, move |_| {
            crate::notify_prefs::prefs().set_level(&host, &scope, level);
            crate::notify_prefs::save();
        }, cx));
    }
    if overruled {
        rows.push(rule());
        rows.push(group_label(np::menu_overruled(p.global)));
    }
    rows
}

pub fn contact_menus(stored: &gryt_core::contact_prefs::Stored, host: &str, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::contact_prefs::{self as cp, Kind};
    let open = SUB.load(std::sync::atomic::Ordering::Relaxed);
    [(Kind::Messages, MESSAGES, "contact-messages"), (Kind::Calls, CALLS, "contact-calls")]
        .into_iter()
        .map(|(kind, slot, id)| {
            let own = stored.servers.get(host).and_then(|o| if kind == Kind::Messages { o.messages } else { o.calls });
            let mut rows = Vec::new();
            if open == slot {
                for (n, (label, rule)) in cp::menu_choices(stored, kind).into_iter().enumerate() {
                    let h = host.to_string();
                    rows.push(radio_row((id, n), label, own == rule, move |this| this.set_contact_override(&h, kind, rule), cx));
                }
            }
            submenu(id, slot, None, cp::title(kind), rows, cx)
        })
        .collect()
}

pub fn radio_row(id: impl Into<gpui::ElementId>, label: String, checked: bool, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(crate::ui::lift(label))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::ACCENT_11)))
        .on_pick(
            cx.listener(move |this, _, _, cx| {
                on(this);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn submenu(id: &'static str, slot: u8, icon: Option<&'static str>, label: &'static str, rows: Vec<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    submenu_with(id, slot, icon.map(|i| (i, 16.0, 8.0)), label, |d| d.top_0().min_w(px(176.0)), rows, cx)
}

// `place` says where the popup starts and how wide it is.
pub fn submenu_with(id: &'static str, slot: u8, icon: Option<(&'static str, f32, f32)>, label: &'static str, place: impl FnOnce(gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div>, rows: Vec<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    use std::sync::atomic::Ordering;
    let open = SUB.load(Ordering::Relaxed) == slot;
    let trigger = div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .cursor_pointer()
        .when(open, |d| d.bg(rgb(t::SURFACE_RAISED)))
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(icon.map_or(0.0, |i| i.2)))
                .children(icon.map(|(i, size, _)| icons::icon(i, size, t::TEXT)))
                .child(crate::ui::lift(label)),
        )
        .child(icons::icon(icons::CARET_RIGHT_BOLD, 12.0, t::MUTED))
        .on_hover(cx.listener(move |_, hovered: &bool, _, cx| {
            if *hovered {
                TURN.fetch_add(1, Ordering::Relaxed);
            }
            if *hovered && SUB.swap(slot, Ordering::Relaxed) != slot {
                IN_SUB.store(false, Ordering::Relaxed);
                cx.notify();
            }
        }));
    let mut wrap = div().relative().child(trigger);
    if open {
        let popup = div()
            .id((id, 1usize))
            .on_hover(|over, _, _| IN_SUB.store(*over, Ordering::Relaxed))
            .absolute()
            .left_full()
            .ml(px(2.0))
            .flex()
            .flex_col()
            .map(place)
            .p_2()
            .rounded(px(t::radius_popup()))
            .map(crate::ui::glass)
            .text_color(rgb(t::TEXT))
            .children(rows);
        wrap = wrap.child(gpui::deferred(popup));
    }
    wrap.into_any_element()
}

pub fn scope_for(view: &Shared, open: &Open) -> gryt_core::mark_read::Scope {
    if !open.folder {
        return gryt_core::mark_read::Scope::Conversation {
            id: open
                .channel_id
                .clone()
                .unwrap_or_else(|| open.item_id.clone()),
        };
    }
    let rows = gryt_core::sidebar::flatten(&view.sidebar, &[], false);
    gryt_core::mark_read::Scope::Folder {
        channel_ids: gryt_core::sidebar::folder_children(&rows, &open.item_id)
            .into_iter()
            .filter(|i| i.kind == gryt_core::sidebar::Kind::Channel)
            .map(|i| i.channel_id.unwrap_or(i.id))
            .collect(),
    }
}

pub fn tallies(view: &Shared) -> gryt_core::mark_read::Tallies {
    gryt_core::mark_read::Tallies {
        unread: view.unread.clone(),
        mentions: view.mentions.clone(),
        ..Default::default()
    }
}
