//! `NewMessageDialog.tsx`: the + next to Messages.
//!
//! Somebody on any of your servers, or a group on one of them. Mounted once
//! above the server view, which a conversation on another server moves — a
//! group made elsewhere moves that view, and the step after it has to
//! survive, which is why `newMessageDialog.ts` is a store rather than state.
//!
//! The card is 440px at `--gryt-radius-popup` on `--gryt-surface`. The title
//! and a close button, then the two tabs where any server takes a group, then
//! the field at `--gryt-radius-control` holding the people picked as chips
//! with the search on the end, then the list at `max-h-80` and `gap-0.5`.
//! Group mode adds the note under the list and a footer with Create group.
//!
//! A row is a ghost button at `8px 10px` with `gap: 12`, or in group mode a
//! `px-2.5 py-2` label at `--gryt-radius-lg` carrying a checkbox, going
//! `--gryt-neutral-3` when picked and 45% when they are on another server.
//!
//! Two things are not here. The name-and-picture step is `GroupFaceFields`
//! from `GroupDialog`, which has its own row, so creating a group opens it
//! and stops. And the search field draws its text rather than taking the
//! caret, the same gap the Messages column's own search has.

use std::collections::BTreeSet;

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::new_message::{self as nm, Candidate, Mode};

use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

const CARD: f32 = 440.0;
const FACE: f32 = 32.0;
/// `max-h-80`.
const LIST_MAX: f32 = 320.0;

/// `people`: one entry per connected server, with what it lets you do.
fn people(view: &Shared) -> Vec<nm::ServerPeople> {
    // One `Shared` is one server, and the dialog offers every connected one.
    // The others contribute through `dm_feeds`, which is what this port has
    // crossing servers; their member lists are not shared, so only the one
    // being looked at can offer people for now.
    vec![nm::ServerPeople {
        host: view.host.clone(),
        self_id: (!view.me.is_empty()).then(|| view.me.clone()),
        members: view
            .members
            .iter()
            .map(|m| nm::Member {
                server_user_id: m.id.clone(),
                nickname: m.name.clone(),
                avatar_file_id: m.avatar.clone(),
                avatar_worn: None,
                is_bot: m.role == "bot",
                status: Some(m.presence.clone()),
            })
            .collect(),
        // `canOnServer(info, …)`, which is the permission list this
        // connection was given.
        can_message: view.permissions.iter().any(|p| p == "send_direct_messages")
            && !crate::dm_feeds::store().dms_off(&view.host),
        can_group: view.permissions.iter().any(|p| p == "create_groups"),
        // `contact:reachable` has no caller here yet, and unset is the
        // server not having said, which offers everybody.
        reachable: None,
    }]
}

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.new_message_open {
        return None;
    }
    let mode = view.new_message_mode;
    let servers = people(view);
    let everyone = nm::candidates_for(&servers, mode);
    let server_name = |host: &str| crate::dm_feeds::store().name(host);
    let shown: Vec<Candidate> = nm::matching(&everyone, &view.new_message_query, server_name)
        .into_iter()
        .cloned()
        .collect();
    let can_group_somewhere = servers.iter().any(|p| p.can_message && p.can_group);
    let can_message_somewhere = servers.iter().any(|p| p.can_message);
    let waiting = view.new_message_waiting.is_some();

    let mut card = div()
        .flex()
        .flex_col()
        .w(px(CARD))
        .max_w_full()
        .gap(px(14.0))
        .p(px(20.0))
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(header(mode, cx));

    let mut body = div().flex().flex_col().gap_3();
    if can_group_somewhere {
        body = body.child(tabs(mode, waiting, cx));
    }
    body = body
        .child(field(view, &everyone, cx))
        .child(list(view, &shown, mode, waiting, cx));

    if mode == Mode::Group {
        body = body.child(
            div()
                .text_size(px(t::TEXT_XS))
                .line_height(px(t::TEXT_XS * 1.5))
                .text_color(rgb(t::MUTED))
                .child(nm::group_hint(view.new_message_picked.len())),
        );
    }
    if let Some(problem) = view.new_message_problem.clone() {
        body = body.child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::DANGER))
                .child(problem),
        );
    }
    if shown.is_empty() {
        // The empty line replaces the list, so it is already inside it.
        let _ = (can_message_somewhere, &everyone);
    }
    card = card.child(body);

    if mode == Mode::Group {
        card = card.child(footer(view, waiting, cx));
    }

    Some(
        div()
            .id("new-message-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x06070ab8))
            .child(card)
            .into_any_element(),
    )
}

