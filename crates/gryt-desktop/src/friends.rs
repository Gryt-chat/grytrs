use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::friend_list::{self as fl, Row};
use gryt_core::lang::tr;
use gryt_core::messages_home::{self as home, Where};

use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

const FACE: f32 = 34.0;

pub use gryt_session::friends::{store, Entry};

fn row_of(view: &Shared, entry: &Entry) -> Row {
    let member = (view.host == entry.host)
        .then(|| view.members.iter().find(|m| m.id == entry.person.server_user_id))
        .flatten();
    Row {
        host: entry.host.clone(),
        server_user_id: entry.person.server_user_id.clone(),
        name: fl::row_name(
            member.map(|m| m.name.as_str()),
            entry.person.nickname.as_deref(),
        ),
        present: member.is_some(),
    }
}

struct Friend {
    row: Row,
    place: Where,
    voice_channel_id: Option<String>,
}

fn friend_of(view: &Shared, entry: &Entry) -> Friend {
    let row = row_of(view, entry);
    let status = (view.host == entry.host).then(|| view.members.iter().find(|m| m.id == row.server_user_id)).flatten().map(|m| m.presence.as_str());
    let voice_channel_id = view.clients.iter().find(|c| c.server_user_id == row.server_user_id).map(|c| c.voice_channel_id.clone()).filter(|c| !c.is_empty());
    Friend { place: home::placement(status, voice_channel_id.as_deref()), row, voice_channel_id }
}

pub fn sections(view: &Shared, mut body: gpui::Stateful<gpui::Div>, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let (incoming, unconfirmed, friends) = store().groups();
    if incoming.is_empty() && unconfirmed.is_empty() && friends.is_empty() {
        return body.child(div().p_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(fl::EMPTY_NOTE));
    }
    let rows = |entries: &[Entry]| {
        let mut out: Vec<Row> = entries.iter().map(|e| row_of(view, e)).collect();
        fl::by_name(&mut out);
        out
    };
    let (shown_incoming, shown_unconfirmed) = (rows(&incoming), rows(&unconfirmed));
    let clashing = fl::clashes(&rows(&friends));
    let mut friends: Vec<Friend> = friends.iter().map(|e| friend_of(view, e)).collect();
    friends.sort_by_key(|f| f.row.name.to_lowercase());

    let requests = shown_incoming.len() + shown_unconfirmed.len();
    if requests > 0 && t::cupertino() {
        body = body.child(heading("Requests", requests)).child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(14.0))
                .children((!shown_incoming.is_empty()).then(|| {
                    inset_group(shown_incoming.iter().map(|r| inset_row(view, r, true, cx)).collect(), None)
                }))
                .children((!shown_unconfirmed.is_empty()).then(|| {
                    inset_group(
                        shown_unconfirmed.iter().map(|r| inset_row(view, r, false, cx)).collect(),
                        Some(fl::UNCONFIRMED_LINE),
                    )
                })),
        );
    } else if requests > 0 {
        body = body
            .child(heading("Requests", requests))
            .children(
                shown_incoming
                    .iter()
                    .map(|r| request(view, r, fl::WANTS_LINE, true, cx))
                    .collect::<Vec<_>>(),
            )
            .children(
                shown_unconfirmed
                    .iter()
                    .map(|r| request(view, r, fl::UNCONFIRMED_LINE, false, cx))
                    .collect::<Vec<_>>(),
            );
    }

    let mut rooms: std::collections::BTreeMap<(&str, &str), Vec<&Row>> = Default::default();
    for f in &friends {
        if let (Where::InVoice, Some(channel)) = (f.place, f.voice_channel_id.as_deref()) {
            rooms.entry((f.row.host.as_str(), channel)).or_default().push(&f.row);
        }
    }
    if !rooms.is_empty() {
        body = body.child(heading(tr(home::IN_VOICE), rooms.values().map(Vec::len).sum())).children(rooms.iter().map(|((host, channel), people)| room(view, host, channel, people, cx)).collect::<Vec<_>>());
    }
    for (label, place) in [(tr(home::ONLINE), Where::Online), (tr(home::OFFLINE), Where::Offline)] {
        let here: Vec<&Row> = friends.iter().filter(|f| f.place == place).map(|f| &f.row).collect();
        if here.is_empty() {
            continue;
        }
        body = body.child(heading(label, here.len()));
        let mut line = |r: &&Row| {
            let (server, clash) = (crate::dm_feeds::store().name(&r.host), clashing.contains(&r.name));
            if t::cupertino() { inset_friend(view, r, &server, clash, cx) } else { friend(view, r, &server, clash, cx) }
        };
        let rows: Vec<AnyElement> = here.iter().map(&mut line).collect();
        body = if t::cupertino() { body.child(inset_group(rows, None)) } else { body.children(rows) };
    }
    body
}

