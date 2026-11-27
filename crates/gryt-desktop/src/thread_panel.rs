//! `ThreadPanel`: one message's replies, beside the conversation or over it.
//!
//! The rows are the channel's own `row_of`. The reply box is a composer of the
//! thread's own, so its draft and its sends stay out of the channel's.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::forum_tags::Tag;
use gryt_core::protocol::{Message, Thread};

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

/// `THREAD_PANEL_WIDTH`.
pub const WIDTH: f32 = 380.0;

/// What the panel is holding. One thread at a time, the way one picker is
/// open at a time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Open {
    pub thread: Thread,
    pub root: Option<Message>,
    pub replies: Vec<Message>,
    pub loading: bool,
    pub loading_older: bool,
    pub has_older: bool,
    pub error: Option<String>,
    /// Taking the whole chat pane rather than sitting beside it.
    pub expanded: bool,
}

/// What `chat:send` checks before it takes a reply. Drawing a composer the
/// server will refuse is what GRYT-1389 was about.
pub fn takes_replies(thread: &Thread) -> bool {
    thread.status != "closed" && !thread.locked
}

/// The line under the title: the count, then Solved or Closed.
pub fn subtitle(thread: &Thread) -> (String, Option<(&'static str, u32)>) {
    let n = thread.reply_count;
    let count = format!("{n} {}", if n == 1 { "reply" } else { "replies" });
    let badge = if thread.status == "solved" {
        Some(("Solved", t::ACCENT_11))
    } else if !takes_replies(thread) {
        Some(("Closed", t::NEUTRAL_11))
    } else {
        None
    };
    (count, badge)
}

fn header(open: &Open, beside: bool, cx: &mut Context<Client>) -> AnyElement {
    let thread = &open.thread;
    let (count, badge) = subtitle(thread);
    let title = thread
        .title
        .clone()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Thread".to_string());

    let mut bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .px(px(14.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(rgb(t::NEUTRAL_6));

    // Taking the pane leaves nothing else on screen, so the icon gives way
    // to the way back.
    bar = if beside {
        bar.child(
            div()
                .flex_none()
                .child(icons::icon(icons::CHATS_TEARDROP_FILL, 18.0, t::NEUTRAL_11)),
        )
    } else {
        bar.child(
            ui::icon_button("thread-back", Tone::Ghost, Size::XSmall)
                .aria_label("Back to the conversation")
                .child(icons::icon(icons::CARET_LEFT_BOLD, 16.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.close_thread();
                        cx.notify();
                    }),
                ),
        )
    };

    bar.child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(14.0))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(t::NEUTRAL_12))
                    .child(crate::emoji::shortcodes(&title).into_owned()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(11.0))
                    .text_color(rgb(t::NEUTRAL_10))
                    .child(count)
                    .children(badge.map(|(word, colour)| {
                        div().text_color(rgb(colour)).child(word)
                    })),
            ),
    )
    // Marking something solved is an ordinary action, so it takes the accent;
    // the solved state keeps its own tone on the line above.
    .child(if thread.status == "open" {
        ui::button("thread-solve", Tone::Primary, Size::XSmall)
            .flex_none()
            .whitespace_nowrap()
            .child(icons::icon(icons::CHECK_BOLD, 14.0, t::ON_ACCENT))
            .child(crate::ui::lift("Mark solved"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.set_thread_status("solved");
                    cx.notify();
                }),
            )
    } else {
        ui::button("thread-reopen", Tone::Neutral, Size::XSmall)
            .flex_none()
            .whitespace_nowrap()
            .child(crate::ui::lift("Reopen"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.set_thread_status("open");
                    cx.notify();
                }),
            )
    })
    // Closing was the one status the apps could not set, so the state the
    // panel already drew was reachable by nothing but the API.
    .children((thread.status != "closed").then(|| {
        ui::icon_button("thread-more", Tone::Neutral, Size::XSmall)
            .aria_label("More for this topic")
            .child(icons::icon(icons::DOTS_THREE_VERTICAL_BOLD, 14.0, t::MUTED))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.set_thread_status("closed");
                    cx.notify();
                }),
            )
    }))
    .child(
        ui::icon_button("thread-expand", Tone::Neutral, Size::XSmall)
            .aria_label(if open.expanded { "Back to the small panel" } else { "Expand thread" })
            .child(icons::icon(
                if open.expanded {
                    icons::ARROWS_IN_SIMPLE_BOLD
                } else {
                    icons::ARROWS_OUT_SIMPLE_BOLD
                },
                14.0,
                t::MUTED,
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.toggle_thread_expanded();
                    cx.notify();
                }),
            ),
    )
    .children(beside.then(|| {
        ui::icon_button("thread-close", Tone::Ghost, Size::XSmall)
            .aria_label("Close the thread panel")
            .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_thread();
                    cx.notify();
                }),
            )
    }))
    .into_any_element()
}

