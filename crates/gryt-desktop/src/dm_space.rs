use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::{rgb};

use gryt_core::dm_rows::{self, Panel};

use crate::composer::Composer;
use crate::{icons, theme as t, ui, Client, Shared};

pub const WIDTH: f32 = 320.0;

pub const FIND_PERSON: &str = "Find a person";
const FIND_FRIEND: &str = "Find a friend";

pub fn column(view: &Shared, find: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let query = view.dm_query.clone();
    let friends_tab = view.dm_friends_tab;

    let every = crate::dm_feeds::store().all();
    let listed = gryt_core::dm::listed(&every, view.dm_open.as_deref());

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
    let is_hidden = |e: &gryt_core::dm::Entry| {
        split
            .hidden
            .iter()
            .any(|h| h.conversation_id == e.conversation.conversation_id)
    };

    let server_name = |host: &str| crate::dm_feeds::store().name(host);
    let shown: Vec<gryt_core::dm::Entry> = listed
        .iter()
        .filter(|e| !is_hidden(e))
        .filter(|e| dm_rows::matches(e, &server_name(&e.host), &query))
        .cloned()
        .collect();
    let shown_hidden: Vec<gryt_core::dm::Entry> = listed
        .iter()
        .filter(|e| is_hidden(e))
        .filter(|e| dm_rows::matches(e, &server_name(&e.host), &query))
        .cloned()
        .collect();

    let (pinned, unpinned) = dm_rows::split_pinned(&shown, &crate::dm_menu::pins(), &view.me);
    let panel = dm_rows::sidebar_panel(
        friends_tab,
        listed.len(),
        shown.len() + shown_hidden.len(),
    );

    div()
        .flex()
        .flex_none()
        .flex_col()
        .when(view.tiny(), |d| d.flex_1())
        .when(!view.tiny(), |d| d.w(px(WIDTH)).rounded(px(t::radius_lg())))
        .h_full()
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_2))
        .child(header(view.left_fold.pinned, !view.tiny(), cx))
        .child(tabs(view, cx))
        .child(search(view, find, cx))
        .child(match panel {
            Panel::Friends => crate::friends::panel(view, cx),
            Panel::Empty => note(dm_rows::EMPTY_NOTE, false),
            Panel::NoMatch => note(&dm_rows::no_match_note(&query), false),
            Panel::List => groups(view, &pinned, &unpinned, &shown_hidden, cx),
        })
        .children(
            (!friends_tab && !listed.is_empty()).then(footer),
        )
        .children(crate::filtered_contacts::strip(view, cx))
        .into_any_element()
}

fn header(pinned: bool, toggle: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .pt(px(14.0))
        .pb_2()
        .pl(px(if toggle { 10.0 } else { 16.0 }))
        .pr(px(14.0))
        .children(toggle.then(|| {
            ui::icon_button("dm-list-toggle", ui::Tone::Ghost, ui::Size::Small)
                .aria_label(if pinned { "Hide messages" } else { "Keep messages open" })
                .child(icons::icon(icons::SIDEBAR_SIMPLE_FILL, 17.0, t::NEUTRAL_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        let mut st = this.shared.lock().expect("ui state");
                        st.left_fold.toggle_pin(crate::now_ms());
                        st.left_fold.save();
                        cx.notify();
                    }),
                )
        }))
        .child(
            div()
                .text_size(px(20.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::TEXT))
                .child("Messages"),
        )
        .child(
            ui::button("dm-new", ui::Tone::Primary, ui::Size::Small)
                .ml_auto()
                .flex_none()
                .gap_1()
                .child(icons::icon(icons::PLUS_REGULAR, 15.0, t::ON_ACCENT))
                .child(crate::ui::lift("New"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.open_new_message(window, cx);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn tabs(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let on_friends = view.dm_friends_tab;
    let (incoming, unconfirmed, _) = crate::friends::store().groups();
    let waiting = incoming.len() + unconfirmed.len();
    let tab = |id: &'static str, label: &'static str, active: bool, friends: bool| {
        crate::ui::tab(id, label, active).flex_1().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.set_dm_tab(friends);
                cx.notify();
            }),
        )
    };
    div()
        .flex_none()
        .px(px(14.0))
        .pb(px(10.0))
        .child(
            crate::ui::tab_list()
                .child(tab("dm-tab-chats", "Chats", !on_friends, false))
                .child(tab("dm-tab-friends", "Friends", on_friends, true).gap(px(6.0)).aria_label(if waiting > 0 { format!("Friends, {waiting} waiting") } else { "Friends".into() }).children((waiting > 0).then(|| crate::ui::badge(waiting, false)))),
        )
        .into_any_element()
}

