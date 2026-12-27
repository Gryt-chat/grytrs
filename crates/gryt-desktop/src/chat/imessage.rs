use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use gryt_core::protocol::Message;

use crate::markdown;
use crate::theme::{self as t, rgb};
use crate::{icons, Client, Shared};

pub const CAPTION: f32 = 10.0;
const AVATAR: f32 = 28.0;
const AVATAR_GAP: f32 = 7.0;
const STAMP_GAP_MS: i64 = 5 * 60 * 1000;

pub fn scale() -> f32 {
    crate::display::chat_font() / 16.0
}

pub fn body() -> f32 {
    13.0 * scale()
}

pub fn leading() -> f32 {
    16.0 / 13.0
}

fn hex(c: &str) -> gpui::Rgba {
    gpui::rgb(u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0))
}

fn dm_fill(sent: bool) -> Option<gryt_core::dm_theme::Fill> {
    let look = crate::appearance::dm_look()?;
    Some(if sent { look.sent } else { gryt_core::dm_theme::Fill::Solid { color: look.received } })
}

// A gradient's last stop, where the tail sits at 135 degrees.
pub fn sent_fill() -> gpui::Rgba {
    match dm_fill(true) {
        Some(gryt_core::dm_theme::Fill::Solid { color: c } | gryt_core::dm_theme::Fill::Gradient { to: c, .. }) => return hex(&c),
        Some(gryt_core::dm_theme::Fill::Screen { colors }) => return hex(colors.last().map_or("#000000", String::as_str)),
        None => {}
    }
    gpui::rgb(if t::is_light() { 0x0088ff } else { 0x0091ff })
}

fn sent_paint() -> gpui::Background {
    dm_fill(true).map_or_else(|| sent_fill().into(), |f| crate::dm_theme_sheet::paint(&f))
}

pub fn received_fill() -> gpui::Rgba {
    if let Some(gryt_core::dm_theme::Fill::Solid { color }) = dm_fill(false) {
        return hex(&color);
    }
    gpui::rgb(if t::is_light() { 0xe9e9eb } else { 0x3b3b3d })
}

pub fn ink(sent: bool) -> gpui::Rgba {
    if let Some(fill) = dm_fill(sent) {
        return hex(gryt_core::dm_theme::text(&fill));
    }
    gpui::rgb(if sent || !t::is_light() { 0xffffff } else { 0x000000 })
}

pub fn secondary() -> gpui::Hsla {
    if t::is_light() { gpui::black().opacity(0.498) } else { gpui::white().opacity(0.549) }
}

pub fn transcript() -> gpui::Rgba {
    gpui::rgb(if t::is_light() { 0xffffff } else { 0x191919 })
}

pub fn code_fill() -> gpui::Hsla {
    gpui::black().opacity(0.12)
}

pub fn restyle(line: &mut markdown::Line, sent: bool) {
    let mentions = std::mem::take(&mut line.pills);
    for (r, h) in line.highlights.iter_mut() {
        if h.color.is_some() && h.color == h.background_color {
            continue;
        }
        if h.background_color.is_some() {
            h.background_color = Some(code_fill());
        }
        if mentions.iter().any(|(m, _)| m.start < r.end && r.start < m.end) {
            h.font_weight = Some(gpui::FontWeight::BOLD);
            h.color = None;
        } else if sent {
            h.color = None;
        }
    }
    line.weights.extend(mentions.into_iter().map(|(r, _)| (r, true, false)));
}

pub fn stamp(messages: &[Message], ix: usize) -> Option<AnyElement> {
    let ms = messages.get(ix)?.created_at_ms()?;
    let prev = ix.checked_sub(1).and_then(|p| messages.get(p)).and_then(|p| p.created_at_ms());
    let fresh = match prev {
        None => true,
        Some(before) => crate::local_day(before) != crate::local_day(ms) || ms - before >= STAMP_GAP_MS,
    };
    if !fresh {
        return None;
    }
    let day = crate::day_label(ms, crate::now_ms());
    Some(
        div()
            .flex()
            .justify_center()
            .w_full()
            .pt(px(10.0))
            .pb(px(2.0))
            .gap(px(3.0))
            .text_size(px(CAPTION))
            .line_height(px(13.0))
            .text_color(secondary())
            .child(crate::probe::probe(format!("date-sep:{day}")))
            .child(
                crate::dm_pattern::pill_on(div().flex().gap(px(3.0)))
                    .child(div().font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(crate::ui::lift(day)))
                    .child(crate::ui::lift(crate::compact_clock(ms))),
            )
            .into_any_element(),
    )
}

