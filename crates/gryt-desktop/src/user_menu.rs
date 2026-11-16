//! `UserContextMenu.tsx`, on a member row's right-click. The same popup as
//! the channel menu, `min-w-55` for someone else and `min-w-45` for you.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};
use gryt_core::user_menu::{self as um, Item};

use crate::{icons, theme as t, Client, Shared};

#[derive(Clone)]
pub struct Open {
    pub at: gpui::Point<gpui::Pixels>,
    pub server_user_id: String,
    pub nickname: String,
    pub role: String,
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
        .rounded(px(t::RADIUS_MD))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(colour))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .children(icon_for(item).map(|i| icons::icon(i, 14.0, colour)))
        .child(item.label())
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

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.user_menu.clone()?;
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
        .absolute()
        .left(open.at.x + px(2.0))
        .top(open.at.y - px(crate::titlebar::HEIGHT) + px(2.0))
        .flex()
        .flex_col()
        .min_w(px(if is_self { 180.0 } else { 220.0 }))
        .max_w(px(260.0))
        .p_2()
        .rounded(px(t::RADIUS_POPUP))
        .bg(rgb(t::SURFACE))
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
        // The slider, and Reset volume once it has moved off 100.
        let volume = view.user_volumes.get(&open.server_user_id).copied().unwrap_or(100);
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
                        .child(div().text_size(px(t::TEXT_XS)).font_family(t::FONT_BODY_MEDIUM).font_weight(gpui::FontWeight::MEDIUM).child(format!("{volume}%"))),
                )
                .child(crate::display::slider("user-volume", volume, 0, 200, 1, move |this, v| this.set_user_volume(&who, v), cx)),
        );
        if volume != 100 {
            let who = open.server_user_id.clone();
            popup = popup.child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER))).child(
                div()
                    .id("user-menu-reset-volume")
                    .px_3()
                    .py_2()
                    .rounded(px(t::RADIUS_MD))
                    .text_size(px(t::TEXT_SM))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .child(um::RESET_VOLUME)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.set_user_volume(&who, 100);
                            cx.notify();
                        }),
                    ),
            );
        }
    }
    Some(
        div()
            .id("user-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| { this.close_row_menu(); cx.notify(); }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| { this.close_row_menu(); cx.notify(); }))
            .child(popup)
            .into_any_element(),
    )
}
