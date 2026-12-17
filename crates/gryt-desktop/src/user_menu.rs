use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::server_confirm as sc;
use gryt_core::session::Command;
use gryt_core::user_menu::{self as um, Item};

use crate::{icons, theme as t, Client, Shared};

#[derive(Clone)]
pub struct Open {
    pub at: gpui::Point<gpui::Pixels>,
    pub server_user_id: String,
    pub nickname: String,
    pub role: String,
    pub popout: Option<(String, String)>,
}

pub fn open_from_tile(this: &Client, at: gpui::Point<gpui::Pixels>, id: &str, nickname: &str, popout: Option<(String, String)>) {
    let mut st = this.shared.lock().expect("ui state");
    let role = st.members.iter().find(|m| m.id == id).map(|m| m.role.clone()).unwrap_or_default();
    st.row_menu = None;
    st.user_menu = Some(Open { at, server_user_id: id.to_string(), nickname: nickname.to_string(), role, popout });
}

fn icon_for(item: Item) -> Option<&'static str> {
    match item {
        Item::Message => Some(icons::CHAT_TEARDROP_TEXT_FILL),
        Item::Friend(..) => Some(icons::USER_PLUS_FILL),
        Item::Mention => Some(icons::AT_BOLD),
        Item::CopyId => Some(icons::COPY_FILL),
        Item::Block | Item::Unblock => Some(icons::PROHIBIT_FILL),
        Item::Report => Some(icons::FLAG_FILL),
        Item::EditProfile => None,
    }
}