fn header(mode: Mode, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(18.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(nm::title(mode)),
        )
        .child(
            div()
                .id("new-message-close")
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.0))
                .rounded(px(t::radius_control()))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_new_message();
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

/// `Tabs.List` at `grid-cols-2`, drawn only where some server takes a group.
fn tabs(mode: Mode, waiting: bool, cx: &mut Context<Client>) -> AnyElement {
    let tab = |id: &'static str, label: &'static str, which: Mode, cx: &mut Context<Client>| {
        let active = mode == which;
        div()
            .id(id)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .py_1()
            .when(!waiting, |d| d.cursor_pointer())
            .when(waiting, |d| d.opacity(0.5))
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(if active { t::TEXT } else { t::MUTED }))
            .border_b_2()
            .border_color(if active { rgb(t::ACCENT_9) } else { rgba(0x00000000) })
            .child(label)
            .when(!waiting, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.set_new_message_mode(which == Mode::Group);
                        cx.notify();
                    }),
                )
            })
    };
    div()
        .flex()
        .child(tab("nm-tab-message", "Message", Mode::Message, cx))
        .child(tab("nm-tab-group", "Group", Mode::Group, cx))
        .into_any_element()
}

/// The people picked sit in the field as chips, with the search on the end.
fn field(view: &Shared, everyone: &[Candidate], cx: &mut Context<Client>) -> AnyElement {
    let picked: Vec<&Candidate> = view
        .new_message_group_host
        .as_deref()
        .map(|host| {
            view.new_message_picked
                .iter()
                .filter_map(|id| {
                    everyone
                        .iter()
                        .find(|c| c.host == host && &c.server_user_id == id)
                })
                .collect()
        })
        .unwrap_or_default();
    let empty = view.new_message_query.is_empty();

    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .rounded(px(t::radius_control()))
        .px_2()
        .py(px(6.0))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .children(picked.iter().map(|c| chip(c, cx)).collect::<Vec<_>>())
        .child(
            // A real field is a `composer::Composer` entity; this one draws
            // what the debug socket puts in it, as the column's search does.
            div()
                .flex_1()
                .min_w(px(96.0))
                .px_1()
                .py_1()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(if empty { t::MUTED } else { t::NEUTRAL_12 }))
                .child(if empty {
                    nm::SEARCH_PLACEHOLDER.to_string()
                } else {
                    view.new_message_query.clone()
                }),
        )
        .into_any_element()
}