fn room(view: &Shared, host: &str, channel_id: &str, people: &[&Row], cx: &mut Context<Client>) -> AnyElement {
    let channel = view.channels.iter().find(|c| c.id == channel_id).map_or_else(|| tr(home::VOICE_FALLBACK).to_string(), |c| emoji::shortcodes(&c.name).into_owned());
    let join = channel_id.to_string();
    let line = || div().overflow_hidden().text_ellipsis().whitespace_nowrap();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .p(px(10.0))
        .mb_1()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_4))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(line().text_size(px(14.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(channel))
                .child(line().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(crate::dm_feeds::store().name(host)))
                .child(div().flex().mt(px(6.0)).children(people.iter().take(6).map(|r| div().flex_none().mr(px(-7.0)).p(px(2.0)).rounded_full().bg(rgb(t::NEUTRAL_4)).child(disc(view, r, 26.0))))),
        )
        .child(ui::button(gpui::SharedString::from(format!("home-join-{channel_id}")), ui::Tone::Neutral, ui::Size::Small).flex_none().child(ui::lift(tr(home::JOIN))).on_release(cx.listener(move |this, _, _, cx| {
            this.join_voice(&join);
            cx.notify();
        })))
        .into_any_element()
}

fn heading(title: &str, count: usize) -> AnyElement {
    if t::cupertino() {
        return div()
            .flex()
            .flex_none()
            .items_end()
            .px(px(10.0))
            .pt(px(16.0))
            .pb(px(8.0))
            .child(
                div()
                    .text_size(px(17.0))
                    .line_height(px(22.0))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(t::TEXT))
                    .child(title.to_string()),
            )
            .child(
                div().ml_auto().text_size(px(13.0)).line_height(px(18.0)).text_color(rgb(t::MUTED)).child(count.to_string()),
            )
            .into_any_element();
    }
    div()
        .flex()
        .flex_none()
        .px(px(10.0))
        .pb_1()
        .pt_3()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::MUTED))
        .child(title.to_string())
        .child(div().ml_auto().child(count.to_string()))
        .into_any_element()
}

fn face(view: &Shared, r: &Row) -> AnyElement {
    face_at(view, r, FACE)
}

// The friend list carries no pictures, so this borrows one from the member list or a DM with them.
fn picture(view: &Shared, r: &Row) -> Option<std::sync::Arc<gpui::Image>> {
    if view.host == r.host {
        let worn = view.worn_of(&r.server_user_id);
        return crate::owls::designed_for(&r.name, worn)
            .or_else(|| view.avatar_url(&r.server_user_id).and_then(|url| images::cache().get(&url)));
    }
    let other = crate::dm_feeds::store()
        .for_host(&r.host)
        .into_iter()
        .filter_map(|c| c.other)
        .find(|o| o.server_user_id == r.server_user_id);
    let (file, worn) = other.map(|o| (o.avatar_file_id, o.avatar_worn)).unwrap_or_default();
    crate::owls::designed_for(&r.name, worn.as_deref())
        .or_else(|| file.as_deref().and_then(|f| crate::file_url_on(view, &r.host, f, true)).and_then(|url| images::cache().get(&url)))
}

pub(crate) fn server_mark(host: &str, server_name: &str, size: f32) -> AnyElement {
    let icon = crate::server_icon_for(host).unwrap_or_else(|| crate::owls::for_server(server_name));
    img(icon).flex_none().size(px(size)).rounded(px(size / 3.0)).into_any_element()
}

fn disc(view: &Shared, r: &Row, side: f32) -> AnyElement {
    match picture(view, r) {
        Some(image) => img(image)
            .flex_none()
            .size(px(side))
            .rounded(px(side / 2.0))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(side))
            .rounded(px(side / 2.0))
            .bg(rgb(t::tile_colour(&r.server_user_id)))
            .text_size(px(side * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(&r.name))
            .into_any_element(),
    }
}

fn face_at(view: &Shared, r: &Row, side: f32) -> AnyElement {
    let presence = (view.host == r.host)
        .then(|| {
            view.members
                .iter()
                .find(|m| m.id == r.server_user_id)
                .map(|m| m.presence.clone())
        })
        .flatten();
    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc(view, r, side))
        .children(presence.map(|p| {
            div()
                .absolute()
                .right(px(-1.0))
                .bottom(px(-1.0))
                .p(px(2.0))
                .rounded_full()
                .bg(rgb(t::NEUTRAL_2))
                .child(
                    div()
                        .size(px(9.0))
                        .rounded(px(4.5))
                        .bg(rgb(t::presence_colour(&p))),
                )
        }))
        .into_any_element()
}

