use gryt_core::trn;
use gryt_core::trf;
use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::dm_theme::Fill;
use gryt_core::protocol::Message;

use super::imessage::Parts;
use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, Client, Shared};

const FACE: f32 = 28.0;
const FACE_GAP: f32 = 12.0;
// Between messages in a run, and the radius of the corners that meet there.
const JOIN_GAP: f32 = 2.0;
const JOIN_RADIUS: f32 = 4.0;
const PAUSE_MS: i64 = 60 * 60 * 1000;

// Bubbles are drawn here in every chat, the way the phone apps draw them. The Cupertino look has its own.
pub fn on() -> bool {
    !t::cupertino() && crate::message_style::style() == gryt_core::message_style::Style::Bubbles
}

// Behind code in a themed bubble: away from the ink, so it never costs contrast.
pub fn code_fill(ink: gpui::Rgba) -> gpui::Hsla {
    if ink.r + ink.g + ink.b > 1.5 { gpui::black().opacity(0.2) } else { gpui::white().opacity(0.35) }
}

fn new_day(m: &Message, prev: &Message) -> bool {
    let day = |m: &Message| m.created_at_ms().and_then(crate::local_day);
    day(m) != day(prev)
}

fn starts_run(messages: &[Message], ix: usize) -> bool {
    let (Some(m), Some(prev)) = (messages.get(ix), ix.checked_sub(1).and_then(|p| messages.get(p))) else { return true };
    new_day(m, prev) || !m.groups_with(prev)
}

fn bare(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    crate::dm_pattern::pill_on(div()).id(id).text_size(px(t::TEXT_XS)).line_height(px(18.0)).text_color(rgb(t::NEUTRAL_11))
}

pub fn stamp(messages: &[Message], ix: usize) -> Option<AnyElement> {
    let m = messages.get(ix)?;
    let ms = m.created_at_ms()?;
    if let Some(prev) = ix.checked_sub(1).and_then(|p| messages.get(p)) {
        if !new_day(m, prev) && prev.created_at_ms().is_some_and(|before| ms - before <= PAUSE_MS) {
            return None;
        }
    }
    let day = crate::day_label(ms, crate::now_ms());
    Some(
        div()
            .relative()
            .flex()
            .justify_center()
            .w_full()
            .pt(px(18.0))
            .pb(px(4.0))
            .child(crate::probe::probe(format!("date-sep:{day}")))
            .child(bare(("stamp", ix)).tooltip(crate::ui::tip(crate::full_date(ms))).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(crate::ui::lift(format!("{day} {}", crate::compact_clock(ms)))))
            .into_any_element(),
    )
}

pub fn system_row(ix: usize, m: &Message, me: &str, cx: &mut Context<Client>) -> AnyElement {
    let theme = m.is_theme_line();
    let said = gryt_core::mentions::plain_text(&super::you_first(&gryt_core::lang::server(m.body()), me), &|_, _| None);
    let said = said.strip_prefix('@').unwrap_or(&said);
    let line = bare(("sys-line", ix))
        .flex()
        .gap(px(4.0))
        .text_center()
        .when_some(m.created_at_ms(), |d, ms| d.tooltip(crate::ui::tip(crate::full_date(ms))))
        .text_color(rgb(t::NEUTRAL_12))
        .child(crate::ui::lift(if theme { format!("{said}.") } else { said.to_string() }))
        .when_some(m.created_at_ms().filter(|_| !theme), |d, ms| d.child(div().flex_none().text_color(rgb(t::NEUTRAL_11)).child(crate::ui::lift(crate::compact_clock(ms)))))
        .when(theme, |d| {
            d.child(
                div()
                    .id(("change-theme", ix))
                    .role(gpui::Role::Button)
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(t::ACCENT_11))
                    .underline()
                    .cursor_pointer()
                    .child(tr("Change theme"))
                    .on_release(cx.listener(|this, _, _, cx| {
                        this.open_dm_theme();
                        cx.notify();
                    })),
            )
        });
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .relative()
        .child(crate::probe::probe(format!("sys-row:{}", m.message_id)))
        .flex()
        .justify_center()
        .w_full()
        .px(px(24.0))
        .pt(px(14.0))
        .pb(px(6.0))
        .child(line)
        .into_any_element()
}

// Only a DM with one other person can leave names out.
fn one_to_one(m: &Message, view: &Shared) -> bool {
    gryt_core::notification_prefs::is_dm_conversation(&m.conversation_id) && !view.dm_group
}