fn chip(c: &Candidate, cx: &mut Context<Client>) -> AnyElement {
    let args = (c.host.clone(), c.server_user_id.clone());
    div()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(t::radius_full()))
        .py(px(2.0))
        .pl(px(2.0))
        .pr(px(6.0))
        .bg(rgb(t::NEUTRAL_4))
        .text_size(px(t::TEXT_SM))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(px(20.0))
                .rounded(px(10.0))
                .bg(rgb(t::tile_colour(&c.server_user_id)))
                .text_size(px(10.0))
                .text_color(rgb(t::ON_ACCENT))
                .child(crate::ui::owl_fill_for(&c.nickname, c.avatar_worn.as_deref())),
        )
        .child(emoji::shortcodes(&c.nickname).to_string())
        .child(
            div()
                .id(gpui::SharedString::from(format!("nm-chip-{}", c.server_user_id)))
                .flex()
                .p(px(2.0))
                .cursor_pointer()
                .child(icons::icon(icons::X_BOLD, 10.0, t::NEUTRAL_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        let (host, id) = args.clone();
                        this.toggle_new_message_pick(&host, &id);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn list(
    view: &Shared,
    shown: &[Candidate],
    mode: Mode,
    waiting: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    if shown.is_empty() {
        let servers = people(view);
        let everyone = nm::candidates_for(&servers, mode);
        let text = nm::no_one_text(
            servers.iter().any(|p| p.can_message),
            mode == Mode::Group && !servers.iter().any(|p| p.can_message && p.can_group),
            everyone.is_empty(),
            &view.new_message_query,
        );
        return div()
            .px_2()
            .py_1()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::NEUTRAL_10))
            .child(text)
            .into_any_element();
    }
    div()
        .id("nm-list")
        .flex()
        .flex_col()
        .gap(px(2.0))
        .max_h(px(LIST_MAX))
        .overflow_y_scroll()
        .children(
            shown
                .iter()
                .map(|c| row(view, c, mode, waiting, cx))
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

fn face(view: &Shared, c: &Candidate) -> AnyElement {
    let disc = match crate::owls::designed_for(&c.nickname, c.avatar_worn.as_deref())
        .or_else(|| view.avatar_url(&c.server_user_id).and_then(|url| images::cache().get(&url)))
    {
        Some(image) => img(image)
            .flex_none()
            .size(px(FACE))
            .rounded(px(FACE / 2.0))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(FACE))
            .rounded(px(FACE / 2.0))
            .bg(rgb(t::tile_colour(&c.server_user_id)))
            .text_size(px(FACE * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(&c.nickname))
            .into_any_element(),
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc)
        .children(c.status.clone().map(|s| {
            div()
                .absolute()
                .right(px(-1.0))
                .bottom(px(-1.0))
                .p(px(2.0))
                .rounded_full()
                .bg(rgb(t::NEUTRAL_2))
                .child(
                    div()
                        .size(px(8.0))
                        .rounded(px(4.0))
                        .bg(rgb(t::presence_colour(&s))),
                )
        }))
        .into_any_element()
}

fn row(
    view: &Shared,
    c: &Candidate,
    mode: Mode,
    waiting: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let group_host = view.new_message_group_host.clone();
    let line = nm::status_line(
        &c.host,
        &crate::dm_feeds::store().name(&c.host),
        c.status.as_deref(),
        mode,
        group_host.as_deref(),
        &group_host
            .as_deref()
            .map(|h| crate::dm_feeds::store().name(h))
            .unwrap_or_default(),
    );
    let label = div()
        .flex()
        .min_w(px(0.0))
        .flex_1()
        .flex_col()
        .child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(emoji::shortcodes(&c.nickname).to_string()),
        )
        .child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::NEUTRAL_10))
                .child(line),
        );
    let args = (c.host.clone(), c.server_user_id.clone());

    if mode == Mode::Group {
        let elsewhere = group_host.as_deref().is_some_and(|h| h != c.host);
        let checked = view.new_message_picked.contains(&c.server_user_id) && !elsewhere;
        return div()
            .id(gpui::SharedString::from(format!("nm-pick-{}", c.server_user_id)))
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(t::radius_lg()))
            .px(px(10.0))
            .py_2()
            .when(checked, |d| d.bg(rgb(t::NEUTRAL_3)))
            .when(elsewhere, |d| d.opacity(0.45))
            .when(!elsewhere && !waiting, |d| d.cursor_pointer())
            .child(checkbox(checked))
            .child(face(view, c))
            .child(label)
            .when(!elsewhere && !waiting, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        let (host, id) = args.clone();
                        this.toggle_new_message_pick(&host, &id);
                        cx.notify();
                    }),
                )
            })
            .into_any_element();
    }

    let asking = view
        .new_message_waiting
        .as_ref()
        .is_some_and(|(host, id)| host == &c.host && id == &c.server_user_id);
    ui::button(
        gpui::SharedString::from(format!("nm-row-{}", c.server_user_id)),
        ui::Tone::Ghost,
        ui::Size::Medium,
    )
    .w_full()
    .justify_start()
    .overflow_hidden()
    .gap_3()
    .h_auto()
    .px(px(10.0))
    .py_2()
    .when(waiting, |d| d.opacity(0.5))
    .child(face(view, c))
    .child(label)
    // `Spinner`: the row that was asked for says so while the server thinks.
    .children(asking.then(|| {
        div()
            .flex_none()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .child("…")
    }))
    .when(!waiting, |d| {
        d.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                let (host, id) = args.clone();
                this.start_direct_message(&host, &id);
                cx.notify();
            }),
        )
    })
    .into_any_element()
}

/// `Checkbox`: an 18px box going accent when ticked.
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

fn footer(view: &Shared, waiting: bool, cx: &mut Context<Client>) -> AnyElement {
    let ready = nm::can_create_group(view.new_message_picked.len(), waiting);
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(t::TEXT_SM))
                .child(nm::NAME_AND_PICTURE)
                .child(
                    div()
                        .text_color(rgb(t::MUTED))
                        .child(format!("\u{b7} {}", nm::OPTIONAL)),
                ),
        )
        .child(
            ui::button("nm-create", ui::Tone::Primary, ui::Size::Medium)
                .flex_none()
                .when(!ready, |d| d.opacity(0.5))
                .child(if waiting { nm::CREATING_LABEL } else { nm::CREATE_LABEL })
                .when(ready, |d| {
                    d.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.create_group();
                            cx.notify();
                        }),
                    )
                }),
        )
        .into_any_element()
}

/// `before`: every conversation that server had sent before the create went
/// out, so the answer can be told from what was already there.
pub fn conversations_on(host: &str) -> BTreeSet<String> {
    crate::dm_feeds::store()
        .all()
        .iter()
        .filter(|e| e.host == host)
        .map(|e| e.conversation.conversation_id.clone())
        .collect()
}
