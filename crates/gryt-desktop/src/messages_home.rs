//! `MessagesHome.tsx`: the messages space with no conversation open.
//!
//! Your friends, where they are, and the two ways to start something. Only
//! friends this device added, which is `friend_list.rs`'s book rather than
//! whatever the server lists.
//!
//! `padding: 48px 56px` and `gap-9` down the page. The heading is 28px at
//! weight 700 with `-0.015em`, the summary under it at 15px in
//! `--gryt-neutral-11`, both inside a `max-w-[560px]`. Then the two large
//! buttons at `gap-2.5`, then up to three sections — In voice, Online,
//! Offline — each a 13px bold `--gryt-neutral-11` heading with its count
//! beside it in `--gryt-muted`, over a wrapping row at `gap-2.5`.
//!
//! A mini card is 172x76 on `--gryt-neutral-3` at `--gryt-radius-lg`, with a
//! 44px face, the name at 15px bold, one status line, and the ⋯ in the top
//! right. A voice tile is 260px wide at `p-3`: the server mark, the channel
//! name with its speaker, the server under it, a Join button, then a row per
//! person at 28px.
//!
//! Two gaps. The ⋯ opens a `Menu` there with Message, Call and Open card;
//! here it opens the card this client draws, since `callRequest` has no row
//! yet. And a mini card's face is a letter on their own colour rather than
//! the owl, the same stand-in every other list uses.

use std::collections::BTreeMap;

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::messages_home::{self as home, Line, Where};

use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

const CARD_W: f32 = 172.0;
const CARD_H: f32 = 76.0;
const TILE_W: f32 = 260.0;

#[derive(Debug, Clone)]
struct Friend {
    host: String,
    server_user_id: String,
    name: String,
    /// `None` when the member list on that server is not carrying them.
    status: Option<String>,
    game: Option<String>,
    /// `server:clients`, which is the one place that says *which* channel.
    voice_channel_id: Option<String>,
}

/// Only confirmed friends, the way `useAllFriends` filters on `p.confirmed`.
fn friends(view: &Shared) -> Vec<Friend> {
    let (_, _, confirmed) = crate::friends::store().groups();
    let mut out: Vec<Friend> = confirmed
        .iter()
        .map(|e| {
            let member = (view.host == e.host)
                .then(|| {
                    view.members
                        .iter()
                        .find(|m| m.id == e.person.server_user_id)
                })
                .flatten();
            Friend {
                host: e.host.clone(),
                server_user_id: e.person.server_user_id.clone(),
                name: gryt_core::friend_list::row_name(
                    member.map(|m| m.name.as_str()),
                    e.person.nickname.as_deref(),
                ),
                status: member.map(|m| m.presence.clone()),
                game: member.and_then(|m| m.activity.clone()),
                voice_channel_id: view
                    .clients
                    .iter()
                    .find(|c| c.server_user_id == e.person.server_user_id)
                    .map(|c| c.voice_channel_id.clone())
                    .filter(|c| !c.is_empty()),
            }
        })
        .collect();
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

pub fn pane(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let all = friends(view);
    let place = |f: &Friend| {
        home::placement(f.status.as_deref(), f.voice_channel_id.as_deref())
    };
    let in_voice: Vec<&Friend> = all.iter().filter(|f| place(f) == Where::InVoice).collect();
    let online: Vec<&Friend> = all.iter().filter(|f| place(f) == Where::Online).collect();
    let offline: Vec<&Friend> = all.iter().filter(|f| place(f) == Where::Offline).collect();

    // One tile per channel, since friends in the same one are one place to go.
    let mut rooms: BTreeMap<(String, String), Vec<&Friend>> = BTreeMap::new();
    for f in &in_voice {
        let Some(channel) = f.voice_channel_id.clone() else { continue };
        rooms.entry((f.host.clone(), channel)).or_default().push(f);
    }

    let waiting: Vec<String> = crate::dm_feeds::store()
        .all()
        .iter()
        .filter(|e| {
            view.unread
                .get(&e.conversation.conversation_id)
                .copied()
                .unwrap_or(0)
                > 0
        })
        .map(|e| {
            home::waiting_name(
                e.conversation.is_group(),
                &gryt_core::dm::conversation_title(&e.conversation),
            )
        })
        .collect();

    let mut body = div()
        .id("messages-home")
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(36.0))
        .overflow_y_scroll()
        .pt(px(48.0))
        .pb(px(48.0))
        .px(px(56.0))
        .child(
            div()
                .flex()
                .flex_col()
                .max_w(px(560.0))
                .gap_2()
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::TEXT))
                        .child(home::TITLE),
                )
                .child(
                    div()
                        .text_size(px(15.0))
                        .line_height(px(15.0 * 1.5))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(home::summary(
                            all.len(),
                            in_voice.len(),
                            online.len(),
                            &waiting,
                        )),
                ),
        )
        .child(buttons(cx));

    if !rooms.is_empty() {
        body = body.child(section(
            home::IN_VOICE,
            in_voice.len(),
            rooms
                .iter()
                .map(|((host, channel), people)| {
                    voice_tile(view, host, channel, people, cx)
                })
                .collect(),
        ));
    }
    if !online.is_empty() {
        body = body.child(section(
            home::ONLINE,
            online.len(),
            online.iter().map(|f| mini_card(view, f, cx)).collect(),
        ));
    }
    if !offline.is_empty() {
        body = body.child(section(
            home::OFFLINE,
            offline.len(),
            offline.iter().map(|f| mini_card(view, f, cx)).collect(),
        ));
    }
    body.into_any_element()
}

