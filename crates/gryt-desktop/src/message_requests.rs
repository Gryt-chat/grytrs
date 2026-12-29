use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::friend_list::Row;
use gryt_core::lang::tr;
use gryt_core::message_requests::{self as mr, Standing};

use crate::{icons, theme as t, ui, Client, Shared};

// The open chat's, with the name to say it about.
pub fn standing(view: &Shared) -> Option<(Standing, String)> {
    let id = view.dm_open.as_deref().filter(|_| view.panel == crate::Panel::Messages)?;
    let chat = crate::dm_feeds::store().for_host(&view.host).into_iter().find(|c| c.conversation_id == id)?;
    Some((mr::standing(&chat)?, gryt_core::dm::conversation_title(&chat)))
}

struct Waiting {
    row: Row,
    conversation_id: String,
    text: String,
}

fn waiting() -> Vec<Waiting> {
    let store = crate::dm_feeds::store();
    let row = |e: gryt_core::dm::Entry| {
        let name = gryt_core::dm::conversation_title(&e.conversation);
        let text = store.preview(&gryt_core::dm_rows::preview_key(&e.host, &e.conversation.conversation_id));
        let text = text.map_or_else(String::new, |t| if t.is_empty() { tr(mr::UNREADABLE).into() } else { t });
        Some(Waiting { row: Row { host: e.host, server_user_id: e.conversation.other?.server_user_id, name, present: true }, conversation_id: e.conversation.conversation_id, text })
    };
    store.requests().into_iter().filter_map(row).collect()
}

pub fn entry(cx: &mut Context<Client>) -> Option<AnyElement> {
    ask_row("dm-requests", icons::CHATS_TEARDROP_FILL, tr(mr::TITLE), waiting().len(), |c| c.toggle_requests(), cx)
}

pub fn friends_entry(cx: &mut Context<Client>) -> Option<AnyElement> {
    ask_row("dm-friend-requests", icons::USER_PLUS_FILL, tr(gryt_core::friend_list::REQUESTS), crate::friends::requests(), |c| c.show_friend_requests(true), cx)
}

fn ask_row(id: &'static str, icon: &'static str, title: &'static str, count: usize, open: fn(&Client), cx: &mut Context<Client>) -> Option<AnyElement> {
    if count == 0 {
        return None;
    }
    let row = crate::fade::fill(div().id(id).role(gpui::Role::Button), rgb(t::NEUTRAL_2), rgb(t::NEUTRAL_4))
        .flex()
        .flex_none()
        .w_full()
        .items_center()
        .gap_3()
        .p_2()
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .child(div().flex().flex_none().items_center().justify_center().size(px(48.0)).rounded_full().bg(rgb(t::NEUTRAL_5)).child(icons::icon(icon, 20.0, t::MUTED)))
        .child(div().flex_1().min_w(px(0.0)).text_size(px(16.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::TEXT)).child(title))
        .child(ui::badge(count, false))
        .on_release(cx.listener(move |this, _, _, cx| {
            open(this);
            cx.notify();
        }));
    Some(row.into_any_element())
}

pub fn rows(view: &Shared, list: gpui::Stateful<gpui::Div>, cx: &mut Context<Client>) -> AnyElement {
    let waiting = waiting();
    list.when(waiting.is_empty(), |d| d.child(div().p_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(mr::EMPTY)))).children(waiting.iter().map(|w| row(view, w, cx)).collect::<Vec<_>>()).into_any_element()
}

fn row(view: &Shared, w: &Waiting, cx: &mut Context<Client>) -> AnyElement {
    let server = crate::dm_feeds::store().name(&w.row.host);
    let answer = |id: &str, tone: ui::Tone, label: &'static str, accept: bool, cx: &mut Context<Client>| {
        let (host, conversation_id) = (w.row.host.clone(), w.conversation_id.clone());
        ui::button(gpui::SharedString::from(format!("dm-request-{id}-{host}-{conversation_id}")), tone, ui::Size::XSmall).flex_none().child(ui::lift(label)).on_release(cx.listener(move |this, _, _, cx| {
            this.answer_message_request(&host, &conversation_id, accept);
            cx.notify();
        }))
    };
    let accept = answer("accept", ui::Tone::Primary, tr("Accept"), true, cx);
    let delete = answer("delete", if t::cupertino() { ui::Tone::Ghost } else { ui::Tone::Neutral }, tr(mr::DELETE), false, cx);
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        .px(px(10.0))
        .py_2()
        .child(crate::friends::who(view, &w.row, &server))
        .when(!w.text.is_empty(), |d| d.child(div().pl(px(44.0)).text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).line_clamp(6).child(w.text.clone())))
        .child(div().pl(px(44.0)).flex().gap(px(6.0)).when(t::cupertino(), |d| d.flex_row_reverse()).child(accept).child(delete))
        .into_any_element()
}
