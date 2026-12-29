use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::dm::Entry;
use gryt_core::dm_rows;
use gryt_core::lang::tr;

use crate::{icons, pages, theme as t, ui, Client, Shared};

pub const WIDTH: f32 = 320.0;

static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn note_open(conversation_id: &str) {
    *LAST.lock().expect("last chat") = Some(conversation_id.to_string());
}

// Every chat in the list, with the ones you hid apart.
fn chats(view: &Shared) -> (Vec<Entry>, Vec<Entry>) {
    let listed = gryt_core::dm::listed(&crate::dm_feeds::store().all(), view.dm_open.as_deref());
    let split = gryt_core::hidden::split(
        &listed
            .iter()
            .map(|e| gryt_core::hidden::Entry {
                host: e.host.clone(),
                conversation_id: e.conversation.conversation_id.clone(),
                last_message_at: e.conversation.last_message_at.clone(),
            })
            .collect::<Vec<_>>(),
        |_| &view.hidden,
        crate::now_ms(),
    );
    listed.into_iter().partition(|e| !split.hidden.iter().any(|h| h.conversation_id == e.conversation.conversation_id))
}

// The chat the page opens on: the last one you had open, else the newest.
pub fn first(view: &Shared) -> Option<String> {
    let (shown, _) = chats(view);
    let last = LAST.lock().expect("last chat").clone();
    let id = |e: &Entry| e.conversation.conversation_id.clone();
    shown.iter().map(id).find(|i| Some(i) == last.as_ref()).or_else(|| shown.first().map(id))
}

pub fn column(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let list = |cx: &mut Context<Client>| {
        let rows = |cx: &mut Context<Client>| crate::message_requests::rows(view, scroller("dm-request-rows"), cx);
        sub_page(view, "dm-requests", tr(gryt_core::message_requests::TITLE), view.requests_expanded, |c| c.toggle_requests(), |cx| chat_list(view, cx), rows, cx)
    };
    let rows = |cx: &mut Context<Client>| crate::friends::request_rows(view, scroller("dm-friends"), cx).into_any_element();
    let column = sub_page(view, "dm-friends", tr(gryt_core::friend_list::REQUESTS), view.friend_requests_open, |c| c.show_friend_requests(false), list, rows, cx);
    div().flex().flex_none().h_full().overflow_hidden().when(view.tiny(), |d| d.flex_1()).when(!view.tiny(), |d| d.w(px(WIDTH)).rounded(px(t::radius_lg()))).child(column).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn sub_page(view: &Shared, name: &'static str, title: &'static str, open: bool, back: fn(&Client), under: impl FnOnce(&mut Context<Client>) -> AnyElement, rows: impl FnOnce(&mut Context<Client>) -> AnyElement, cx: &mut Context<Client>) -> AnyElement {
    pages::over(pages::slide(name, open), under, |cx| {
        let page = sheet(view).child(pages::header(name, title, move |c, _, _| back(c), cx)).child(rows(cx)).into_any_element();
        if view.tiny() { pages::pulled(name, page, move |c, _, _| back(c), cx) } else { page }
    }, cx)
}

fn sheet(view: &Shared) -> gpui::Div {
    div().flex().flex_1().min_w(px(0.0)).flex_col().h_full().overflow_hidden().bg(rgb(t::NEUTRAL_2)).when(!view.tiny(), |d| d.rounded(px(t::radius_lg())))
}

fn scroller(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div().id(id).flex().flex_col().flex_1().min_h(px(0.0)).overflow_y_scroll().px_2().pb_2()
}

fn chat_list(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let (mut shown, hidden) = chats(view);
    let person = |e: &Entry| e.conversation.other.as_ref().filter(|_| !e.conversation.is_group()).map(|o| (e.host.clone(), o.server_user_id.clone()));
    let is_friend = |p: &(String, String)| crate::friends::with(|all| all.iter().any(|f| f.host == p.0 && f.id == p.1));
    // Nothing written yet, so a friend stays among the friends while their chat is open.
    let open = shown.iter().find(|e| e.conversation.last_message_at.is_none()).and_then(person).filter(is_friend);
    shown.retain(|e| open.is_none() || person(e) != open);
    let written: Vec<_> = shown.iter().chain(&hidden).filter_map(person).collect();
    let names: Vec<String> = shown.iter().map(|e| gryt_core::dm::conversation_title(&e.conversation)).collect();
    let friends: Vec<AnyElement> = crate::friends::with(|all| {
        let clash = |f: &crate::friends::Friend| names.contains(&f.name) || all.iter().filter(|o| o.name == f.name).count() > 1;
        let rest = all.iter().filter(|f| !written.iter().any(|(host, id)| *host == f.host && *id == f.id));
        rest.map(|f| crate::dm_list::friend(view, f, open.as_ref().is_some_and(|(host, id)| *host == f.host && *id == f.id), clash(f), cx)).collect()
    });
    let (pinned, unpinned) = dm_rows::split_pinned(&shown, &crate::dm_menu::pins(), &view.me);
    let asks: Vec<AnyElement> = crate::message_requests::entry(cx).into_iter().chain(crate::message_requests::friends_entry(cx)).collect();
    let none = shown.is_empty() && hidden.is_empty();
    let rows = scroller("dm-groups")
        .when(!none || !asks.is_empty() || friends.is_empty(), |d| d.child(heading(tr("Messages"))))
        .children(asks)
        .when(!pinned.is_empty(), |d| d.child(crate::dm_list::pinned(view, &pinned, cx)))
        .child(crate::dm_list::list(view, &unpinned, false, cx))
        .children((!hidden.is_empty()).then(|| hidden_chats(view, &hidden, cx)))
        .when(none && friends.is_empty(), |d| d.child(div().px_2().py_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(dm_rows::EMPTY_NOTE)))
        .when(!friends.is_empty(), |d| d.child(heading(tr("Friends"))).children(friends));
    sheet(view).child(header(view, cx)).child(search(cx)).child(rows).into_any_element()
}

fn heading(label: &'static str) -> gpui::Div {
    bold(div()).flex_none().px_2().pt(px(10.0)).pb_1().text_size(px(17.0)).child(label)
}

fn bold(d: gpui::Div) -> gpui::Div {
    d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT))
}