pub fn system_row(ix: usize, text: Vec<AnyElement>) -> AnyElement {
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .py(px(6.0))
        .text_center()
        .text_size(px(CAPTION))
        .text_color(secondary())
        .child(crate::dm_pattern::pill_on(div().flex().flex_col().items_center().children(text)))
        .into_any_element()
}

// Over glass the tail paints only outside the bubble, plus the gap its round corner leaves, so no spot is tinted twice.
fn tail(sent: bool, fill: gpui::Rgba, glass: Option<f32>) -> AnyElement {
    let screen = crate::dm_pattern::screen().filter(|_| sent);
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let s = scale();
            let (left, right, bottom) = (f32::from(b.left()), f32::from(b.right()), f32::from(b.bottom()));
            let flip = |x: f32| if sent { right + x } else { left - x };
            let at = |x: f32, y: f32| gpui::point(px(flip(x * s)), px(bottom + y * s));
            let mut p = gpui::PathBuilder::fill();
            p.move_to(at(-14.0, -15.0));
            p.line_to(at(0.0, -15.0));
            p.line_to(at(0.0, -6.0));
            p.curve_to(at(6.0, 5.0), at(0.5, 2.5));
            p.curve_to(at(-10.0, 0.0), at(-3.0, 5.0));
            p.line_to(at(-14.0, 0.0));
            p.close();
            let Ok(path) = p.build() else { return };
            if let Some(colors) = &screen {
                return window.paint_path(path.clone(), crate::dm_pattern::slice(colors, path.bounds));
            }
            let Some(a) = glass else { return window.paint_path(path, fill) };
            let (side, below) = if sent { (b.right(), b.left()) } else { (b.left() - px(20.0 * s), b.left()) };
            let beside = gpui::Bounds::new(gpui::point(side, b.top()), gpui::size(px(20.0 * s), b.size.height + px(10.0 * s)));
            let under = gpui::Bounds::new(gpui::point(below, b.bottom()), gpui::size(b.size.width, px(10.0 * s)));
            let tint = gpui::Rgba { a, ..fill };
            for bounds in [beside, under] {
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |w| w.paint_path(path.clone(), tint));
            }
            let mut gap = gpui::PathBuilder::fill();
            gap.move_to(at(0.0, -15.0));
            gap.line_to(at(0.0, 0.0));
            // Reaches a quarter point into the bubble so the two soft edges overlap instead of leaving a line.
            let (d, k) = (0.25, 0.5523 * 14.75);
            gap.line_to(at(-15.0, 0.0));
            gap.line_to(at(-15.0, -d));
            gap.cubic_bezier_to(at(-d, -15.0), at(-15.0 + k, -d), at(-d, -15.0 + k));
            gap.close();
            if let Ok(gap) = gap.build() {
                window.paint_path(gap, tint);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub const LINK_WIDTH: f32 = 300.0;

pub fn link_only(body: &str) -> bool {
    let urls = gryt_core::links::extract_urls(body);
    urls.len() == 1 && body.trim().trim_start_matches('<').trim_end_matches('>') == urls[0]
}

pub fn link_media_height(sized: Option<(u32, u32)>) -> f32 {
    let w = LINK_WIDTH * scale();
    let (iw, ih) = sized.unwrap_or((16, 9));
    (w * ih as f32 / iw as f32).clamp(w * 0.5, w * 0.75).round()
}

pub fn rich_link(media: Option<gpui::Div>, title: Option<String>, site: String, sent: bool, tail_on: bool) -> gpui::Div {
    let s = scale();
    let fill = received_fill();
    let glass = crate::ui::over_picture();
    div()
        .relative()
        .w(px(LINK_WIDTH * s))
        .max_w_full()
        .children(tail_on.then(|| tail(sent, fill, glass.then_some(0.5))))
        .child(
            div()
                .flex()
                .flex_col()
                .rounded(px(15.0 * s))
                .overflow_hidden()
                .map(|d| if glass { d.backdrop_glass(crate::ui::bubble_glass(fill, 0.5)) } else { d.bg(fill) })
                // Clipping is square, so the media rounds its own top corners.
                .children(media.map(|m| m.w_full().overflow_hidden().rounded_t(px(15.0 * s))))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .px(px(12.0 * s))
                        .py(px(8.0 * s))
                        .children(title.map(|title| {
                            div()
                                .text_size(px(body()))
                                .line_height(gpui::relative(leading()))
                                .font_family(t::font_body_semibold())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(ink(false))
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(crate::ui::lift(title))
                        }))
                        .child(div().text_size(px(body() - 2.0)).text_color(secondary()).truncate().child(site)),
                ),
        )
}

