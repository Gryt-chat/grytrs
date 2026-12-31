use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::rgb;

use gryt_core::forum::{self, Filter, Topic};
use gryt_core::forum_tags::Tag;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

pub use gryt_session::state::Forum as State;

thread_local! {
    static LIST: gpui::ScrollHandle = gpui::ScrollHandle::new();
    static LAID: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

pub fn near_end() -> bool {
    LIST.with(|l| forum::near_end(-f32::from(l.offset().y), f32::from(l.max_offset().y)))
}

pub fn too_short() -> bool {
    LIST.with(|l| forum::too_short(f32::from(l.bounds().size.height), f32::from(l.max_offset().y)))
}

// The scroll handle holds last frame's layout, so it only speaks for the rows drawn then.
fn fill(state: &State, rows: usize, cx: &mut Context<Client>) {
    let drawn = (!state.loading).then_some(rows);
    if LAID.with(|l| l.replace(drawn)) != drawn {
        crate::wake();
    } else if drawn.is_some() && state.has_older && !state.loading_older && state.error.is_none() && too_short() {
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, _| this.fill_forum());
        })
        .detach();
    }
}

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
        .child(div().child(count.to_string()))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.set_forum_filter(which);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn row(n: usize, topic: &Topic, waiting: (usize, usize), palette: &[Tag], now_ms: i64, cx: &mut Context<Client>) -> AnyElement {
    let id = topic.thread_id.clone();
    let indicator = gryt_core::unread::indicator(waiting.0, waiting.1);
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
        "solved" => Some((tr("Solved"), icons::CHECK_BOLD, t::SUCCESS_6, t::SUCCESS_3, t::SUCCESS_11)),
        "closed" => Some((
            tr("Closed"),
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
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .children(indicator.map(|(count, named)| ui::badge(count, named)))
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
                })),
        )
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.open_topic(&id);
                cx.notify();
            }),
        )
        .into_any_element()
}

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
                .child(crate::ui::lift(tr("New topic")))
                .on_release(
                    cx.listener(|this, _, window, cx| {
                        this.open_new_topic(window, cx);
                        cx.notify();
                    }),
                )
        }))
        .children((!may_post).then(|| {
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(tr("You can read this forum but not post in it."))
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
                    .on_release(
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_forum_tag(&id);
                            cx.notify();
                        }),
                    )
            }))
    });

    fill(state, rows.len(), cx);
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
                .track_scroll(&LIST.with(|l| l.clone()))
                .on_scroll(cx.listener(|this, _, _, cx| {
                    this.forum_scrolled();
                    cx.notify();
                }))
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
                        .child(tr("Loading topics\u{2026}"))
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
                            tr("No topics yet. Start the first one.")
                        } else {
                            tr("Nothing matches this filter.")
                        }))
                }))
                .children((!state.loading).then(|| {
                    div().flex().flex_col().children(
                        rows.into_iter()
                            .enumerate()
                            .map(|(n, topic)| {
                                let count = |m: &std::collections::HashMap<String, (String, usize)>| m.get(&topic.thread_id).map_or(0, |(_, k)| *k);
                                row(n, topic, (count(&view.thread_unread), count(&view.thread_mentions)), palette, now_ms, cx)
                            }),
                    )
                }))
                .children((!state.loading && state.loading_older).then(|| {
                    div()
                        .flex()
                        .justify_center()
                        .py_2()
                        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Loading more topics\u{2026}")))
                })),
        )
        .into_any_element()
}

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
                        .child(tr("New topic")),
                )
                .child(
                    ui::icon_button("forum-close", Tone::Ghost, Size::XSmall)
                        .aria_label(tr("Close"))
                        .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                        .on_release(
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
                .child(crate::create_channel::field_label(tr("Tags"), false))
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
                                .on_release(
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
                    .child(crate::ui::lift(tr("Cancel")))
                    .on_release(
                        cx.listener(|this, _, window, cx| {
                            this.close_new_topic(window, cx);
                            cx.notify();
                        }),
                    ),
            )
            .child(
                ui::button("forum-post", Tone::Primary, Size::Small)
                    .map(|b| if !ready { crate::ui::off(b) } else { b })
                    .child(if state.creating {
                        tr("Creating\u{2026}")
                    } else {
                        tr("Create topic")
                    })
                    .on_release(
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
        crate::ui::scrim("forum-backdrop")
            .child(card)
            .into_any_element(),
    )
}
