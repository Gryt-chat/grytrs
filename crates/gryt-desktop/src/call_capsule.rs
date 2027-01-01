use gryt_core::lang::tr;
use gpui::{div, img, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};

use crate::{images, theme as t, ui, Client, Shared};

const FACE: f32 = 36.0;
const PILE: f32 = 24.0;
const PILE_MAX: usize = 5;

pub fn capsule(live: bool, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .rounded_full()
        .px(px(3.0))
        .py(px(5.0))
        .bg(rgb(if live { t::SUCCESS_3 } else { t::WARNING_3 }))
        .border_1()
        .border_color(rgb(if live { t::SUCCESS_6 } else { t::WARNING_6 }))
        .children(children)
        .into_any_element()
}

pub fn media_button(id: &'static str, glyph: &'static str, live: bool) -> crate::fade::Fade {
    crate::ui::icon_button(id, crate::ui::Tone::Ghost, crate::ui::Size::XSmall)
        .relative()
        .when(live, |d| d.bg(rgb(t::SUCCESS_6)))
        .child(crate::icons::icon(glyph, 16.0, if live { t::SUCCESS_11 } else { t::MUTED }))
}

pub fn capsule_row(live: bool, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded_full()
        .px(px(3.0))
        .py(px(5.0))
        .bg(rgb(if live { t::SUCCESS_3 } else { t::WARNING_3 }))
        .border_1()
        .border_color(rgb(if live { t::SUCCESS_6 } else { t::WARNING_6 }))
        .children(children)
        .into_any_element()
}

fn dm_call(view: &Shared, channel_id: &str) -> Option<gryt_core::dm::Entry> {
    crate::dm_feeds::store().all().iter().find(|e| e.host == view.host && e.conversation.conversation_id == channel_id).cloned()
}

fn disc(image: Option<std::sync::Arc<gpui::Image>>, name: &str, seed: &str) -> AnyElement {
    match image {
        Some(image) => img(image).size_full().rounded_full().into_any_element(),
        None => div().size_full().rounded_full().flex().items_center().justify_center().bg(rgb(t::tile_colour(seed))).text_color(rgb(t::ON_ACCENT)).child(crate::ui::owl_fill(name)).into_any_element(),
    }
}

// A DM's person, a group's faces, or the server's icon filling the circle.
fn face_inner(view: &Shared, channel_id: &str) -> AnyElement {
    match dm_call(view, channel_id) {
        Some(e) if e.conversation.is_group() => crate::group_face::face_on(view, &e.host, &e.conversation, FACE),
        Some(e) => {
            let who = e.conversation.other.clone().unwrap_or_default();
            let image = crate::owls::designed_for(&who.nickname, view.worn_of(&who.server_user_id).or(who.avatar_worn.as_deref()))
                .or_else(|| view.avatar_url(&who.server_user_id).and_then(|url| images::cache().get(&url)))
                .or_else(|| who.avatar_file_id.as_deref().and_then(|f| crate::file_url_on(view, &e.host, f, true)).and_then(|url| images::cache().get(&url)));
            disc(image, &who.nickname, &who.server_user_id)
        }
        None => {
            let name = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
            let icon = crate::server_icon_image(&view.host, view.secure, view.server_icon.as_deref()).unwrap_or_else(|| crate::owls::for_server(&name));
            img(icon).size_full().rounded_full().into_any_element()
        }
    }
}

pub fn face(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let channel_id = view.in_voice.clone()?;
    Some(
        div()
            .id("call-capsule")
            .relative()
            .mb_1()
            .flex_none()
            .size(px(FACE))
            .rounded_full()
            .cursor_pointer()
            .shadow(vec![
                gpui::BoxShadow {
                    color: rgb(t::SUCCESS_9).into(),
                    offset: gpui::point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(4.0),
                    inset: false,
                },
                gpui::BoxShadow {
                    color: rgb(t::SUCCESS_3).into(),
                    offset: gpui::point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(2.0),
                    inset: false,
                },
            ])
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(t::SURFACE_RAISED))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::TEXT))
            .child(face_inner(view, &channel_id))
            .on_hover(cx.listener(|this, on: &bool, _, cx| this.capsule_hover(true, *on, cx)))
            .on_release(
                cx.listener(|this, _, _, cx| {
                    this.back_to_call();
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

pub fn card(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.capsule_card {
        return None;
    }
    let channel_id = view.in_voice.clone()?;
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let dm = dm_call(view, &channel_id);
    let title = match &dm {
        Some(e) => gryt_core::dm::conversation_title(&e.conversation),
        None => view.channels.iter().find(|c| c.id == channel_id).map(|c| c.name.clone()).unwrap_or_else(|| "Voice".into()),
    };
    let kind = match &dm {
        Some(e) if e.conversation.is_group() => tr("Group call"),
        Some(_) => tr("Call"),
        None => tr("Voice"),
    };
    let failed = view.voice_state == gryt_core::voice_lifecycle::Connection::Failed;
    let present = crate::voice_view::in_channel(&view.roster, &channel_id, view.in_voice.as_deref().filter(|_| !failed), &view.me);
    let people: Vec<&crate::Row> = present.iter().filter_map(|id| view.members.iter().find(|m| &m.id == id)).take(PILE_MAX).collect();
    let seconds = gryt_core::call_clock::elapsed(view.call_since, crate::now_ms());

    Some(
        div()
            .id("call-capsule-card")
            .on_hover(cx.listener(|this, on: &bool, _, cx| this.capsule_hover(false, *on, cx)))
            .absolute()
            .left(px(66.0))
            .bottom(px(72.0))
            .flex()
            .w(px(250.0))
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .rounded(px(t::radius_lg()))
            .map(|d| crate::ui::glass_or(d, t::SURFACE, t::BORDER))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_SM))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(t::TEXT))
                            .child(crate::emoji::shortcodes(&title).into_owned()),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(format!("{kind} \u{b7} {server}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(if failed { t::DANGER_11 } else { t::SUCCESS_11 }))
                            .child(if failed {
                                tr(gryt_core::voice_lifecycle::ENGINE_DOWN_SHORT).to_string()
                            } else {
                                gryt_core::call_clock::capsule_line(view.call_since.is_some(), seconds)
                            }),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .flex()
                            .children(people.into_iter().enumerate().map(|(ix, m)| {
                                let disc = div()
                                    .flex_none()
                                    .size(px(PILE))
                                    .rounded_full()
                                    .overflow_hidden()
                                    .ml(px(-6.0))
                                    .border(px(2.0))
                                    .border_color(rgb(t::SURFACE));
                                let _ = ix;
                                match crate::owls::designed_for(&m.name, m.worn.as_deref())
                                    .or_else(|| view.avatar_url(&m.id).and_then(|url| images::cache().get(&url)))
                                {
                                    Some(image) => disc.child(img(image).size_full().rounded_full()),
                                    None => disc
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(rgb(t::tile_colour(&m.id)))
                                        .text_size(px(10.0))
                                        .text_color(rgb(t::ON_ACCENT))
                                        .child(crate::ui::owl_fill(&m.name)),
                                }
                            })),
                    ),
            )
            .child(
                ui::button("capsule-back", ui::Tone::Primary, ui::Size::Small)
                    .flex_none()
                    .child(crate::ui::lift(tr("Back to the call")))
                    .on_release(
                        cx.listener(|this, _, _, cx| {
                            this.back_to_call();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}
