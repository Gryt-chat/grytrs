use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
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

pub fn ask_older(scroll: &gpui::ScrollHandle, open: &Open) -> Option<(String, String, (String, String))> {
    if !wants_older(scroll, open) {
        return None;
    }
    let at = -scroll.offset().y;
    let first = open.replies.first()?;
    let oldest = (first.fetch_cursor()?, first.message_id.clone());
    let max = scroll.max_offset().y;
    FOLLOW.with_borrow_mut(|f| f.anchor = Some((max - at, max)));
    Some((open.thread.thread_id.clone(), open.thread.conversation_id.clone(), oldest))
}

fn follow(open: &Open, scroll: &gpui::ScrollHandle, me: &str) -> bool {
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
        } else if f.last != last && (max - at < px(NEAR_BOTTOM) || open.replies.last().is_some_and(|m| m.sender_id.as_deref() == Some(me))) {
            scroll.scroll_to_bottom();
        }
        f.last = last;
        again
    })
}

pub use gryt_session::state::OpenThread as Open;

// Replies answering each other, read as a thread. Only this device knows about it.
#[derive(Clone, Default)]
pub struct Chain {
    pub conversation_id: String,
    // The message it was opened from, then the rest of the chain as it was, for when that one is deleted.
    ids: Vec<String>,
    pub reply: Option<String>,
    pub expanded: bool,
}

fn chain_at<'a>(messages: &'a [Message], id: &str) -> Vec<&'a Message> {
    let links: Vec<_> = messages.iter().map(|m| (m.message_id.as_str(), m.reply_to.as_deref())).collect();
    gryt_core::reply_chain::of(&links, id).into_iter().map(|ix| &messages[ix]).collect()
}

impl Chain {
    pub fn new(conversation_id: String, id: &str, messages: &[Message]) -> Self {
        let rest = chain_at(messages, id).into_iter().map(|m| m.message_id.clone()).filter(|m| m != id);
        let ids = std::iter::once(id.to_string()).chain(rest).collect();
        Self { conversation_id, ids, reply: None, expanded: false }
    }

    pub fn key(&self) -> String {
        format!("chain:{}", self.ids[0])
    }

    pub fn open(&self, messages: &[Message]) -> Option<Open> {
        let mut rows = self.ids.iter().map(|id| chain_at(messages, id)).find(|rows| !rows.is_empty())?.into_iter().cloned();
        let root = rows.next();
        let replies: Vec<Message> = rows.collect();
        let thread = Thread { thread_id: self.key(), conversation_id: self.conversation_id.clone(), reply_count: replies.len(), ..Default::default() };
        Some(Open { thread, root, replies, expanded: self.expanded, ..Default::default() })
    }

    // The message Reply was pressed on, or the newest one the others already have.
    pub fn answers(&self, open: &Open) -> Option<String> {
        let sent = |m: &&Message| !m.failed && !m.message_id.starts_with("pending-");
        let rows = || open.root.iter().chain(&open.replies).filter(sent);
        rows().find(|m| Some(&m.message_id) == self.reply.as_ref()).or_else(|| rows().last()).map(|m| m.message_id.clone())
    }
}

#[derive(Debug, PartialEq)]
pub enum Opens {
    Thread,
    Chain,
    // A chain of one: the server can't see a message in a DM, so there's no thread to start on it.
    Alone,
    New,
}

fn which(dm: bool, thread: bool, chained: bool) -> Opens {
    match (dm, thread, chained) {
        (false, true, _) => Opens::Thread,
        (_, _, true) => Opens::Chain,
        (true, _, false) => Opens::Alone,
        (false, false, false) => Opens::New,
    }
}

pub fn opens(view: &Shared, id: &str) -> Opens {
    let dm = view.panel == crate::Panel::Messages && view.dm_open.is_some() && view.mls.is_some();
    which(dm, view.thread_summaries.reply_count(id).is_some(), chain_at(&view.messages, id).len() > 1)
}

// What the thread button on a message says, or None where it has nothing to open.
pub fn offered(view: &Shared, id: &str, in_chain: bool) -> Option<&'static str> {
    match opens(view, id) {
        Opens::Thread => Some(tr("View thread")),
        Opens::Chain => (!in_chain).then_some(tr("View thread")),
        Opens::Alone | Opens::New => (!in_chain && view.may_here("send_messages")).then_some(tr("Start thread")),
    }
}

pub fn takes_replies(thread: &Thread) -> bool {
    thread.status != "closed" && !thread.locked
}