fn search(view: &Shared, find: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let want = if view.dm_friends_tab { FIND_FRIEND } else { FIND_PERSON };
    if find.read(cx).placeholder() != want {
        find.update(cx, |f, _| f.set_placeholder(want));
    }
    if find.read(cx).text() != view.dm_query {
        let query = view.dm_query.clone();
        find.update(cx, |f, cx| f.set_text_quietly(query, cx));
    }
    let focus = find.read(cx).focus_handle.clone();
    div()
        .flex()
        .flex_none()
        .px(px(14.0))
        .pb(px(6.0))
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .h(px(36.0))
                .px_3()
                .rounded(px(t::radius_control()))
                .bg(rgb(t::NEUTRAL_3))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .text_size(px(t::TEXT_SM))
                .cursor(gpui::CursorStyle::IBeam)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
                .child(div().flex_1().min_w(px(0.0)).child(find.clone())),
        )
        .into_any_element()
}

fn note(text: &str, muted_only: bool) -> AnyElement {
    let _ = muted_only;
    div()
        .px_4()
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::NEUTRAL_10))
        .child(text.to_string())
        .into_any_element()
}

fn group_label(text: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .px_3()
        .pt(px(14.0))
        .pb(px(6.0))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::MUTED))
        .child(text.to_string())
        .into_any_element()
}

fn groups(
    view: &Shared,
    pinned: &[gryt_core::dm::Entry],
    unpinned: &[gryt_core::dm::Entry],
    hidden: &[gryt_core::dm::Entry],
    cx: &mut Context<Client>,
) -> AnyElement {
    let expanded = view.dm_hidden_expanded;
    let mut body = div()
        .id("dm-groups")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px_2()
        .pb_2();

    if !pinned.is_empty() {
        body = body
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_3()
                    .pt(px(14.0))
                    .pb(px(6.0))
                    .text_size(px(t::TEXT_XS))
                    .text_color(rgb(t::MUTED))
                    .child(
                        div()
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Pinned"),
                    )
                    .child(div().ml_auto().child("Drag to reorder")),
            )
            .child(crate::dm_list::pinned(view, pinned, cx))
            .child(group_label("Messages"));
    }

    body = body.child(crate::dm_list::list(view, unpinned, false, cx));

    if !hidden.is_empty() {
        let n = hidden.len();
        body = body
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
                    .child(div().flex_none().opacity(0.7).child(n.to_string()))
                    .child(icons::icon(
                        if expanded { icons::CARET_DOWN_FILL } else { icons::CARET_RIGHT_FILL },
                        10.0,
                        t::MUTED,
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.toggle_dm_hidden();
                            cx.notify();
                        }),
                    ),
            )
            .children(expanded.then(|| crate::dm_list::list(view, hidden, true, cx)));
    }

    body.into_any_element()
}

fn footer() -> AnyElement {
    div()
        .mt_auto()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .px(px(18.0))
        .pt(px(10.0))
        .pb(px(14.0))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::MUTED))
        .child(icons::icon(icons::SHIELD_CHECK_FILL, 12.0, t::MUTED))
        .child(dm_rows::PREVIEW_NOTE)
        .into_any_element()
}