fn buttons(cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap(px(10.0))
        .child(
            ui::button("home-new", ui::Tone::Primary, ui::Size::Large)
                .flex_none()
                .gap_2()
                .child(icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 18.0, t::ON_ACCENT))
                .child(crate::ui::lift(home::NEW_MESSAGE))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_new_message();
                        cx.notify();
                    }),
                ),
        )
        .child(
            ui::button("home-search", ui::Tone::Ghost, ui::Size::Large)
                .flex_none()
                .gap_2()
                .border_1()
                .border_color(rgb(t::BORDER))
                .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 18.0, t::TEXT))
                .child(crate::ui::lift(home::SEARCH_MESSAGES))
                .child(
                    // `kbd`: the shortcut, in a pill.
                    div()
                        .rounded(px(t::radius_full()))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .bg(rgb(t::NEUTRAL_4))
                        .px(px(6.0))
                        .text_size(px(11.0))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(home::search_shortcut(cfg!(target_os = "macos"))),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_panel(crate::Panel::Search);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn section(title: &str, count: usize, items: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px(px(2.0))
                .text_size(px(13.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::NEUTRAL_11))
                .child(title.to_string())
                .child(
                    div()
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(rgb(t::MUTED))
                        .child(count.to_string()),
                ),
        )
        .child(div().flex().flex_wrap().gap(px(10.0)).children(items))
        .into_any_element()
}

/// The avatar with its presence dot, cut out of whatever it sits on. Offline
/// draws the face at 40%, which is how the Offline section reads as quiet
/// without a second colour.
fn face(view: &Shared, f: &Friend, size: f32, ring: u32) -> AnyElement {
    let offline = f.status.as_deref().is_none_or(|s| s == "offline");
    let disc = match crate::owls::designed_for(&f.name, view.worn_of(&f.server_user_id))
        .or_else(|| view.avatar_url(&f.server_user_id).and_then(|url| images::cache().get(&url)))
    {
        Some(image) => img(image)
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .when(offline, |d| d.opacity(0.4))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .bg(rgb(t::tile_colour(&f.server_user_id)))
            .when(offline, |d| d.opacity(0.4))
            .text_size(px(size * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(&f.name))
            .into_any_element(),
    };
    let dot = (size / 4.4).round().max(9.0);
    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc)
        .children(f.status.clone().map(|s| {
            div()
                .absolute()
                .right(px(-1.0))
                .bottom(px(-1.0))
                .p(px(2.5))
                .rounded_full()
                .bg(rgb(ring))
                .child(
                    div()
                        .size(px(dot))
                        .rounded(px(dot / 2.0))
                        .bg(rgb(t::presence_colour(&s))),
                )
        }))
        .into_any_element()
}