fn header(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let me = view.members.iter().find(|m| m.id == view.me).map(|m| crate::emoji::shortcodes(&m.name).into_owned());
    let title = me.unwrap_or_else(|| tr("Messages").into());
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .pt_3()
        .pb(px(6.0))
        .pl_4()
        .pr(px(10.0))
        .child(bold(div()).flex_1().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(20.0)).child(title))
        .child(new_message_button("dm-new", cx))
        .into_any_element()
}

fn new_message_button(id: &'static str, cx: &mut Context<Client>) -> impl IntoElement {
    ui::icon_button(id, ui::Tone::Ghost, ui::Size::Medium).aria_label(tr("New message")).child(icons::icon(icons::PLUS_BOLD, 20.0, t::MUTED)).on_release(cx.listener(|this, _, window, cx| {
        this.open_new_message(window, cx);
        cx.notify();
    }))
}

fn search(cx: &mut Context<Client>) -> AnyElement {
    crate::fade::fill(div().id("dm-search").role(gpui::Role::Button).aria_label(tr("Search")), rgb(t::NEUTRAL_4), rgb(t::NEUTRAL_5))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .h(px(44.0))
        .mx_3()
        .mb(px(6.0))
        .pl_4()
        .pr(px(10.0))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(16.0))
        .text_color(rgb(t::MUTED))
        .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 18.0, t::MUTED))
        .child(div().flex_1().child(tr("Search")))
        .child(
            div()
                .flex_none()
                .rounded_full()
                .bg(rgb(t::NEUTRAL_2))
                .px(px(10.0))
                .text_size(px(12.0))
                .line_height(px(24.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(gryt_core::messages_home::search_shortcut(cfg!(target_os = "macos"))),
        )
        .on_release(cx.listener(|this, _, window, cx| {
            this.open_search_window(window, cx);
            cx.notify();
        }))
        .into_any_element()
}

// The page beside the list when there's no chat to open yet.
pub fn no_chats(cx: &mut Context<Client>) -> AnyElement {
    let page = div().relative().flex().flex_1().min_w(px(0.0)).flex_col().items_center().justify_center().gap_3().rounded(px(t::radius_lg())).bg(rgb(t::NEUTRAL_2));
    if !crate::friends::with(<[_]>::is_empty) {
        let line = div().text_size(px(17.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED));
        return page.child(icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 44.0, t::NEUTRAL_8)).child(line.child(tr("Pick somebody to write to"))).into_any_element();
    }
    page.child(ui::button("home-new", ui::Tone::Primary, ui::Size::Large).flex_none().child(ui::lift(tr("New message"))).on_release(cx.listener(|this, _, window, cx| {
        this.open_new_message(window, cx);
        cx.notify();
    })))
    .into_any_element()
}

fn hidden_chats(view: &Shared, hidden: &[Entry], cx: &mut Context<Client>) -> AnyElement {
    let expanded = view.dm_hidden_expanded;
    let n = hidden.len();
    div()
        .flex()
        .flex_col()
            .child(
                div()
                    .id("dm-hidden-toggle")
                    .mt_2()
                    .flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .rounded(px(t::radius_md()))
                    .px_2()
                    .py_1()
                    .cursor_pointer()
                    .text_size(px(t::TEXT_XS))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(t::MUTED))
                    .hover(|d| d.text_color(rgb(t::TEXT)))
                    .child(div().flex_none().child("Hidden"))
                    .child(
                        div()
                            .h(px(1.0))
                            .min_w(px(8.0))
                            .flex_1()
                            .bg(rgb(t::BORDER)),
                    )
                    .child(div().flex_none().child(n.to_string()))
                    .child(icons::icon(
                        if expanded { icons::CARET_DOWN_FILL } else { icons::CARET_RIGHT_FILL },
                        10.0,
                        t::MUTED,
                    ))
                    .on_release(
                        cx.listener(|this, _, _, cx| {
                            this.toggle_dm_hidden();
                            cx.notify();
                        }),
                    ),
            )
            .children(expanded.then(|| crate::dm_list::list(view, hidden, true, cx)))
        .into_any_element()
}
