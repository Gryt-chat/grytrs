use std::collections::BTreeSet;

use gpui::{div, img, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use crate::theme::rgb;

use gryt_core::new_message::{self as nm, Candidate, Mode};

use crate::composer::Composer;
use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

const CARD: f32 = 440.0;
const FACE: f32 = 32.0;
const LIST_MAX: f32 = 320.0;

fn people_on(view: &Shared) -> nm::ServerPeople {
    nm::ServerPeople {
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
        can_message: view.permissions.iter().any(|p| p == "send_direct_messages")
            && !crate::dm_feeds::store().dms_off(&view.host),
        can_group: view.permissions.iter().any(|p| p == "create_groups"),
        reachable: view.reachable.clone(),
    }
}

fn people(view: &Shared, servers: &[crate::Server], active: &std::sync::Arc<std::sync::Mutex<Shared>>) -> Vec<nm::ServerPeople> {
    let mut all = vec![people_on(view)];
    for server in servers.iter().filter(|s| !std::sync::Arc::ptr_eq(&s.shared, active)) {
        let other = server.shared.lock().expect("ui state");
        if other.status == "joined" {
            all.push(people_on(&other));
        }
    }
    all
}

pub fn dialog(
    view: &Shared,
    servers_all: &[crate::Server],
    active: &std::sync::Arc<std::sync::Mutex<Shared>>,
    find: &Entity<Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.new_message_open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_new_message());
    let mode = view.new_message_mode;
    let servers = people(view, servers_all, active);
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
        .child(field(view, &everyone, find, cx))
        .child(list(view, &servers, &shown, mode, waiting, cx));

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
        let _ = (can_message_somewhere, &everyone);
    }
    card = card.child(body);

    if mode == Mode::Group {
        card = card.child(footer(view, waiting, cx));
    }

    Some(
        crate::ui::backdrop("new-message-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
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

fn tabs(mode: Mode, waiting: bool, cx: &mut Context<Client>) -> AnyElement {
    let tab = |id: &'static str, label: &'static str, which: Mode, cx: &mut Context<Client>| {
        crate::ui::tab(id, label, mode == which)
            .flex_1()
            .when(waiting, |d| d.opacity(0.5))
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
    crate::ui::tab_list()
        .w_full()
        .child(tab("nm-tab-message", "Message", Mode::Message, cx))
        .child(tab("nm-tab-group", "Group", Mode::Group, cx))
        .into_any_element()
}

fn field(view: &Shared, everyone: &[Candidate], find: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    if find.read(cx).text() != view.new_message_query {
        let query = view.new_message_query.clone();
        find.update(cx, |f, cx| f.set_text_quietly(query, cx));
    }
    let focus = find.read(cx).focus_handle.clone();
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
    div()
        .on_action(cx.listener(|this, _: &crate::composer::Backspace, _, cx| {
            this.unpick_last_new_message();
            cx.notify();
        }))
        .cursor(gpui::CursorStyle::IBeam)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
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
            div()
                .flex_1()
                .min_w(px(96.0))
                .px_1()
                .py_1()
                .text_size(px(t::TEXT_SM))
                .child(find.clone()),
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
    servers: &[nm::ServerPeople],
    shown: &[Candidate],
    mode: Mode,
    waiting: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    if shown.is_empty() {
        let everyone = nm::candidates_for(servers, mode);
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

pub fn conversations_on(host: &str) -> BTreeSet<String> {
    crate::dm_feeds::store()
        .all()
        .iter()
        .filter(|e| e.host == host)
        .map(|e| e.conversation.conversation_id.clone())
        .collect()
}