/// The tag row, which only a forum thread has. Without a way to set them
/// these are labels rather than dead buttons: a disabled control still takes
/// a tab stop and still announces itself as something you could press.
fn tags(open: &Open, palette: &[Tag], may_set: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    if palette.is_empty() {
        return None;
    }
    let on = open.thread.tags.clone();
    Some(
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(6.0))
            .px(px(14.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(rgb(t::NEUTRAL_6))
            .children(palette.iter().enumerate().map(|(n, tag)| {
                let active = on.iter().any(|id| *id == tag.id);
                let id = tag.id.clone();
                let chip = crate::forum_tags::chip(tag, active);
                div()
                    .id(("thread-tag", n as u64))
                    .when(may_set, |d| d.cursor_pointer())
                    .child(chip)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if may_set {
                                this.toggle_thread_tag(&id);
                            }
                            cx.notify();
                        }),
                    )
            }))
            .into_any_element(),
    )
}

fn note(text: &str) -> AnyElement {
    div()
        .p_4()
        .text_size(px(13.0))
        .text_color(rgb(t::NEUTRAL_10))
        .child(text.to_string())
        .into_any_element()
}

/// The whole panel. `beside` is whether the window is wide enough to put it
/// next to the conversation; it takes the chat pane otherwise, rather than
/// covering half a message row.
pub fn panel(
    view: &Shared,
    beside: bool,
    scroll: &gpui::ScrollHandle,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let open = view.thread.clone()?;
    let palette = view
        .channels
        .iter()
        .find(|c| c.id == open.thread.conversation_id)
        .map(|c| c.forum_tags.clone())
        .unwrap_or_default();

    // Every row needs the channel's own list for its reply quotes, so the
    // root rides at the front of one list rather than being drawn apart.
    let mut rows: Vec<Message> = Vec::with_capacity(open.replies.len() + 1);
    if let Some(root) = open.root.clone() {
        rows.push(root);
    }
    rows.extend(open.replies.iter().cloned());
    let root_at = usize::from(open.root.is_some());

    let body = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        // Over the list rather than in it: inside the scroller it added its
        // own height while loading and took it away after, which moved the
        // anchored content by exactly the banner.
        .children(open.loading_older.then(|| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .py_2()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child("Loading older replies\u{2026}")
        }))
        .child(
            div()
                .id("thread-scroll")
                .track_scroll(scroll)
                .flex_1()
                .min_h(px(0.0))
                .pb_2()
                // 14 inline, matching the header, the tag row and the
                // composer. Without it an avatar sits against the panel edge
                // while the channel's does not.
                .px(px(14.0))
                .overflow_y_scroll()
                .children(open.root.is_some().then(|| {
                    div()
                        .mb_1()
                        .pb(px(6.0))
                        .border_b_1()
                        .border_color(rgb(t::BORDER))
                        .child(crate::chat::row_of(&rows, 0, view, actions, cx))
                }))
                // The root can be gone while the replies are not: deleting it
                // takes the thread with it, but a blocked sender only hides
                // it.
                .children(
                    (open.root.is_none() && !open.loading && open.error.is_none()).then(|| {
                        div()
                            .mb_1()
                            .pb(px(6.0))
                            .border_b_1()
                            .border_color(rgb(t::BORDER))
                            .px(px(2.0))
                            .py(px(12.0))
                            .text_size(px(13.0))
                            .text_color(rgb(t::NEUTRAL_10))
                            .child("The message this thread started from is gone.")
                    }),
                )
                .children(open.error.clone().map(|said| {
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(10.0))
                        .p_4()
                        .text_size(px(13.0))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(said)
                        .child(
                            ui::button("thread-retry", Tone::Neutral, Size::XSmall)
                                .child(crate::ui::lift("Try again"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.reload_thread();
                                        cx.notify();
                                    }),
                                ),
                        )
                }))
                .children(
                    (open.error.is_none() && open.loading).then(|| note("Loading\u{2026}")),
                )
                .children(
                    (open.error.is_none()
                        && !open.loading
                        && open.replies.is_empty()
                        && open.root.is_some())
                    .then(|| note("No replies yet. Start the conversation.")),
                )
                .children((open.error.is_none() && !open.loading).then(|| {
                    div().flex().flex_col().children(
                        (root_at..rows.len())
                            .map(|ix| crate::chat::row_of(&rows, ix, view, actions, cx)),
                    )
                })),
        );

    let reply = div()
        .flex_none()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .px(px(14.0))
        .pt(px(10.0))
        .pb(px(14.0));
    let reply = if takes_replies(&open.thread) {
        reply.child(composer.clone())
    } else {
        reply.child(
            div()
                .py(px(6.0))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(
                    "This thread is closed, so you can\u{2019}t reply to it. Nothing is deleted, and the author or a moderator can open it again.",
                ),
        )
    };

    let mut aside = div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .bg(rgb(t::NEUTRAL_1));
    // `.gryt-thread-panel`'s width transition, across the chat it sits in.
    let k = crate::panel_motion::expand(open.expanded).min(1.0);
    let room = crate::probe::bounds("thread-slot").map_or(WIDTH, |b| f32::from(b.size.width)).max(WIDTH);
    aside = if k >= 1.0 {
        aside.left_0()
    } else {
        aside
            .w(px(WIDTH + (room - WIDTH) * k))
            .border_l_1()
            .border_color(rgb(t::NEUTRAL_6))
    };

    Some(
        aside
            .child(crate::probe::probe("thread-panel"))
            .child(header(&open, beside, cx))
            .children(tags(&open, &palette, true, cx))
            .child(body)
            .child(reply)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(status: &str, locked: bool, replies: usize) -> Thread {
        Thread {
            thread_id: "t1".into(),
            conversation_id: "c1".into(),
            root_message_id: "m1".into(),
            title: None,
            created_by: None,
            status: status.into(),
            reply_count: replies,
            locked,
            tags: Vec::new(),
            answer_message_id: None,
            created_at: None,
            last_message_at: None,
        }
    }

    #[test]
    fn closed_and_locked_both_refuse_a_reply() {
        assert!(takes_replies(&thread("open", false, 0)));
        assert!(takes_replies(&thread("solved", false, 0)));
        assert!(!takes_replies(&thread("closed", false, 0)));
        assert!(!takes_replies(&thread("open", true, 0)), "locked is the same");
    }

    #[test]
    fn the_count_is_pluralised_and_the_state_sits_after_it() {
        let (count, badge) = subtitle(&thread("open", false, 1));
        assert_eq!(count, "1 reply");
        assert_eq!(badge, None);
        let (count, badge) = subtitle(&thread("solved", false, 4));
        assert_eq!(count, "4 replies");
        assert_eq!(badge.expect("solved").0, "Solved");
        // Locked is drawn as Closed, because that is what it means for a
        // reply.
        assert_eq!(subtitle(&thread("open", true, 0)).1.expect("closed").0, "Closed");
    }
}
