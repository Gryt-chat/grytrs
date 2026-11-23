//! `ForumView`: the topic index a forum channel draws instead of a stream,
//! with its filter bar, its tag row, the rows themselves, and the New topic
//! dialog.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::forum::{self, Filter, Topic};
use gryt_core::forum_tags::Tag;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

/// What the view is holding between frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub topics: Vec<Topic>,
    pub loading: bool,
    pub filter: Filter,
    /// The tags the row of chips has picked, which narrow whatever the
    /// filter left.
    pub picked: Vec<String>,
    /// The New topic dialog.
    pub composing: bool,
    pub creating: bool,
    pub error: Option<String>,
    /// The tags picked for the topic being written, which are not the ones
    /// filtering the list.
    pub new_tags: Vec<String>,
}

/// `Toggle` in a `ToggleGroup`: a pill with the count beside the word at 70%.
fn filter_button(n: usize, which: Filter, on: bool, count: usize, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(("forum-filter", n as u64))
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(if on { t::ACCENT_6 } else { t::BORDER }))
        .bg(rgb(if on { t::ACCENT_3 } else { t::SURFACE_RAISED }))
        .cursor_pointer()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(if on { t::ACCENT_11 } else { t::TEXT }))
        .child(which.label())
        .child(div().opacity(0.7).child(count.to_string()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.set_forum_filter(which);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// One row: the title, its tags, who and when on the left, and its state on
/// the right.
fn row(n: usize, topic: &Topic, palette: &[Tag], now_ms: i64, cx: &mut Context<Client>) -> AnyElement {
    let id = topic.thread_id.clone();
    let when = topic
        .last_message_at
        .as_deref()
        .and_then(gryt_core::protocol::iso_to_ms)
        .and_then(|ms| forum::relative_time(ms, now_ms))
        .unwrap_or_default();
    let line = forum::row_line(topic);
    let mine: Vec<&Tag> = topic
        .tags
        .iter()
        .filter_map(|id| palette.iter().find(|t| t.id == *id))
        .collect();

    let state = match topic.status.as_str() {
        "solved" => Some(("Solved", icons::CHECK_BOLD, t::SUCCESS_6, t::SUCCESS_3, t::SUCCESS_11)),
        "closed" => Some((
            "Closed",
            icons::LOCK_SIMPLE_FILL,
            t::BORDER,
            t::SURFACE_RAISED,
            t::TEXT,
        )),
        _ => None,
    };

    div()
        .id(("forum-row", n as u64))
        .flex()
        .items_center()
        .gap_4()
        .w_full()
        .px(px(4.0))
        .py(px(11.0))
        .border_b_1()
        .border_color(rgb(t::NEUTRAL_3))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_3)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(4.0))
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(14.5))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::NEUTRAL_12))
                        .child(
                            crate::emoji::shortcodes(&forum::row_title(topic)).into_owned(),
                        ),
                )
                .children((!mine.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .children(mine.into_iter().map(|tag| crate::forum_tags::chip(tag, false)))
                }))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .text_color(rgb(t::NEUTRAL_10))
                        .child(line)
                        .children((!when.is_empty()).then(|| div().child(format!("\u{b7} {when}")))),
                ),
        )
        .children(state.map(|(word, glyph, border, fill, ink)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(2.0))
                .rounded(px(t::radius_control()))
                .border_1()
                .border_color(rgb(border))
                .bg(rgb(fill))
                .whitespace_nowrap()
                .text_size(px(11.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(ink))
                .child(icons::icon(glyph, 11.0, ink))
                .child(word)
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.open_topic(&id);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// The whole view, in place of the message stream.
pub fn view(
    view: &Shared,
    palette: &[Tag],
    now_ms: i64,
    may_post: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let state = &view.forum;
    let me = view.me.clone();
    let rows = forum::shown(&state.topics, state.filter, &me, &state.picked);

    let bar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .pb_3()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .children(forum::FILTERS.iter().enumerate().map(|(n, which)| {
            filter_button(
                n,
                *which,
                state.filter == *which,
                forum::count(&state.topics, *which, &me),
                cx,
            )
        }))
        .child(div().flex_1())
        .children(may_post.then(|| {
            ui::button("forum-new", Tone::Primary, Size::Small)
                .child(icons::icon(icons::PLUS_REGULAR, 14.0, t::ON_ACCENT))
                .child(crate::ui::lift("New topic"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.open_new_topic(window, cx);
                        cx.notify();
                    }),
                )
        }))
        // Said in place of New topic, for somebody who may not post here.
        .children((!may_post).then(|| {
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child("You can read this forum but not post in it.")
        }));

    let tags = (!palette.is_empty()).then(|| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(7.0))
            .pt(px(10.0))
            .pb_3()
            .border_b_1()
            .border_color(rgb(t::NEUTRAL_3))
            .children(palette.iter().enumerate().map(|(n, tag)| {
                let on = state.picked.iter().any(|id| *id == tag.id);
                let id = tag.id.clone();
                div()
                    .id(("forum-tag", n as u64))
                    .cursor_pointer()
                    .child(crate::forum_tags::chip(tag, on))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_forum_tag(&id);
                            cx.notify();
                        }),
                    )
            }))
    });

    let empty = state.topics.is_empty();
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(bar)
        .children(tags)
        .child(
            div()
                .id("forum-list")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .children(state.loading.then(|| {
                    div()
                        .p_6()
                        .text_size(px(13.0))
                        .text_color(rgb(t::NEUTRAL_10))
                        .child("Loading topics\u{2026}")
                }))
                .children((!state.loading && rows.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .px_6()
                        .py(px(40.0))
                        .text_color(rgb(t::NEUTRAL_10))
                        .child(
                            div()
                                .opacity(0.5)
                                .child(icons::icon(icons::CHATS_TEARDROP_FILL, 28.0, t::NEUTRAL_10)),
                        )
                        .child(div().mt_2().text_size(px(14.0)).child(if empty {
                            "No topics yet. Start the first one."
                        } else {
                            "Nothing matches this filter."
                        }))
                }))
                .children((!state.loading).then(|| {
                    div().flex().flex_col().children(
                        rows.into_iter()
                            .enumerate()
                            .map(|(n, topic)| row(n, topic, palette, now_ms, cx)),
                    )
                })),
        )
        .into_any_element()
}