pub(crate) fn who(view: &Shared, r: &Row, server_name: &str) -> AnyElement {
    div()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap(px(10.0))
        .child(face(view, r))
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(server_mark(&r.host, server_name, 14.0))
                        .child(server_name.to_string()),
                ),
        )
        .into_any_element()
}

fn request(view: &Shared, r: &Row, line: &str, asking: bool, cx: &mut Context<Client>) -> AnyElement {
    let server_name = crate::dm_feeds::store().name(&r.host);
    let indent = px(44.0);

    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        .rounded(px(t::radius_lg()))
        .px(px(10.0))
        .py_2()
        .child(who_for_request(view, r, &server_name, cx))
        .child(
            div()
                .pl(indent)
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::NEUTRAL_11))
                .child(line.to_string()),
        )
        .child(answers(r, asking, cx).pl(indent))
        .into_any_element()
}

fn answers(r: &Row, asking: bool, cx: &mut Context<Client>) -> gpui::Div {
    let (yes, no) = if asking { ("Accept", "Decline") } else { ("Add", "Remove") };
    let yes_args = (r.host.clone(), r.server_user_id.clone(), asking);
    let no_args = (r.host.clone(), r.server_user_id.clone(), asking);
    div()
        .flex()
        .gap(px(6.0))
        .when(t::cupertino(), |d| d.flex_row_reverse())
        .child(
            ui::button(
                gpui::SharedString::from(format!("friend-yes-{}", r.server_user_id)),
                ui::Tone::Primary,
                ui::Size::XSmall,
            )
            .flex_none()
            .child(crate::ui::lift(yes))
            .on_release(
                cx.listener(move |this, _, _, cx| {
                    let (host, id, asking) = yes_args.clone();
                    if asking {
                        this.friend_action(&host, "accept", &id);
                    } else {
                        this.confirm_server_friend(&host, &id);
                    }
                    cx.notify();
                }),
            ),
        )
        .child(
            ui::button(
                gpui::SharedString::from(format!("friend-no-{}", r.server_user_id)),
                if t::cupertino() { ui::Tone::Ghost } else { ui::Tone::Neutral },
                ui::Size::XSmall,
            )
            .flex_none()
            .child(crate::ui::lift(no))
            .on_release(
                cx.listener(move |this, _, _, cx| {
                    let (host, id, asking) = no_args.clone();
                    this.friend_action(
                        &host,
                        if asking { "decline" } else { "remove" },
                        &id,
                    );
                    cx.notify();
                }),
            ),
        )
}

const INSET_FACE: f32 = 40.0;

// Cupertino: an inset grouped list, one compact row each, the explanation once under the group.
fn inset_group(rows: Vec<AnyElement>, footer: Option<&str>) -> AnyElement {
    let ink = if t::is_light() { gpui::black() } else { gpui::white() };
    let mut group = div()
        .flex()
        .flex_col()
        .flex_none()
        .rounded(px(12.0))
        .border_1()
        .border_color(ink.opacity(0.06))
        .bg(ink.opacity(if t::is_light() { 0.03 } else { 0.05 }))
        .overflow_hidden();
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            group = group.child(div().h(px(1.0)).ml(px(20.0 + INSET_FACE)).mr(px(10.0)).bg(ink.opacity(0.1)));
        }
        group = group.child(row);
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .child(group)
        .children(footer.map(|text| {
            div()
                .px(px(10.0))
                .pt(px(6.0))
                .text_size(px(11.0))
                .line_height(px(14.0))
                .text_color(rgb(t::MUTED))
                .child(text.to_string())
        }))
        .into_any_element()
}

fn inset_row(view: &Shared, r: &Row, asking: bool, cx: &mut Context<Client>) -> AnyElement {
    let server_name = crate::dm_feeds::store().name(&r.host);
    let (host, id) = (r.host.clone(), r.server_user_id.clone());
    let line = |size: f32, height: f32| {
        div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(size)).line_height(px(height))
    };
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_h(px(56.0))
        .px(px(10.0))
        .py(px(8.0))
        .child(
            div()
                .id(gpui::SharedString::from(format!("friend-who-{}", r.server_user_id)))
                .relative()
                .child(crate::probe::probe(format!("friend-row:{}", r.server_user_id)))
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .child(face_at(view, r, INSET_FACE))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(
                            line(13.0, 16.0)
                                .font_family(t::font_body_semibold())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(t::TEXT))
                                .child(emoji::shortcodes(&r.name).to_string()),
                        )
                        .child(line(11.0, 14.0).text_color(rgb(t::MUTED)).child(server_name)),
                )
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.open_friend_card(&host, &id);
                    cx.notify();
                })),
        )
        .child(answers(r, asking, cx).flex_none())
        .into_any_element()
}

