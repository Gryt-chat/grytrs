use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Pixels, Point};
use crate::theme::rgb;

use crate::sidebar_menu::{group_label, item_in, rule};
use crate::{icons, theme as t, Client, Shared};

#[derive(Clone, Debug)]
pub struct Open {
    pub host: String,
    pub server_user_id: String,
    pub name: String,
    pub at: Point<Pixels>,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Row,
    Home { member: bool },
}

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.friend_menu.clone()?;
    let close: fn(&Client) = Client::close_friend_menu;

    let items = match open.kind {
        Kind::Row => {
            let (h, id) = (open.host.clone(), open.server_user_id.clone());
            let message = item_in("friend-menu-message", None, "Message".into(), t::TEXT, true, close, move |this, _, _| this.message_person(&h, &id), cx);
            let (h, id) = (open.host.clone(), open.server_user_id.clone());
            let remove = item_in("friend-menu-remove", None, "Remove friend".into(), t::TEXT, true, close, move |this, _, _| this.friend_action(&h, "remove", &id), cx);
            vec![group_label(&open.name), message, rule(), remove]
        }
        Kind::Home { member } => {
            let (h, id) = (open.host.clone(), open.server_user_id.clone());
            let message = item_in("home-menu-message", Some((icons::CHAT_TEARDROP_TEXT_FILL, 16.0, 8.0)), "Message".into(), t::TEXT, true, close, move |this, _, _| this.message_person(&h, &id), cx);
            let (h, id) = (open.host.clone(), open.server_user_id.clone());
            let call = item_in("home-menu-call", Some((icons::PHONE_FILL, 16.0, 8.0)), "Call".into(), t::TEXT, true, close, move |this, _, _| {
                crate::call_request::request(&h, &id);
                this.message_person(&h, &id);
            }, cx);
            let id = open.server_user_id.clone();
            let card = member.then(|| item_in("home-menu-card", Some((icons::USERS_THREE_FILL, 16.0, 8.0)), "Open card".into(), t::TEXT, true, close, move |this, _, _| this.toggle_card(&id), cx));
            [message, call].into_iter().chain(card).collect::<Vec<_>>()
        }
    };

    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_friend_menu());
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_friend_menu();
        cx.notify();
    };
    Some(
        crate::ui::backdrop("friend-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                crate::ui::edge_padded(
                    if open.kind == Kind::Row { open.at + gpui::point(px(2.0), px(2.0)) } else { open.at },
                    gpui::Anchor::TopLeft,
                    div()
                        .id("friend-menu")
                        .child(crate::ui::popup_mark())
                        .flex()
                        .flex_col()
                        .min_w(px(220.0))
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