fn mini_card(view: &Shared, f: &Friend, cx: &mut Context<Client>) -> AnyElement {
    let label = f.status.as_deref().map(|s| t::presence_label(s).to_string());
    let (text, colour) = match home::status_line(
        f.status.as_deref(),
        label.as_deref(),
        f.game.as_deref(),
    ) {
        Line::Offline => (home::OFFLINE.to_string(), t::NEUTRAL_9),
        Line::Playing(game) => (game, t::SECONDARY_9),
        Line::Status(s) => (
            s,
            t::presence_colour(f.status.as_deref().unwrap_or_default()),
        ),
    };
    let id = f.server_user_id.clone();

    div()
        .id(gpui::SharedString::from(format!("home-card-{}", f.server_user_id)))
        .relative()
        .flex()
        .items_center()
        .gap_3()
        .h(px(CARD_H))
        .w(px(CARD_W))
        .flex_none()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        .px_3()
        .cursor_pointer()
        .text_color(rgb(t::TEXT))
        .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
        .child(face(view, f, 44.0, t::NEUTRAL_3))
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(15.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(emoji::shortcodes(&f.name).to_string()),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_XS))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(colour))
                        .child(text),
                ),
        )
        .child(
            // The ⋯ says a click opens a menu. `Menu` there carries Message,
            // Call and Open card; the card is what this client has.
            div()
                .absolute()
                .right(px(6.0))
                .top(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .size(px(24.0))
                .rounded(px(t::radius_full()))
                .child(icons::icon(icons::DOTS_THREE_BOLD, 16.0, t::MUTED)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.toggle_card(&id);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn voice_tile(
    view: &Shared,
    host: &str,
    channel_id: &str,
    people: &[&Friend],
    cx: &mut Context<Client>,
) -> AnyElement {
    let channel = view
        .channels
        .iter()
        .find(|c| c.id == channel_id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| home::VOICE_FALLBACK.to_string());
    let server = crate::dm_feeds::store().name(host);
    let join = channel_id.to_string();

    div()
        .flex()
        .flex_none()
        .flex_col()
        .w(px(TILE_W))
        .gap_3()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        .p_3()
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap_2()
                .child(
                    // `ServerMark` at 24px, radius `--gryt-radius-md * 0.75`.
                    div()
                        .flex_none()
                        .size(px(24.0))
                        .rounded(px(t::radius_md() * 0.75))
                        .bg(rgb(t::tile_colour(&server))),
                )
                .child(
                    div()
                        .flex()
                        .min_w(px(0.0))
                        .flex_1()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(t::TEXT_SM))
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(icons::icon(icons::SPEAKER_HIGH_FILL, 14.0, t::ACCENT))
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(channel),
                                ),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(server.clone()),
                        ),
                )
                .child(
                    ui::button(
                        gpui::SharedString::from(format!("home-join-{channel_id}")),
                        ui::Tone::Neutral,
                        ui::Size::Small,
                    )
                    .flex_none()
                    .child(crate::ui::lift(home::JOIN))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.join_voice(&join.clone());
                            cx.notify();
                        }),
                    ),
                ),
        )
        .child(
            // A row each, so two games, one game or none all read the same
            // way. No speaking ring: you cannot hear a channel you are not in.
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(
                    people
                        .iter()
                        .map(|f| {
                            div()
                                .flex()
                                .min_w(px(0.0))
                                .items_center()
                                .gap(px(10.0))
                                .child(face(view, f, 28.0, t::NEUTRAL_3))
                                .child(
                                    div()
                                        .flex()
                                        .min_w(px(0.0))
                                        .flex_col()
                                        .child(
                                            div()
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .text_size(px(13.0))
                                                .font_family(t::font_body_semibold())
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(emoji::shortcodes(&f.name).to_string()),
                                        )
                                        .children(f.game.clone().map(|g| {
                                            div()
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .text_size(px(t::TEXT_XS))
                                                .text_color(rgb(t::SECONDARY_9))
                                                .child(g)
                                        })),
                                )
                                .into_any_element()
                        })
                        .collect::<Vec<_>>(),
                ),
        )
        .into_any_element()
}