pub fn subtitle(thread: &Thread) -> (String, Option<(&'static str, u32)>) {
    let n = thread.reply_count;
    let count = gryt_core::thread_summaries::replies_label(n as u64);
    let badge = if thread.status == "solved" {
        Some((tr("Solved"), t::ACCENT_11))
    } else if !takes_replies(thread) {
        Some((tr("Closed"), t::NEUTRAL_11))
    } else {
        None
    };
    (count, badge)
}

fn header(open: &Open, chain: bool, beside: bool, cx: &mut Context<Client>) -> AnyElement {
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
                .aria_label(tr("Back to the conversation"))
                .child(icons::icon(icons::CARET_LEFT_BOLD, 16.0, t::MUTED))
                .on_release(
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
    .children((!chain).then(|| if thread.status == "open" {
        ui::button("thread-solve", Tone::Primary, Size::XSmall)
            .flex_none()
            .whitespace_nowrap()
            .child(icons::icon(icons::CHECK_BOLD, 14.0, t::ON_ACCENT))
            .child(crate::ui::lift(tr("Mark solved")))
            .on_release(
                cx.listener(|this, _, _, cx| {
                    this.set_thread_status("solved");
                    cx.notify();
                }),
            )
    } else {
        ui::button("thread-reopen", Tone::Neutral, Size::XSmall)
            .flex_none()
            .whitespace_nowrap()
            .child(crate::ui::lift(tr("Reopen")))
            .on_release(
                cx.listener(|this, _, _, cx| {
                    this.set_thread_status("open");
                    cx.notify();
                }),
            )
    }))
    .children((!chain && thread.status != "closed").then(|| {
        ui::icon_button("thread-more", Tone::Neutral, Size::XSmall)
            .aria_label(tr("More for this topic"))
            .child(icons::icon(icons::DOTS_THREE_VERTICAL_BOLD, 14.0, t::MUTED))
            .on_release(
                cx.listener(|this, _, _, cx| {
                    this.set_thread_status("closed");
                    cx.notify();
                }),
            )
    }))
    .children(beside.then(|| {
        ui::icon_button("thread-expand", Tone::Neutral, Size::XSmall)
            .aria_label(if open.expanded { tr("Back to the small panel") } else { tr("Expand thread") })
            .child(icons::icon(
                if open.expanded {
                    icons::ARROWS_IN_SIMPLE_BOLD
                } else {
                    icons::ARROWS_OUT_SIMPLE_BOLD
                },
                14.0,
                t::MUTED,
            ))
            .on_release(
                cx.listener(|this, _, _, cx| {
                    this.toggle_thread_expanded();
                    cx.notify();
                }),
            )
    }))
    .children(beside.then(|| {
        ui::icon_button("thread-close", Tone::Ghost, Size::XSmall)
            .aria_label(tr("Close the thread panel"))
            .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
            .on_release(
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
                    .on_release(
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

thread_local! {
    static SHOWN: crate::chat_motion::Ghost<(Open, bool)> = const { crate::chat_motion::Ghost::new() };
}

const PAGE: &str = "tiny-thread";

pub fn panel(
    view: &Shared,
    beside: bool,
    scroll: &gpui::ScrollHandle,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    // A closing panel keeps drawing its thread while it fades and slides away.
    let phone = view.tiny();
    let beside = beside && !phone;
    let shown = if phone { crate::pages::slide(PAGE, view.thread.is_some()) } else { crate::chat_motion::amount("thread-panel", view.thread.is_some(), gryt_core::spring::PANEL) };
    let (open, chain) = SHOWN.with(|g| g.hold(view.thread.clone().map(|o| (o, view.chain.is_some())), shown))?;
    let palette = view
        .channels
        .iter()
        .find(|c| !chain && c.id == open.thread.conversation_id)
        .map(|c| c.forum_tags.clone())
        .unwrap_or_default();

    let mut rows: Vec<Message> = Vec::with_capacity(open.replies.len() + 1);
    if let Some(root) = open.root.clone() {
        rows.push(root);
    }
    rows.extend(open.replies.iter().filter(|m| !crate::sent_by(&view.blocked, m)).cloned());
    crate::text_select::sync_order(crate::text_select::Panel::Thread, &rows);
    let root_at = usize::from(open.root.is_some());
    if follow(&open, scroll, &view.me) {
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
                .child(tr("Loading older replies\u{2026}"))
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
                            .child(tr("The message this thread started from is gone."))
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
                                .child(crate::ui::lift(tr("Try again")))
                                .on_release(
                                    cx.listener(|this, _, _, cx| {
                                        this.reload_thread();
                                        cx.notify();
                                    }),
                                ),
                        )
                }))
                .children(
                    (open.error.is_none() && open.loading).then(|| note(tr("Loading\u{2026}"))),
                )
                .children(
                    (open.error.is_none()
                        && !open.loading
                        && open.replies.is_empty()
                        && open.root.is_some())
                    .then(|| note(tr("No replies yet. Start the conversation."))),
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
        reply.children(crate::chat::thread_typing_line(view)).children(crate::chat::composing_banner(view, true, cx)).child(composer.clone())
    } else {
        reply.child(
            div()
                .py(px(6.0))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(
                    tr("This thread is closed, so you can\u{2019}t reply to it. Nothing is deleted, and the author or a moderator can open it again."),
                ),
        )
    };

    // Inset in the chat panel like Gryt's, so its close button reads as the panel's.
    let mut aside = div()
        .occlude()
        .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
            this.thread_composer.update(cx, |c, cx| c.stage(paths.paths().to_vec(), cx));
        }))
        .drag_over::<gpui::ExternalPaths>(|s, _, _, _| s.border_color(rgb(t::ACCENT_9)))
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .overflow_hidden()
        .bg(rgb(if phone { t::NEUTRAL_2 } else { t::NEUTRAL_1 }));
    if phone {
        let page = aside.flex_1().h_full().child(header(&open, chain, beside, cx)).children(tags(&open, &palette, true, cx)).child(body).child(reply).into_any_element();
        return Some(crate::pages::cover(PAGE, shown, page, |c, _, _| c.close_thread(), cx));
    }
    aside = aside.absolute().top(px(INSET)).bottom(px(INSET)).right(px(INSET)).rounded(px(t::radius_md())).border_1().border_color(rgb(t::NEUTRAL_6));
    let k = crate::panel_motion::expand(open.expanded).min(1.0);
    let room = crate::probe::bounds("thread-slot").map_or(WIDTH, |b| f32::from(b.size.width)).max(WIDTH);
    aside = if k >= 1.0 { aside.left(px(INSET)) } else { aside.w(px(WIDTH - INSET + (room - WIDTH - INSET) * k)).right(px(INSET - 16.0 * (1.0 - shown))) };
    aside = aside.opacity(shown.clamp(0.0, 1.0));

    Some(
        aside
            .child(crate::probe::probe("thread-panel"))
            .child(header(&open, chain, beside, cx))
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

    fn said(id: &str, reply_to: Option<&str>) -> Message {
        serde_json::from_value(serde_json::json!({ "message_id": id, "conversation_id": "c", "text": id, "replyToMessageId": reply_to })).expect("message")
    }

    #[test]
    fn a_thread_wins_then_the_chain_and_a_dm_never_starts_one_on_the_server() {
        assert_eq!(which(false, true, true), Opens::Thread);
        assert_eq!(which(false, false, true), Opens::Chain);
        assert_eq!(which(false, false, false), Opens::New);
        assert_eq!(which(true, false, true), Opens::Chain);
        assert_eq!(which(true, false, false), Opens::Alone);
        assert_eq!(which(true, true, false), Opens::Alone);
    }

    #[test]
    fn what_you_send_answers_the_newest_sent_message_or_the_one_you_picked() {
        let mut talk = vec![said("food", None), said("film", None), said("pasta", Some("food")), said("pending-1", Some("pasta"))];
        let mut chain = Chain::new("c".into(), "food", &talk);
        let open = chain.open(&talk).expect("open");
        assert_eq!((open.root.as_ref().map(|m| m.message_id.as_str()), open.thread.reply_count), (Some("food"), 2));
        assert_eq!(chain.answers(&open).as_deref(), Some("pasta"));
        chain.reply = Some("food".into());
        assert_eq!(chain.answers(&open).as_deref(), Some("food"));
        chain.reply = Some("film".into());
        assert_eq!(chain.answers(&open).as_deref(), Some("pasta"), "one outside the chain, or since deleted");
        talk.push(said("sauce", Some("pasta")));
        assert_eq!(chain.open(&talk).expect("open").replies.last().map(|m| m.message_id.as_str()), Some("sauce"));
    }

    #[test]
    fn a_chain_outlives_the_message_it_was_opened_from() {
        let mut talk = vec![said("food", None), said("pasta", Some("food")), said("sauce", Some("pasta"))];
        let chain = Chain::new("c".into(), "sauce", &talk);
        talk.pop();
        let open = chain.open(&talk).expect("the rest of it");
        assert_eq!((open.thread.reply_count, open.thread.thread_id), (1, chain.key()));
        assert!(chain.open(&[]).is_none());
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
