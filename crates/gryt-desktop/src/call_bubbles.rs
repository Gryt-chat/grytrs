//! `CallBubbles.tsx`: what a person in the call just typed, popping from
//! their tile. The newest is the loudest.
//!
//! Geometry, all of it hard-coded there rather than themed: the stack sits at
//! `left: 14, top: 14, right: 14` inside the tile at `z-index: 3`, with
//! `gap-1.5` between bubbles and items pinned left. A bubble is `#f4f3ff` on
//! `#16151f` at `16px 16px 16px 4px`, `8px 12px` of padding, 14px at weight
//! 600, under a `0 10px 28px rgba(0,0,0,.4)` shadow, and never wider than 88%
//! of the tile. Over a camera it goes frosted instead: `rgba(20,22,30,.62)`
//! behind a `rgba(255,255,255,.18)` border, white text.
//!
//! A quote above the line is 11px weight 700 with a 2px `--gryt-accent` rule
//! down its left. Reactions hang off the corner at `right: -8, bottom: -12`
//! as a pill on `#242439` behind `#3c3a64`. The action row under a hovered
//! bubble is three 28px pills on `#1a1d24` behind `#2b303d`.
//!
//! Two things are not here. `backdropFilter: blur(8px)` has no GPUI element,
//! so the glass variant is the fill and the border without the blur — and
//! nothing in this client turns a camera on yet, so that variant is only
//! reachable from the debug socket. And the three-line clamp is
//! `-webkit-line-clamp`, which GPUI has no equivalent for; the text wraps and
//! the tile clips it.

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{emoji, icons, images, previews, theme as t, Client, Shared};

/// `BUBBLE`, and `GLASS` over it.
const PAPER: u32 = 0xf4f3ff;
const INK: u32 = 0x16151f;
const QUOTE_INK: u32 = 0x6360a0;
const CHIP_FILL: u32 = 0x242439;
const CHIP_BORDER: u32 = 0x3c3a64;
const CHIP_INK: u32 = 0xe3e4ff;
const ACT_FILL: u32 = 0x1a1d24;
const ACT_BORDER: u32 = 0x2b303d;
const ACT_INK: u32 = 0xe0e0e6;

/// The stack over one tile, or nothing when that person has said nothing and
/// is not typing.
pub fn stack(
    view: &Shared,
    user_id: &str,
    tile_width: f32,
    glass: bool,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let bubbles = view.call_bubbles.for_person(user_id);
    let typing = view.call_bubbles.is_typing(user_id);
    if bubbles.is_empty() && !typing {
        return None;
    }
    // `maxWidth: 88%` of the tile, measured off the stack's own box: the
    // insets take 28 of the tile's width before the percentage applies.
    let most = ((tile_width - 28.0) * 0.88).max(0.0);
    let newest = bubbles.len().saturating_sub(1);

    Some(
        div()
            .absolute()
            .left(px(14.0))
            .top(px(14.0))
            .right(px(14.0))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.0))
            .children(
                bubbles
                    .iter()
                    .enumerate()
                    .map(|(ix, b)| pop(&b.id, true, one(view, b, ix < newest, most, glass, cx)))
                    .collect::<Vec<_>>(),
            )
            .children(typing.then(|| pop(&format!("typing-{user_id}"), false, dots(glass))))
            .into_any_element(),
    )
}