fn tapbacks(m: &Message, sent: bool, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let all = m.reactions();
    if all.is_empty() {
        return None;
    }
    let (me, can_react) = (view.me.as_str(), super::may_react(view, m));
    let shown = if all.len() > 3 { 3 } else { all.len() };
    let pill = || div().flex().flex_none().items_center().justify_center().gap(px(3.0)).h(px(24.0)).min_w(px(24.0)).px(px(6.0)).rounded_full().shadow_sm();
    let mut stack = div().flex().gap(px(2.0)).when(sent, |d| d.mr(px(-14.0)).flex_row_reverse()).when(!sent, |d| d.ml(px(-14.0)));
    for (i, r) in all.iter().take(shown).enumerate() {
        let ours = r.users.iter().any(|u| u == me);
        let who = gryt_core::chat_view::reacted_by(&r.users, me, |u| view.members.iter().find(|p| p.id == u).map(|p| p.name.clone()).filter(|n| !n.is_empty()));
        let (src, on) = (r.src.clone(), m.message_id.clone());
        stack = stack.child(
            pill()
                .id(("tapback", i as u64))
                .bg(if ours { sent_paint() } else { received_fill().into() })
                .text_size(px(CAPTION + 1.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(ink(ours))
                .tooltip(crate::ui::tip(who))
                .when(can_react, |d| d.cursor_pointer())
                .child(crate::emoji_pack::picture(&src, 14.0, cx).unwrap_or_else(|| div().text_size(px(13.0)).child(src.clone()).into_any_element()))
                .children((r.amount > 1).then(|| div().child(r.amount.to_string())))
                .when(can_react, |d| d.stop_press().on_release(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.react(&on, &src);
                    cx.notify();
                }))),
        );
    }
    if all.len() > shown {
        let rest: Vec<String> = all[shown..].iter().map(|r| format!("{} {}", r.src, r.amount)).collect();
        stack = stack.child(
            pill()
                .id("tapback-more")
                .bg(received_fill())
                .text_size(px(CAPTION + 1.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(ink(false))
                .tooltip(crate::ui::tip(rest.join("  ")))
                .child(format!("+{}", all.len() - shown)),
        );
    }
    let corner = div().absolute().top(px(-15.0)).flex();
    Some(if sent { corner.right(gpui::relative(1.0)).flex_row_reverse() } else { corner.left(gpui::relative(1.0)) }.child(stack).into_any_element())
}

fn quote(m: &Message, page: &[Message], channels: &[(String, String)], cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = m.reply_to.clone()?;
    let quoted = page.iter().find(|q| q.message_id == id);
    Some(
        div()
            .id(gpui::SharedString::from(format!("reply-quote-{}", m.message_id)))
            .max_w_full()
            .mb(px(3.0))
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(13.0))
            .border_1()
            .border_color(rgb(t::ACCENT))
            .text_size(px(11.0))
            .line_height(px(14.0))
            .text_color(rgb(t::ink(t::ACCENT)))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .cursor_pointer()
            .stop_press().on_release(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.jump_to_message(&id);
                cx.notify();
            }))
            .child(super::reply_preview(quoted, channels, 100))
            .into_any_element(),
    )
}

fn caption(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    div().id(id).mt(px(2.0)).px(px(4.0)).flex().items_center().gap(px(3.0)).text_size(px(CAPTION)).line_height(px(13.0)).text_color(secondary())
}

fn replies(m: &Message, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let count = view.thread_summaries.reply_count(&m.message_id).filter(|&n| n > 0)?;
    let id = m.message_id.clone();
    Some(
        caption(gpui::SharedString::from(format!("thread-{}", m.message_id)))
            .text_size(px(CAPTION + 1.0))
            .font_family(t::font_body_semibold())
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(rgb(t::ink(t::ACCENT)))
            .cursor_pointer()
            .child(gryt_core::thread_summaries::replies_label(count))
            .on_release(cx.listener(move |this, _, _, cx| {
                this.open_thread(&id, None);
                cx.notify();
            }))
            .into_any_element(),
    )
}