fn inset_friend(
    view: &Shared,
    r: &Row,
    server_name: &str,
    clashing: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let member = (view.host == r.host)
        .then(|| view.members.iter().find(|m| m.id == r.server_user_id))
        .flatten();
    let label = member.map(|m| t::presence_label(&m.presence).to_string());
    let status = fl::status_line(
        member.map(|m| m.presence.as_str()),
        label.as_deref(),
        member.and_then(|m| m.activity.as_deref()),
        server_name,
        clashing,
    );
    let open = (r.host.clone(), r.server_user_id.clone());
    let menu = (r.host.clone(), r.server_user_id.clone(), r.name.clone());
    let more = menu.clone();
    let line = |size: f32, height: f32| {
        div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(size)).line_height(px(height))
    };
    div()
        .id(gpui::SharedString::from(format!("friend-{}", r.server_user_id)))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                let (host, server_user_id, name) = menu.clone();
                this.open_friend_menu(crate::friend_menu::Open { host, server_user_id, name, at: e.position, kind: crate::friend_menu::Kind::Row });
                cx.notify();
            }),
        )
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_h(px(56.0))
        .px(px(10.0))
        .py(px(8.0))
        .child(face_at(view, r, INSET_FACE))
        .child(
            div()
                .flex()
                .flex_1()
                .flex_col()
                .min_w(px(0.0))
                .child(
                    line(13.0, 16.0)
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(line(11.0, 14.0).text_color(rgb(t::MUTED)).child(status)),
        )
        .child(
            ui::button(
                gpui::SharedString::from(format!("friend-msg-{}", r.server_user_id)),
                ui::Tone::Neutral,
                ui::Size::XSmall,
            )
            .flex_none()
            .child(crate::ui::lift("Message"))
            .on_release(cx.listener(move |this, _, _, cx| {
                let (host, id) = open.clone();
                this.message_person(&host, &id);
                cx.notify();
            })),
        )
        .child(
            ui::icon_button(
                gpui::SharedString::from(format!("friend-more-{}", r.server_user_id)),
                ui::Tone::Ghost,
                ui::Size::Small,
            )
            .aria_label("More")
            .child(icons::icon(icons::DOTS_THREE_BOLD, 16.0, t::MUTED))
            .on_release(cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                let (host, server_user_id, name) = more.clone();
                this.open_friend_menu(crate::friend_menu::Open { host, server_user_id, name, at: e.position, kind: crate::friend_menu::Kind::Row });
                cx.notify();
            })),
        )
        .into_any_element()
}

fn who_for_request(view: &Shared, r: &Row, server_name: &str, cx: &mut Context<Client>) -> AnyElement {
    let (host, id) = (r.host.clone(), r.server_user_id.clone());
    div()
        .id(gpui::SharedString::from(format!("friend-who-{}", r.server_user_id)))
        .relative()
        .child(crate::probe::probe(format!("friend-row:{}", r.server_user_id)))
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap(px(10.0))
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_3)))
        .child(face_at(view, r, FACE))
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(server_mark(&r.host, server_name, 14.0))
                        .child(server_name.to_string()),
                ),
        )
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.open_friend_card(&host, &id);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn friend(
    view: &Shared,
    r: &Row,
    server_name: &str,
    clashing: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let member = (view.host == r.host)
        .then(|| view.members.iter().find(|m| m.id == r.server_user_id))
        .flatten();
    let label = member.map(|m| t::presence_label(&m.presence).to_string());
    let line = fl::status_line(
        member.map(|m| m.presence.as_str()),
        label.as_deref(),
        member.and_then(|m| m.activity.as_deref()),
        server_name,
        clashing,
    );
    let open = (r.host.clone(), r.server_user_id.clone());
    let menu = (r.host.clone(), r.server_user_id.clone(), r.name.clone());

    div()
        .id(gpui::SharedString::from(format!("friend-{}", r.server_user_id)))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                let (host, server_user_id, name) = menu.clone();
                this.open_friend_menu(crate::friend_menu::Open { host, server_user_id, name, at: e.position, kind: crate::friend_menu::Kind::Row });
                cx.notify();
            }),
        )
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .rounded(px(t::radius_md()))
        .px_2()
        .py(px(6.0))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
        .child(face(view, r))
        .child(
            div()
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
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(line),
                ),
        )
        .on_release(cx.listener(move |this, _, _, cx| {
            let (host, id) = open.clone();
            this.message_person(&host, &id);
            cx.notify();
        }))
        .into_any_element()
}