fn one(
    view: &Shared,
    b: &gryt_core::call_bubbles::Bubble,
    old: bool,
    most: f32,
    glass: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let hovered = view.bubble_hover.as_deref() == Some(b.id.as_str());
    // `animate={{ opacity: old && hovered !== b.id ? 0.55 : 1, scale: old ? 0.94 : 1 }}`.
    // GPUI can't scale a laid-out box, so an older bubble only fades.
    let faded = old && !hovered;
    let (fill, ink) = if glass { (0x141620, 0xffffff) } else { (PAPER, INK) };

    // `LinkCard`: a link said in the call, as a small card. Until the preview
    // arrives, or if it never does, the bubble itself.
    if let Some(url) = b.url.as_deref()
        && let Some(card) = link_card(view, url, most, cx)
    {
        let id = b.id.clone();
        let leave = b.id.clone();
        return div()
            .id(gpui::SharedString::from(format!("bubble-{}", b.id)))
            .flex()
            .flex_col()
            .items_start()
            .max_w(px(most))
            .when(faded, |d| d.opacity(0.55))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                this.hover_bubble(if *over { Some(&id) } else { None }, &leave);
                cx.notify();
            }))
            .child(card)
            .children(hovered.then(|| actions(b, cx)))
            .into_any_element();
    }

    let body = div()
        .relative()
        .max_w(px(most))
        .px_3()
        .py_2()
        .rounded_tl(px(16.0))
        .rounded_tr(px(16.0))
        .rounded_br(px(16.0))
        .rounded_bl(px(4.0))
        .when(glass, |d| {
            d.bg(rgba(0x1416209e)).border_1().border_color(rgba(0xffffff2e))
        })
        .when(!glass, |d| d.bg(rgb(fill)))
        .shadow_lg()
        .text_size(px(14.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(ink))
        .children(b.quote.as_ref().map(|q| {
            div()
                .mb_1()
                .pl(px(6.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .border_l(px(2.0))
                .border_color(rgb(t::ACCENT_9))
                .text_size(px(11.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(if glass { rgba(0xffffffbf) } else { rgb(QUOTE_INK) })
                .child(emoji::shortcodes(q).into_owned())
        }))
        .child(div().child(emoji::shortcodes(&b.text).into_owned()))
        .children((!b.reactions.is_empty()).then(|| {
            div()
                .absolute()
                .right(px(-8.0))
                .bottom(px(-12.0))
                .flex()
                .items_center()
                .gap_1()
                .rounded_full()
                .px_2()
                .py(px(2.0))
                .bg(rgb(CHIP_FILL))
                .border_1()
                .border_color(rgb(CHIP_BORDER))
                .text_size(px(t::TEXT_XS))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(CHIP_INK))
                .children(b.reactions.iter().map(|r| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(emoji::shortcodes(&r.src).into_owned())
                        .child(r.amount.to_string())
                }))
        }));

    let id = b.id.clone();
    let leave = b.id.clone();
    div()
        .id(gpui::SharedString::from(format!("bubble-{}", b.id)))
        .flex()
        .flex_col()
        .items_start()
        .max_w(px(most))
        .when(faded, |d| d.opacity(0.55))
        .on_hover(cx.listener(move |this, over: &bool, _, cx| {
            this.hover_bubble(if *over { Some(&id) } else { None }, &leave);
            cx.notify();
        }))
        .child(body)
        .children(hovered.then(|| actions(b, cx)))
        .into_any_element()
}

/// Reply, React and Open in chat, only while the pointer is on the bubble.
fn actions(b: &gryt_core::call_bubbles::Bubble, cx: &mut Context<Client>) -> AnyElement {
    div()
        .mt(px(6.0))
        .flex()
        .flex_wrap()
        .gap(px(6.0))
        .children(
            gryt_core::call_bubbles::ACTIONS
                .iter()
                .map(|(kind, label)| {
                    let (kind, id) = (kind.to_string(), b.id.clone());
                    div()
                        .id(gpui::SharedString::from(format!("bubble-{kind}-{}", b.id)))
                        .flex()
                        .h(px(28.0))
                        .items_center()
                        .gap_1()
                        .whitespace_nowrap()
                        .rounded_full()
                        .px(px(10.0))
                        .cursor_pointer()
                        .bg(rgb(ACT_FILL))
                        .border_1()
                        .border_color(rgb(ACT_BORDER))
                        .text_size(px(t::TEXT_XS))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(ACT_INK))
                        .children(
                            (kind == "react")
                                .then(|| icons::icon(icons::HEART_FILL, 11.0, 0xf87171)),
                        )
                        .child(*label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.bubble_action(&kind, &id, window, cx);
                                cx.notify();
                            }),
                        )
                })
                .collect::<Vec<_>>(),
        )
        .into_any_element()
}