fn quote(m: &Message, page: &[Message], channels: &[(String, String)], view: &Shared, right: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = m.reply_to.clone()?;
    let quoted = page.iter().find(|q| q.message_id == id);
    let said = gryt_core::chat_view::replied(m.sender_id.as_deref(), m.who(), quoted.map(|q| (q.sender_id.as_deref(), q.who())), &view.me, !one_to_one(m, view));
    let spine = div().absolute().top_0().bottom_0().map(|d| if right { d.right_0() } else { d.left_0() }).w(px(4.0)).rounded_full().bg(gpui::Hsla::from(rgb(t::NEUTRAL_12)).opacity(0.3));
    let card = quoted.map(|_| {
        div()
            .relative()
            .max_w_full()
            .map(|d| if right { d.pr(px(16.0)) } else { d.pl(px(16.0)) })
            .child(spine)
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(18.0))
                    .bg(rgb(if crate::dm_pattern::over_art() { t::NEUTRAL_3 } else { t::NEUTRAL_4 }))
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(20.0))
                    .text_color(rgb(t::NEUTRAL_11))
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(super::reply_preview(quoted, channels, 200)),
            )
    });
    Some(
        div()
            .id(gpui::SharedString::from(format!("reply-quote-{}", m.message_id)))
            .flex()
            .flex_col()
            .max_w_full()
            .when(right, |d| d.items_end())
            .when(!right, |d| d.items_start())
            .gap(px(6.0))
            .pb(px(6.0))
            .cursor_pointer()
            .stop_press()
            .on_release(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.jump_to_message(&id);
                cx.notify();
            }))
            .child(bare(("replied", 0u64)).text_color(rgb(t::NEUTRAL_12)).child(crate::ui::lift(said)))
            .children(card)
            .into_any_element(),
    )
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
    let mine = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let right = mine && crate::message_style::side() == gryt_core::message_style::Side::Right;
    let first = starts_run(messages, ix);
    let last = ix + 1 >= messages.len() || starts_run(messages, ix + 1);
    let id = m.message_id.clone();
    let held = view.hovering.as_deref() == Some(id.as_str());
    // Only the message itself answers the pointer, not the empty room beside it.
    let hovers = |part: u8| {
        let id = super::row_key(&id);
        move |on: &bool, _: &mut gpui::Window, _: &mut gpui::App| crate::chat_motion::set_hovered(&id, part, *on)
    };
    let menu = || {
        let id = id.clone();
        move |this: &mut Client, e: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
            this.open_menu(e.position, &id, None);
            cx.notify();
        }
    };
    let shown = super::bar_shown(&id, held);
    let poll_first = p.body.is_empty() && m.files().is_empty();
    let items = |d: gpui::Div| if right { d.items_end() } else { d.items_start() };

    let corners = {
        let full = px(t::radius_md() + 10.0);
        let (top, bottom) = (if first { full } else { px(JOIN_RADIUS) }, if last { full } else { px(JOIN_RADIUS) });
        if right {
            gpui::Corners { top_left: full, bottom_left: full, top_right: top, bottom_right: bottom }
        } else {
            gpui::Corners { top_right: full, bottom_right: full, top_left: top, bottom_left: bottom }
        }
    };
    let round = move |d: gpui::Div| d.rounded_tl(corners.top_left).rounded_tr(corners.top_right).rounded_bl(corners.bottom_left).rounded_br(corners.bottom_right);
    let fill = crate::appearance::dm_look().map(|l| if mine { l.sent } else { Fill::Solid { color: l.received } });
    let bubble = (!p.body.is_empty()).then(|| {
        // Emoji on their own stand on the chat like a picture.
        if p.emoji_only {
            return div().max_w_full().children(p.body);
        }
        let d = round(div().relative().flex().flex_col().max_w_full().px(px(13.0)).py(px(8.0)));
        let d = match &fill {
            Some(Fill::Screen { colors }) => d.child(crate::dm_pattern::window_onto(colors.clone(), corners)),
            Some(f) => d.bg(crate::dm_theme_sheet::paint(f)),
            None => d.bg(rgb(if mine { t::ACCENT_4 } else { t::NEUTRAL_4 })),
        };
        d.children(p.body).when(p.hidden > 0, |d| d.child(div().flex().child(super::fold_toggle(ix, p.hidden, p.open, cx))))
    });

    let edited = m.was_edited().then(|| bare(("edited", ix)).when_some(m.edited_at_ms(), |d, ms| d.tooltip(crate::ui::tip(trf!("Edited {when}", when = crate::locale_stamp(ms))))).child(tr("edited")));
    let pinned = m.pinned_at.is_some().then(|| bare(("pinned", ix)).flex().items_center().gap_1().child(icons::icon(icons::PUSH_PIN_FILL, 10.0, t::NEUTRAL_11)).child(tr("pinned")));
    let marks = (edited.is_some() || pinned.is_some()).then(|| div().flex().gap(px(6.0)).children(pinned).children(edited));
    let marked = view.jump_mark.as_ref().is_some_and(|(at, until)| *at == id && crate::now_ms() < *until);
    let dim = 1.0 - 0.3 * crate::chat_motion::amount(&format!("failed:{id}"), m.failed, gryt_core::spring::QUICK);
    let attachments = m.attachment_count();
    let reactions = super::reaction_pills(m, view, cx);
    // No time on every message, so it shows beside the one under the pointer.
    let time = m.created_at_ms().map(|ms| {
        div()
            .id(("hover-time-box", ix))
            .when(shown > 0.0, |d| d.on_hover(hovers(8)))
            .absolute()
            .bottom(px(9.0))
            .when(right, |d| d.right(gpui::relative(1.0)).pr(px(8.0)))
            .when(!right, |d| d.left(gpui::relative(1.0)).pl(px(8.0)))
            .opacity(shown.clamp(0.0, 1.0))
            .when(shown <= 0.0, |d| d.invisible())
            .child(bare(("hover-time", ix)).whitespace_nowrap().tooltip(crate::ui::tip(crate::full_date(ms))).child(crate::ui::lift(crate::compact_clock(ms))))
    });

    let boxed = items(div())
        .id(("msg-box", ix))
        .on_hover(hovers(1))
        .on_mouse_down(MouseButton::Right, cx.listener(menu()))
        .relative()
        .opacity(dim)
        .child(crate::probe::probe(format!("msg-box:{}", super::row_key(&id))))
        .flex()
        .flex_col()
        .gap(px(JOIN_GAP))
        .min_w(px(0.0))
        .max_w_full()
        .children((view.dm_group && gryt_core::chat_view::marked_unencrypted(m) && !view.dm_open.as_deref().is_some_and(|d| crate::not_encrypted::marks_hidden(&view.host, d))).then(|| super::unencrypted_dot(ix, right)))
        .children(bubble)
        .children((attachments > 0 && m.files().is_empty()).then(|| bare(("files-count", ix)).child(trn!(attachments, "{count} file", "{count} files"))))
        .children((!m.files().is_empty()).then(|| items(div().flex().flex_col().gap_1()).children(super::attachment_elements(ix, m, view, cx))))
        .children(super::poll_card(ix, m, poll_first, view, cx))
        .children(super::webhook_cards(ix, m, actions, view, cx))
        .children(super::link_cards(ix, m, mine, p.draws_text, false, view, cx).map(|cards| items(div().flex().flex_col().gap_1()).children(cards)))
        .when(marked, |d| d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).right(px(-4.0)).bottom(px(-4.0)).rounded(px(t::radius_md() + 14.0)).border_2().border_color(rgb(t::ACCENT_11))))
        .children(time)
        .child(super::hover_bar(ix, &id, held, p.toolbar, if right { super::BarAt::Right } else { super::BarAt::Left }));

    let named = !one_to_one(m, view) && first && !mine && m.reply_to.is_none();
    let origin = if first { super::origin_tags(ix, m) } else { Vec::new() };
    let above = (named || !origin.is_empty()).then(|| {
        let colour = super::role_colour(view, m.sender_id.as_deref()).unwrap_or(t::NEUTRAL_11);
        let name = || div().font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(colour)).child(crate::ui::lift(m.who().to_string()));
        crate::dm_pattern::pill_on(div())
            .flex()
            .items_center()
            .gap(px(6.0))
            .mb(px(2.0))
            .text_size(px(t::TEXT_XS))
            .line_height(px(18.0))
            .when(named, |d| d.child(super::name_link(m, view, format!("chat-name:{id}"), name(), cx)).children(super::who_tags(ix, m, view)))
            .children(origin)
    });

    let hangs = reactions.is_some() && marks.is_none();
    let column = items(div())
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .max_w(gpui::relative(0.78))
        .children(above)
        .children(quote(m, messages, &p.channels, view, right, cx))
        .child(boxed)
        // Reactions hang over the bubble's bottom edge.
        .children(reactions.map(|r| div().id(("reactions", ix)).on_mouse_down(MouseButton::Right, cx.listener(menu())).relative().self_start().mt(px(-8.0)).ml(px(6.0)).child(r)))
        .children(marks)
        .children(super::thread_button(m, view, cx))
        .children(m.failed.then(|| super::failed_line(m)))
        .children(m.waiting.then(|| bare(("waiting", ix)).child(tr(gryt_core::chat_view::WAITING_LINE))));

    let hanging = if hangs { 20.0 } else { 0.0 };
    let face = (!right).then(|| if last { div().flex_none().w(px(FACE)).pb(px(hanging)).child(super::avatar(m, view, FACE, cx)) } else { div().flex_none().w(px(FACE)) });
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .relative()
        .child(crate::probe::probe(format!("msg-row:{id}")))
        .flex()
        .items_end()
        .gap(px(FACE_GAP))
        .when(right, |d| d.justify_end())
        .w_full()
        .pr(px(14.0))
        .pt(px(if first { 12.0 } else { JOIN_GAP }))
        .children(face)
        .child(column)
        .into_any_element()
}
