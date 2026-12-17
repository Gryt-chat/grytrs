use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::forum_tags::Tag;
use gryt_core::protocol::{Message, Thread};

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

pub const WIDTH: f32 = 380.0;
const NEAR_TOP: f32 = 120.0;
const NEAR_BOTTOM: f32 = 80.0;

#[derive(Default)]
struct Follow {
    thread: String,
    last: Option<String>,
    first: Option<String>,
    anchor: Option<(gpui::Pixels, gpui::Pixels)>,
}

thread_local! {
    static FOLLOW: std::cell::RefCell<Follow> = std::cell::RefCell::new(Follow::default());
}

fn wants_older(scroll: &gpui::ScrollHandle, open: &Open) -> bool {
    !open.loading_older
        && open.has_older
        && scroll.max_offset().y > px(0.0)
        && -scroll.offset().y <= px(NEAR_TOP)
        && FOLLOW.with_borrow(|f| f.anchor.is_none())
}

pub fn ask_older(scroll: &gpui::ScrollHandle, open: &Open) -> Option<(String, String, String)> {
    if !wants_older(scroll, open) {
        return None;
    }
    let at = -scroll.offset().y;
    let oldest = open.replies.first()?.fetch_cursor()?;
    let max = scroll.max_offset().y;
    FOLLOW.with_borrow_mut(|f| f.anchor = Some((max - at, max)));
    Some((open.thread.thread_id.clone(), open.thread.conversation_id.clone(), oldest))
}

fn follow(open: &Open, scroll: &gpui::ScrollHandle) -> bool {
    let max = scroll.max_offset().y;
    let at = -scroll.offset().y;
    let first = open.replies.first().map(|m| m.message_id.clone());
    let last = open.replies.last().map(|m| m.message_id.clone());
    FOLLOW.with_borrow_mut(|f| {
        if f.thread != open.thread.thread_id {
            *f = Follow { thread: open.thread.thread_id.clone(), last, first, anchor: None };
            scroll.scroll_to_bottom();
            return true;
        }
        let mut again = false;
        if let Some((from_bottom, was)) = f.anchor {
            if f.first != first {
                if max > was {
                    scroll.set_offset(gpui::point(px(0.0), -(max - from_bottom)));
                    f.anchor = None;
                    f.first = first;
                }
                again = true;
            } else if !open.loading_older {
                f.anchor = None;
            }
        } else if f.last != last && max - at < px(NEAR_BOTTOM) {
            scroll.scroll_to_bottom();
        }
        f.last = last;
        again
    })
}

pub use gryt_session::state::OpenThread as Open;

pub fn takes_replies(thread: &Thread) -> bool {
    thread.status != "closed" && !thread.locked
}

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

const INSET: f32 = 8.0;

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

    let mut rows: Vec<Message> = Vec::with_capacity(open.replies.len() + 1);
    if let Some(root) = open.root.clone() {
        rows.push(root);
    }
    rows.extend(open.replies.iter().filter(|m| !crate::sent_by(&view.blocked, m)).cloned());
    crate::text_select::sync_order(crate::text_select::Panel::Thread, &rows);
    let root_at = usize::from(open.root.is_some());
    if follow(&open, scroll) {
        cx.notify();
    }
    if wants_older(scroll, &open) {
        let _ = actions.send(crate::debug::Request::Thread("older".into()));
    }

    let body = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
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
                .on_scroll(cx.listener(|this, _, _, cx| {
                    this.thread_scrolled();
                    cx.notify();
                }))
                .flex_1()
                .min_h(px(0.0))
                .pb_2()
                .px(px(14.0))
                .overflow_y_scroll()
                .children(open.root.is_some().then(|| {
                    div()
                        .mb_1()
                        .pb(px(6.0))
                        .border_b_1()
                        .border_color(rgb(t::BORDER))
                        .child(crate::chat::row_of(crate::text_select::Panel::Thread, &rows, 0, view, actions, cx))
                }))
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
                            .map(|ix| crate::chat::row_of(crate::text_select::Panel::Thread, &rows, ix, view, actions, cx)),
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
        reply.children(crate::chat::thread_typing_line(view)).child(composer.clone())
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

    // Inset in the chat panel like Gryt's, so its close button reads as the panel's.
    let mut aside = div()
        .absolute()
        .top(px(INSET))
        .bottom(px(INSET))
        .right(px(INSET))
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .bg(rgb(t::NEUTRAL_1));
    let k = crate::panel_motion::expand(open.expanded).min(1.0);
    let room = crate::probe::bounds("thread-slot").map_or(WIDTH, |b| f32::from(b.size.width)).max(WIDTH);
    aside = if k >= 1.0 { aside.left(px(INSET)) } else { aside.w(px(WIDTH - INSET + (room - WIDTH - INSET) * k)) };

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
        assert_eq!(subtitle(&thread("open", true, 0)).1.expect("closed").0, "Closed");
    }
}