/// The New topic dialog. A real one: what it replaced was a scrim div with a
/// click-outside check, so it had no focus trap and nothing on Escape.
pub fn composer(
    view: &Shared,
    palette: &[Tag],
    title: &gpui::Entity<crate::composer::Composer>,
    body: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let state = &view.forum;
    if !state.composing {
        return None;
    }
    let typed_title = title.read(cx).text().to_string();
    let typed_body = body.read(cx).text().to_string();
    let over = forum::too_long(&typed_body);
    let ready = forum::can_post(&typed_title, &typed_body, state.creating);
    let said = over.clone().or_else(|| state.error.clone());

    let mut card = div()
        .flex()
        .flex_col()
        .gap_3()
        .w(px(512.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(t::TEXT_BASE))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("New topic"),
                )
                .child(
                    ui::icon_button("forum-close", Tone::Ghost, Size::XSmall)
                        .aria_label("Close")
                        .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.close_new_topic(window, cx);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .child(title.clone())
        .child(body.clone());

    if !palette.is_empty() {
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(crate::create_channel::field_label("Tags", false))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(7.0))
                        .children(palette.iter().enumerate().map(|(n, tag)| {
                            let on = state.new_tags.iter().any(|id| *id == tag.id);
                            let id = tag.id.clone();
                            div()
                                .id(("topic-tag", n as u64))
                                .cursor_pointer()
                                .child(crate::forum_tags::chip(tag, on))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.toggle_new_topic_tag(&id);
                                        cx.notify();
                                    }),
                                )
                        })),
                ),
        );
    }

    if let Some(said) = said {
        // `Alert severity="error"`: danger-3 behind danger-6, danger-11 ink.
        card = card.child(
            div()
                .px_3()
                .py_2()
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::DANGER_6))
                .bg(rgb(t::DANGER_3))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::DANGER_11))
                .child(said),
        );
    }

    card = card.child(
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap_3()
            .child(
                ui::button("forum-cancel", Tone::Neutral, Size::Small)
                    .child(crate::ui::lift("Cancel"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.close_new_topic(window, cx);
                            cx.notify();
                        }),
                    ),
            )
            .child(
                ui::button("forum-post", Tone::Primary, Size::Small)
                    .when(!ready, |d| d.opacity(0.4))
                    .child(if state.creating {
                        "Creating\u{2026}"
                    } else {
                        "Create topic"
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if ready {
                                this.post_topic(cx);
                            }
                            cx.notify();
                        }),
                    ),
            ),
    );

    Some(
        div()
            .id("forum-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .child(card)
            .into_any_element(),
    )
}
