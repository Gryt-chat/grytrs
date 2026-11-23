//! `DmSpaceSidebar.tsx`: the conversation list, in place of the channel
//! sidebar.
//!
//! Every server's, not this one's — it is the only column in Gryt that
//! crosses servers (GRYT-1134).
//!
//! 320px of `--gryt-neutral-2` at `--gryt-radius-lg`. The header is
//! `pt-3.5 pb-2 pl-4 pr-3.5` with "Messages" at 20px weight 700 and the New
//! button on the end, then the two tabs at `px-3.5 pb-2.5`, then the search
//! at `px-3.5 pb-1.5`. The list area is `flex-1 overflow-y-auto px-2 pb-2`,
//! and the footer sits on a `--gryt-border` rule at `px-4.5 pt-2.5 pb-3.5`.
//!
//! Four states, and `sidebar_panel` picks: the friends tab, nothing listed,
//! nothing matching, or the list. The list itself is up to three groups —
//! Pinned with its "Drag to reorder" note, Messages, and Hidden behind a
//! toggle that is absent rather than empty when nothing is hidden, because
//! an empty group would be a permanent reminder of a feature most people
//! never use.
//!
//! Three things are not here, each its own component there. `FriendsPanel`
//! fills the friends tab, `FilteredContacts` is the strip of conversations a
//! contact rule dropped, and the New button opens `NewMessageDialog`. The
//! tab, the search and the groups are the column.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::dm_rows::{self, Panel};

use crate::{icons, theme as t, ui, Client, Shared};

pub const WIDTH: f32 = 320.0;

pub fn column(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let query = view.dm_query.clone();
    let friends_tab = view.dm_friends_tab;

    // `listedConversations`: an empty one is listed only while it is open.
    let every = crate::dm_feeds::store().all();
    let listed = gryt_core::dm::listed(&every, view.dm_open.as_deref());

    // Hidden is this device's answer for this account, so the split happens
    // here rather than in the store the servers write into.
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

    let (pinned, unpinned) = dm_rows::split_pinned(&shown, &view.dm_pins, &view.me);
    let panel = dm_rows::sidebar_panel(
        friends_tab,
        listed.len(),
        shown.len() + shown_hidden.len(),
    );

    div()
        .flex()
        .flex_none()
        .flex_col()
        .w(px(WIDTH))
        .h_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_2))
        .child(header(view.left_fold.pinned, cx))
        .child(tabs(view, cx))
        .child(search(view, cx))
        .child(match panel {
            Panel::Friends => crate::friends::panel(view, cx),
            Panel::Empty => note(dm_rows::EMPTY_NOTE, false),
            Panel::NoMatch => note(&dm_rows::no_match_note(&query), false),
            Panel::List => groups(view, &pinned, &unpinned, &shown_hidden, cx),
        })
        .children(
            (!friends_tab && !listed.is_empty()).then(footer),
        )
        // Under the footer, and outside the four panel states: what was held
        // back is not a conversation, so it shows on the friends tab and on
        // an empty list too.
        .children(crate::filtered_contacts::strip(view, cx))
        .into_any_element()
}

fn header(pinned: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .pt(px(14.0))
        .pb_2()
        .pl(px(10.0))
        .pr(px(14.0))
        // `dm-list-toggle`: unpinning folds the list away until the pointer comes back to its edge.
        .child(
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
                ),
        )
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
                    cx.listener(|this, _, _, cx| {
                        this.open_new_message();
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// `Tabs.List` at `grid-cols-2`, with the waiting count on Friends.
fn tabs(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let on_friends = view.dm_friends_tab;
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
                .child(tab("dm-tab-friends", "Friends", on_friends, true)),
        )
        .into_any_element()
}

fn search(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let _ = cx;
    let empty = view.dm_query.is_empty();
    div()
        .flex()
        .flex_none()
        .px(px(14.0))
        .pb(px(6.0))
        // `TextField size="small"`. A real field is a `composer::Composer`
        // entity; this column takes its text from the debug socket for now,
        // so the box draws what is in it rather than taking the caret.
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
                .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                .child(if empty {
                    if view.dm_friends_tab { "Find a friend" } else { "Find a person" }.to_string()
                } else {
                    view.dm_query.clone()
                }),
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
            .child(crate::dm_list::list(view, pinned, false, cx))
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
