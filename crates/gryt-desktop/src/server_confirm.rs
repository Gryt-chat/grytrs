//! `ServerConfirmDialogs`' member half: Disconnect, Kick and Ban, each on `ConfirmDialog`.
//! The ban's "Revoke the invite they joined with" isn't here, since the port doesn't ask
//! `server:member:invite`.

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};
use gryt_core::member_facts::BAN_DURATIONS;
use gryt_core::server_confirm as sc;

use crate::composer::Composer;
use crate::confirm_dialog::{confirm, Confirm};
use crate::{icons, theme as t, ui, Client, Shared};

#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Disconnect { id: String, name: String },
    /// A sidebar item, and the channel and its name when it's a channel.
    DeleteItem { item_id: String, channel: Option<(String, String)> },
    /// `roles` is the Roles tab's copy of the dialog, which words it differently.
    Kick { id: String, name: String, roles: bool },
    Ban { id: String, name: String, duration: usize, delete_content: bool, choosing: bool, roles: bool },
}

pub struct Fields<'a> {
    pub kick_reason: &'a Entity<Composer>,
    pub ban_reason: &'a Entity<Composer>,
    pub ban_phrase: &'a Entity<Composer>,
}

fn labelled(label: &'static str, field: &Entity<Composer>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(t::TEXT_XS)).child(label))
        .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(field.clone()))
        .into_any_element()
}

fn checkbox(checked: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(18.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(rgb(if checked { t::ACCENT_9 } else { t::NEUTRAL_7 }))
        .when(checked, |d| d.bg(rgb(t::ACCENT_9)))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}

fn duration(current: usize, open: bool, cx: &mut Context<Client>) -> AnyElement {
    let trigger = div()
        .id("ban-duration")
        .flex()
        .items_center()
        .justify_between()
        .h(px(36.0))
        .px_3()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(BAN_DURATIONS[current].1)
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.edit_ban(|_, choosing, _| *choosing = !*choosing);
            cx.notify();
        }));
    let list = open.then(|| {
        div()
            .absolute()
            .top(px(40.0))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            .children(BAN_DURATIONS.iter().enumerate().map(|(ix, (_, label, _))| {
                div()
                    .id(("ban-duration-option", ix))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .child(*label)
                    .children((ix == current).then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        this.edit_ban(|d, choosing, _| {
                            *d = ix;
                            *choosing = false;
                        });
                        cx.notify();
                    }))
            }))
    });
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(t::TEXT_XS)).child(sc::DURATION))
        .child(div().relative().child(trigger).children(list))
        .into_any_element()
}

/// `ServerConfirmDialogs`' folder move: follow the folder, keep its own, or call the move off.
pub fn folder_move(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let mv = view.folder_move.as_ref().filter(|m| m.asking)?;
    let channel = view.channels.iter().find(|c| c.id == mv.channel_id).map(|c| c.name.clone()).unwrap_or_default();
    let folder = view.sidebar.iter().find(|i| i.id == mv.folder_id).and_then(|i| i.label.clone());
    let answer = |follow: Option<bool>| {
        cx.listener(move |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
            this.answer_folder_move(follow);
            cx.notify();
        })
    };
    let mut c = Confirm::new("folder-move", sc::FOLDER_MOVE_TITLE, sc::FOLLOW_FOLDER, Box::new(answer(Some(true))), Box::new(answer(None)));
    c.description = Some(div().child(sc::folder_move_text(&channel, folder.as_deref())).into_any_element());
    c.tone = ui::Tone::Primary;
    c.secondary = Some((sc::KEEP_ITS_OWN.into(), Box::new(answer(Some(false)))));
    Some(confirm(c))
}

pub fn dialog(view: &Shared, fields: Fields, cx: &mut Context<Client>) -> Option<AnyElement> {
    let pending = view.server_confirm.clone()?;
    let on_cancel = Box::new(cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").server_confirm = None;
        cx.notify();
    }));
    let on_confirm = Box::new(cx.listener(|this, _, _, cx| {
        this.confirm_server_action(cx);
        cx.notify();
    }));
    let c = match &pending {
        Pending::DeleteItem { channel, .. } => {
            let mut c = Confirm::new("server-confirm", sc::delete_title(channel.is_some()), sc::DELETE, on_confirm, on_cancel);
            let text = channel.as_ref().map_or_else(|| sc::DELETE_ITEM_TEXT.to_string(), |(_, name)| sc::delete_channel_text(name));
            c.description = Some(div().child(text).into_any_element());
            c
        }
        Pending::Disconnect { name, .. } => {
            let mut c = Confirm::new("server-confirm", sc::disconnect_title(name), sc::DISCONNECT, on_confirm, on_cancel);
            c.description = Some(div().child(sc::disconnect_text(name)).into_any_element());
            c
        }
        Pending::Kick { name, roles, .. } => {
            let mut c = Confirm::new("server-confirm", sc::kick_title(name), sc::KICK, on_confirm, on_cancel);
            c.description = Some(div().child(if *roles { sc::ROLES_KICK_TEXT } else { sc::KICK_TEXT }).into_any_element());
            c.children.push(labelled(sc::REASON_LABEL, fields.kick_reason));
            c
        }
        Pending::Ban { name, duration: d, delete_content, choosing, roles, .. } => {
            let mut c = Confirm::new("server-confirm", sc::ban_title(name), sc::BAN, on_confirm, on_cancel);
            c.description = Some(div().child(if *roles { sc::ROLES_BAN_TEXT } else { sc::BAN_TEXT }).into_any_element());
            c.children.push(labelled(sc::REASON_LABEL, fields.ban_reason));
            c.children.push(duration(*d, *choosing, cx));
            let on = *delete_content;
            c.children.push(
                div()
                    .id("ban-delete-content")
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(t::TEXT_SM))
                    .cursor_pointer()
                    .child(checkbox(on))
                    .child(sc::DELETE_CONTENT)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.edit_ban(|_, _, delete| *delete = !*delete);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if !on {
                c.children.push(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(sc::MESSAGES_STAY).into_any_element());
            }
            let typed = fields.ban_phrase.read(cx).text().to_string();
            let [before, bold, after] = sc::phrase_label(name);
            let field = div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_XS)).child(ui::with_bold(&before, &bold, &after, t::TEXT)))
                .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(fields.ban_phrase.clone()))
                .into_any_element();
            c.phrase = Some((field, gryt_core::confirm_phrase::phrase_matches(&typed, Some(name))));
            c
        }
    };
    Some(confirm(c))
}