pub struct Parts {
    pub body: Vec<AnyElement>,
    pub hidden: usize,
    pub open: bool,
    pub emoji_only: bool,
    pub draws_text: bool,
    pub toolbar: gpui::Div,
    pub channels: Vec<(String, String)>,
}

pub fn row(
    messages: &[Message],
    ix: usize,
    m: &Message,
    p: Parts,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let sent = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let first = super::starts_group(messages, ix);
    let last = ix + 1 >= messages.len() || super::starts_group(messages, ix + 1);
    let dm = gryt_core::notification_prefs::is_dm_conversation(&m.conversation_id);
    let people = !sent && (!dm || view.dm_group);
    let s = scale();
    let fill = if sent { sent_fill() } else { received_fill() };
    let screen = crate::dm_pattern::screen().filter(|_| sent);
    let glass = crate::ui::over_picture() && screen.is_none();
    let id = m.message_id.clone();
    let held = view.hovering.as_deref() == Some(id.as_str());
    let group = gpui::SharedString::from(format!("m{ix}"));
    let tail_after = last && m.files().is_empty() && m.poll.is_none();
    let cards = super::link_cards(ix, m, sent, p.draws_text, tail_after, view, cx);
    let card_only = cards.is_some() && link_only(m.body());
    let has_bubble = !p.body.is_empty() && !p.emoji_only && !card_only;
    let poll_first = p.body.is_empty() && m.files().is_empty();
    let reactions = tapbacks(m, sent, view, cx);
    let has_reactions = reactions.is_some();
    let quoted = m.reply_to.is_some();
    let (bubble, loose, reactions) = if has_bubble {
        let bubble = div()
            .id(("bubble", ix))
            .relative()
            .flex()
            .flex_col()
            .min_h(px(30.0 * s))
            .px(px(12.0 * s))
            .py(px(7.0 * s))
            .rounded(px(15.0 * s))
            .map(|d| match screen {
                Some(colors) => d.child(crate::dm_pattern::window_onto(colors, 15.0 * s)),
                None if glass => d.backdrop_glass(crate::ui::bubble_glass(fill, if sent { 0.8 } else { 0.5 })),
                None => d.bg(if sent { sent_paint() } else { fill.into() }),
            })
            .text_color(ink(sent))
            .when(has_reactions && quoted, |d| d.mt(px(12.0)))
            .children((tail_after && cards.is_none()).then(|| tail(sent, fill, glass.then_some(if sent { 0.8 } else { 0.5 }))))
            .children(p.body)
            .when(p.hidden > 0, |d| d.child(div().flex().child(super::fold_toggle(ix, p.hidden, p.open, cx))))
            .children(reactions);
        (Some(bubble), None, None)
    } else {
        let loose = (!card_only).then(|| div().flex().flex_col().when(sent, |d| d.items_end()).children(p.body));
        (None, loose, reactions)
    };

    let marked = view.jump_mark.as_ref().is_some_and(|(at, until)| *at == id && crate::now_ms() < *until);
    let dim = 1.0 - 0.5 * crate::chat_motion::amount(&format!("failed:{id}"), m.failed, gryt_core::spring::QUICK);
    let edited = m.was_edited();
    let attachments = m.attachment_count();
    let bar = {
        let shown = crate::chat_motion::amount(&format!("bar:{id}"), held || crate::chat_motion::hovered(&id), gryt_core::spring::BOUNCY);
        let bar_id = id.clone();
        div()
            .id(("msg-bar", ix))
            .on_hover(move |on: &bool, _, _| crate::chat_motion::set_hovered(&bar_id, 2, *on))
            .absolute()
            .bottom(gpui::relative(1.0))
            .pb(px(4.0 * shown))
            .when(sent, |d| d.right_0())
            .when(!sent, |d| d.left_0())
            .opacity(shown.clamp(0.0, 1.0))
            .when(shown <= 0.0, |d| d.invisible())
            .child(crate::ui::scaled(0.9 + 0.1 * shown, p.toolbar.child(crate::probe::probe(format!("msg-bar:{id}")))))
    };

    let column = div()
        .id(("msg-box", ix))
        .relative()
        .opacity(dim)
        .child(crate::probe::probe(format!("msg-box:{id}")))
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .max_w(gpui::relative(0.7))
        .when(sent, |d| d.items_end())
        .when(!sent, |d| d.items_start())
        .when(has_reactions && !(quoted && has_bubble), |d| d.pt(px(14.0)))
        .child(bar)
        .children((view.dm_group && gryt_core::chat_view::marked_unencrypted(m) && !view.dm_open.as_deref().is_some_and(|d| crate::not_encrypted::marks_hidden(&view.host, d))).then(|| super::unencrypted_dot(ix, sent)))
        .children(quote(m, messages, &p.channels, cx))
        .children(bubble)
        .children(loose)
        .children((attachments > 0 && m.files().is_empty()).then(|| caption("files-count").child(format!("{attachments} {}", if attachments == 1 { "file" } else { "files" }))))
        .children((!m.files().is_empty()).then(|| div().flex().flex_col().gap_1().when(sent, |d| d.items_end()).children(super::attachment_elements(ix, m, view, cx))))
        .children(super::poll_card(ix, m, poll_first, view, cx))
        .children(super::webhook_cards(ix, m, actions, view, cx))
        .children(cards.map(|cards| div().flex().flex_col().gap(px(3.0 * s)).when(sent, |d| d.items_end()).children(cards)))
        .children(edited.then(|| {
            caption(("edited", ix))
                .when_some(m.edited_at_ms(), |d, ms| d.tooltip(crate::ui::tip(format!("Edited {}", crate::locale_stamp(ms)))))
                .child("Edited")
        }))
        .children(m.pinned_at.is_some().then(|| caption(("pinned", ix)).child(icons::icon(icons::PUSH_PIN_FILL, CAPTION, t::NEUTRAL_9)).child("Pinned")))
        .children(replies(m, view, cx))
        .children(m.failed.then(|| super::failed_line(m)))
        .children(m.waiting.then(|| caption(("waiting", ix)).child(gryt_core::chat_view::WAITING_LINE)))
        .children(reactions.map(|r| div().absolute().top(px(14.0)).left_0().right_0().h(px(0.0)).child(r)))
        .when(marked, |d| d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).right(px(-4.0)).bottom(px(-4.0)).rounded(px(19.0)).border_2().border_color(rgb(t::ACCENT_9))));

    let time_group = group.clone();
    let time = move || div()
        .id(("hover-time", ix))
        .flex_none()
        .px(px(6.0))
        .pb(px(8.0 * s))
        .text_size(px(CAPTION))
        .text_color(secondary())
        .invisible()
        .group_hover(time_group.clone(), |d| d.visible())
        .when_some(m.created_at_ms(), |d, ms| d.tooltip(crate::ui::tip(crate::full_date(ms))).child(crate::compact_clock(ms)));


    let name = (people && first).then(|| {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .pl(px(AVATAR + AVATAR_GAP + 12.0 * s))
            .pb(px(4.0))
            .text_size(px(CAPTION))
            .line_height(px(13.0))
            .text_color(secondary())
            .child(crate::ui::lift(m.who().to_string()))
            .children(m.sender_is_bot.then(|| super::bot_tag(("bot-tag", ix), rgb(t::TEXT), true)))
    });

    let line = div()
        .flex()
        .w_full()
        .items_end()
        .when(sent, |d| d.justify_end())
        .when(people, |d| d.gap(px(AVATAR_GAP)).child(if last { div().flex_none().size(px(AVATAR)).child(super::avatar(m, view, AVATAR, cx)) } else { div().flex_none().w(px(AVATAR)) }))
        .when(sent, |d| d.child(time()))
        .child(column)
        .when(!sent, |d| d.child(time()));

    let menu_for = id.clone();
    let hover_id = id.clone();
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .group(group)
        .on_hover(move |on: &bool, _, _| crate::chat_motion::set_hovered(&hover_id, 1, *on))
        .relative()
        .child(crate::probe::probe(format!("msg-row:{id}")))
        .flex()
        .flex_col()
        .w_full()
        .pl(px(16.0))
        .pr(px(16.0))
        .pt(px(if first { 9.0 } else { 3.0 }))
        .when(ix + 1 == messages.len(), |d| d.pb(px(8.0)))
        .children(name)
        .child(line)
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.open_menu(e.position, &menu_for, None);
            cx.notify();
        }))
        .into_any_element()
}