/// `initial={{ opacity: 0, scale: 0.8, y: 8 }}` on the 420/30 spring: the fade and the rise, without
/// the scale, which a laid-out box can't take in GPUI. The typing bubble only fades.
fn pop(key: &str, rise: bool, bubble: AnyElement) -> AnyElement {
    let now = crate::now_ms();
    let p = crate::call_motion::sprung(crate::call_motion::BUBBLE, crate::call_motion::mounted(&format!("bubble-{key}"), now), now);
    div().relative().when(rise, |d| d.top(px(8.0 * (1.0 - p)))).opacity(p.clamp(0.0, 1.0)).child(bubble).into_any_element()
}

/// `y: [0, -3, 0]` over 0.9s on repeat, each dot 150ms after the last, on motion's `easeInOut`.
fn bob(now: i64, dot: usize) -> f32 {
    let p = (now - dot as i64 * 150).rem_euclid(900) as f32 / 900.0;
    -3.0 * t::motion_ease_in_out(if p < 0.5 { p * 2.0 } else { 2.0 - p * 2.0 })
}

/// Three dots that bob, 150ms apart, at their three opacities.
fn dots(glass: bool) -> AnyElement {
    let now = crate::now_ms();
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    div()
        .flex()
        .gap_1()
        .rounded_tl(px(14.0))
        .rounded_tr(px(14.0))
        .rounded_br(px(14.0))
        .rounded_bl(px(4.0))
        .px_3()
        .py(px(10.0))
        .when(glass, |d| {
            d.bg(rgba(0x1416209e)).border_1().border_color(rgba(0xffffff2e))
        })
        .when(!glass, |d| d.bg(rgb(PAPER)))
        .children([1.0_f32, 0.7, 0.45].into_iter().enumerate().map(|(i, o)| {
            div()
                .relative()
                .top(px(bob(now, i)))
                .size(px(7.0))
                .rounded_full()
                .bg(if glass { rgb(0xffffff) } else { rgb(QUOTE_INK) })
                .opacity(o)
        }))
        .into_any_element()
}

/// The card a link in the call turns into: 230px wide at `14px 14px 14px
/// 4px`, a 90px picture if there is one, then the title at 13px weight 800
/// over the host. `None` while the preview has not arrived and for good when
/// it will not, which is what falls back to the plain bubble.
fn link_card(
    view: &Shared,
    url: &str,
    most: f32,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let base = format!(
        "{}://{}",
        if view.secure { "https" } else { "http" },
        view.host
    );
    let data = previews::cache().get(&base, &view.token, url)?;
    // `failed || !data?.title` falls through to the bubble, not to a card.
    let title = data.title.clone()?;
    let picture = data
        .image_id
        .as_deref()
        .and_then(|id| view.preview_image_url(id))
        .or_else(|| data.image.clone())
        .and_then(|src| images::cache().get(&src));
    let open = url.to_string();

    Some(
        div()
            .id(gpui::SharedString::from(format!("bubble-card-{url}")))
            .flex()
            .flex_col()
            .w(px(230.0))
            .max_w(px(most))
            .overflow_hidden()
            .cursor_pointer()
            .rounded_tl(px(14.0))
            .rounded_tr(px(14.0))
            .rounded_br(px(14.0))
            .rounded_bl(px(4.0))
            .bg(rgb(PAPER))
            .shadow_lg()
            .children(picture.map(|image| img(image).w_full().h(px(90.0))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(13.0))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .text_color(rgb(INK))
                            .child(title),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(0x4b487c))
                            .child(gryt_core::call_bubbles::card_line(
                                &gryt_core::links::hostname_of(url),
                            )),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| cx.open_url(&open)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod motion_tests {
    #[test]
    fn each_dot_bobs_three_up_and_back_a_step_behind_the_last() {
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(super::bob(0, 0), 0.0));
        assert!(near(super::bob(450, 0), -3.0));
        assert!(near(super::bob(900, 0), 0.0));
        assert!(near(super::bob(600, 1), -3.0));
        assert!(near(super::bob(150, 1), 0.0));
    }
}