fn row(ix: usize, item: Item, open: &Open, host: &str, cx: &mut Context<Client>) -> AnyElement {
    let colour = if item.danger() { t::DANGER } else { t::TEXT };
    let (id, name, host) = (open.server_user_id.clone(), open.nickname.clone(), host.to_string());
    div()
        .id(("user-menu", ix))
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(colour))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .children(icon_for(item).map(|i| icons::icon(i, 14.0, colour)))
        .child(item.label())
        .on_hover(cx.listener(|_, h: &bool, _, cx| if crate::sidebar_menu::hover_closes_sub(*h) { cx.notify() }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.close_row_menu();
                match item {
                    Item::EditProfile => this.open_user_settings("profile"),
                    Item::Message => this.message_person(&host, &id),
                    Item::Friend(action, _) => this.friend_action(&host, action, &id),
                    Item::Mention => this.mention(&name, window, cx),
                    Item::CopyId => this.copy_user_id(&id, cx),
                    Item::Block => this.block(&id, true),
                    Item::Unblock => this.block(&id, false),
                    Item::Report => this.open_report_user(
                        gryt_core::report_user::Target { server_user_id: id.clone(), nickname: name.clone() },
                        window,
                        cx,
                    ),
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

fn mod_row(ix: usize, item: sc::Item, open: &Open, cx: &mut Context<Client>) -> AnyElement {
    let colour = if item.danger() { t::DANGER } else { t::TEXT };
    let (id, name) = (open.server_user_id.clone(), open.nickname.clone());
    div()
        .id(("user-menu-mod", ix))
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(colour))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(item.label())
        .on_hover(cx.listener(|_, h: &bool, _, cx| if crate::sidebar_menu::hover_closes_sub(*h) { cx.notify() }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.close_row_menu();
                run(this, item, id.clone(), name.clone(), window, cx);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn run(this: &Client, item: sc::Item, id: String, name: String, window: &mut gpui::Window, cx: &mut Context<Client>) {
    use crate::server_confirm::Pending;
    match item {
        sc::Item::Disconnect => this.open_server_confirm(Pending::Disconnect { id, name }, window, cx),
        sc::Item::Kick => this.open_server_confirm(Pending::Kick { id, name, roles: false }, window, cx),
        sc::Item::Ban => this.open_server_confirm(
            Pending::Ban { id, name, duration: sc::DEFAULT_DURATION, delete_content: true, choosing: false, roles: false },
            window,
            cx,
        ),
        sc::Item::Mute { muted } => {
            let _ = this.commands.send(Command::ServerMute { target_server_user_id: id, muted: !muted });
        }
        sc::Item::Deafen { deafened } => {
            let _ = this.commands.send(Command::ServerDeafen { target_server_user_id: id, deafened: !deafened });
        }
    }
}

pub struct Moderation {
    pub disconnect: Option<sc::Item>,
    pub voice: Vec<sc::Item>,
    pub removal: Vec<sc::Item>,
    pub giveable: Vec<gryt_core::member_facts::RoleSummary>,
    pub theirs: Vec<String>,
    pub over: bool,
    pub in_voice: bool,
}

pub fn moderation_of(view: &Shared, id: &str, role: &str, is_self: bool) -> Moderation {
    let roles: Vec<gryt_core::member_facts::RoleSummary> =
        view.roles.iter().map(|r| gryt_core::member_facts::RoleSummary { id: r.id.clone(), name: r.name.clone(), rank: r.rank }).collect();
    let theirs = view.member_roles.get(id).cloned().unwrap_or_else(|| if role.is_empty() { Vec::new() } else { vec![role.to_string()] });
    let client = view.clients.iter().find(|c| c.server_user_id == id);
    let in_voice = client.is_some_and(|c| c.has_joined_channel);
    let my_role = (!view.role.is_empty()).then_some(view.role.as_str());
    let (disconnect, voice, removal) = sc::items(&sc::Input {
        is_self,
        in_voice,
        server_muted: client.is_some_and(|c| c.is_server_muted),
        server_deafened: client.is_some_and(|c| c.is_server_deafened),
        permissions: &view.permissions,
        roles: &roles,
        my_role,
        their_roles: &theirs,
    });
    let over = !is_self && gryt_core::server_roles::outranked(&roles, my_role, &theirs);
    let can_assign = over && view.permissions.iter().any(|p| p == "manage_roles");
    let giveable = if can_assign { gryt_core::server_roles::assignable(&roles, my_role) } else { Vec::new() };
    Moderation { disconnect, voice, removal, giveable, theirs, over, in_voice }
}

fn moderation(view: &Shared, open: &Open, is_self: bool, mut popup: gpui::Div, cx: &mut Context<Client>) -> gpui::Div {
    let Moderation { disconnect, voice, removal, giveable, theirs, .. } = moderation_of(view, &open.server_user_id, &open.role, is_self);
    let rule = || div().my_1().h(px(1.0)).bg(rgb(t::BORDER));
    if let Some(item) = disconnect {
        popup = popup.child(rule()).child(mod_row(0, item, open, cx));
    }
    if voice.is_empty() && removal.is_empty() && giveable.is_empty() {
        return popup;
    }
    popup = popup.child(rule());
    for (ix, item) in voice.into_iter().enumerate() {
        popup = popup.child(mod_row(1 + ix, item, open, cx));
    }
    if !giveable.is_empty() {
        let rows = giveable.into_iter().enumerate().map(|(ix, r)| role_row(ix, theirs.contains(&r.id), r, open, cx)).collect();
        popup = popup.child(crate::sidebar_menu::submenu("user-menu-roles", crate::sidebar_menu::ROLES, None, "Roles", rows, cx));
    }
    popup = popup.child(rule());
    for (ix, item) in removal.into_iter().enumerate() {
        popup = popup.child(mod_row(3 + ix, item, open, cx));
    }
    popup
}

fn role_row(ix: usize, holds: bool, r: gryt_core::member_facts::RoleSummary, open: &Open, cx: &mut Context<Client>) -> AnyElement {
    let id = open.server_user_id.clone();
    div()
        .id(("user-menu-role", ix))
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .text_size(px(t::TEXT_SM))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .child(div().w(px(14.0)).flex_none().children(holds.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::TEXT))))
        .child(r.name.clone())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.close_row_menu();
                this.member_role(!holds, &id, &r.id);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.user_menu.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_row_menu());
    let is_self = open.server_user_id == view.me;
    let has = |p: &str| view.permissions.iter().any(|x| x == p);
    let items = um::items(&um::Input {
        is_self,
        can_message: has("send_direct_messages"),
        friend: crate::friend_button::state_of(&view.host, &open.server_user_id),
        blocked: gryt_core::report_user::is_blocked(&view.blocked, &open.server_user_id),
        can_report: has("report_messages"),
    });
    let role_name = view.roles.iter().find(|r| r.id == open.role).map(|r| r.name.clone()).filter(|_| !is_self && !open.role.is_empty());
    let label = div()
        .px_3()
        .pt(px(6.0))
        .pb_1()
        .text_size(px(t::TEXT_XS))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::MUTED))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(crate::emoji::shortcodes(&open.nickname).into_owned());
    let mut popup = div()
        .flex()
        .flex_col()
        .min_w(px(if is_self { 180.0 } else { 220.0 }))
        .max_w(px(260.0))
        .p_2()
        .rounded(px(t::radius_popup()))
        .map(|d| t::glass_bg(d, "menu", t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .shadow_lg()
        .text_color(rgb(t::TEXT))
        .child(label)
        .children(role_name.map(|n| div().px_3().pb_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(n)));
    if is_self {
        popup = popup.child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER)));
    }
    let host = view.host.clone();
    for (ix, item) in items.into_iter().enumerate() {
        popup = popup.child(row(ix, item, &open, &host, cx));
    }
    if !is_self {
        let volume = crate::prefs::user_volume(&open.server_user_id);
        let who = open.server_user_id.clone();
        popup = popup.child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER))).child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .px_2()
                .py_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(um::VOLUME))
                        .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(format!("{volume}%"))),
                )
                .child(crate::display::slider("user-volume", volume, 0, 200, 1, move |this, v| this.set_user_volume(&who, Some(v)), cx)),
        );
        if volume != 100 {
            let who = open.server_user_id.clone();
            popup = popup.child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER))).child(
                div()
                    .id("user-menu-reset-volume")
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_md()))
                    .text_size(px(t::TEXT_SM))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .child(um::RESET_VOLUME)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.set_user_volume(&who, None);
                            cx.notify();
                        }),
                    ),
            );
        }
    }
    if let Some((item, title)) = open.popout.clone() {
        popup = popup.child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER))).child(
            div()
                .id("user-menu-popout")
                .px_3()
                .py_2()
                .rounded(px(t::radius_md()))
                .text_size(px(t::TEXT_SM))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                .child("Pop out video")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.close_row_menu();
                        crate::video_popout::open(item.clone(), title.clone(), cx);
                        cx.notify();
                    }),
                ),
        );
    }
    popup = moderation(view, &open, is_self, popup, cx);
    let popup = gpui::anchored().position(gpui::point(open.at.x + px(2.0), open.at.y + px(2.0))).child(popup.child(crate::ui::popup_mark()));
    Some(
        crate::ui::backdrop("user-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.close_row_menu(); cx.notify(); }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| { this.close_row_menu(); cx.notify(); }))
            .child(popup)
            .into_any_element(),
    )
}
