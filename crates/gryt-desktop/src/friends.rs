use gpui::{div, img, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::friend_list::{self as fl, Row};
use gryt_core::lang::tr;

use crate::{emoji, images, theme as t, ui, Client, Shared};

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

pub struct Friend {
    pub host: String,
    pub id: String,
    pub name: String,
    pub member: Option<crate::Row>,
}

thread_local! {
    static FRIENDS: std::cell::RefCell<Vec<Friend>> = Default::default();
}

fn rank(presence: Option<&str>) -> u8 {
    match presence {
        Some("in_voice") => 0,
        Some("online") => 1,
        Some("afk") => 2,
        _ => 3,
    }
}

// Friends on every server, who's around first.
pub fn note(servers: &[crate::Server]) {
    let mut all: Vec<Friend> = store()
        .groups()
        .2
        .into_iter()
        .map(|e| {
            let id = e.person.server_user_id;
            let member = servers.iter().find(|s| s.host == e.host).and_then(|s| s.shared.lock().expect("ui state").members.iter().find(|m| m.id == id).cloned());
            Friend { name: fl::row_name(member.as_ref().map(|m| m.name.as_str()), e.person.nickname.as_deref()), host: e.host, id, member }
        })
        .collect();
    all.sort_by_key(|f| (rank(f.member.as_ref().map(|m| m.presence.as_str())), f.name.to_lowercase()));
    FRIENDS.with(|f| *f.borrow_mut() = all);
}

pub fn with<T>(f: impl FnOnce(&[Friend]) -> T) -> T {
    FRIENDS.with(|all| f(&all.borrow()))
}

pub fn requests() -> usize {
    let (incoming, unconfirmed, _) = store().groups();
    incoming.len() + unconfirmed.len()
}

pub fn request_rows(view: &Shared, mut body: gpui::Stateful<gpui::Div>, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let (incoming, unconfirmed, _) = store().groups();
    let rows = |entries: &[Entry]| {
        let mut out: Vec<Row> = entries.iter().map(|e| row_of(view, e)).collect();
        fl::by_name(&mut out);
        out
    };
    let (shown_incoming, shown_unconfirmed) = (rows(&incoming), rows(&unconfirmed));
    let requests = shown_incoming.len() + shown_unconfirmed.len();
    if requests == 0 {
        return body.child(div().p_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(fl::NO_REQUESTS)));
    }
    if t::cupertino() {
        body = body.child(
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
                        Some(tr(fl::UNCONFIRMED_LINE)),
                    )
                })),
        );
    } else {
        body = body
            .children(
                shown_incoming
                    .iter()
                    .map(|r| request(view, r, tr(fl::WANTS_LINE), true, cx))
                    .collect::<Vec<_>>(),
            )
            .children(
                shown_unconfirmed
                    .iter()
                    .map(|r| request(view, r, tr(fl::UNCONFIRMED_LINE), false, cx))
                    .collect::<Vec<_>>(),
            );
    }

    body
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
    crate::dm_list::with_dot(disc(view, r, side), presence.as_deref(), t::NEUTRAL_2)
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
    let (yes, no) = if asking { (tr("Accept"), tr("Decline")) } else { (tr("Add"), tr("Remove")) };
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
