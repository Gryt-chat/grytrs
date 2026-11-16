//! `MessageStyleSettings`, and the choice the chat reads. Both are kept on this device, in
//! `local_store` under Gryt's `theme.*` keys.

use crate::{theme as t, Client};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};
use gryt_core::message_style::{self as ms, Side, Style};
use std::sync::atomic::{AtomicU8, Ordering};

static STYLE: AtomicU8 = AtomicU8::new(0);
static SIDE: AtomicU8 = AtomicU8::new(0);

pub fn style() -> Style {
    match STYLE.load(Ordering::Relaxed) {
        1 => Style::Compact,
        2 => Style::Bubbles,
        _ => Style::Cozy,
    }
}

pub fn side() -> Side {
    if SIDE.load(Ordering::Relaxed) == 1 { Side::Right } else { Side::Left }
}

fn hold_style(s: Style) {
    STYLE.store(match s { Style::Cozy => 0, Style::Compact => 1, Style::Bubbles => 2 }, Ordering::Relaxed);
}

fn hold_side(s: Side) {
    SIDE.store(if s == Side::Right { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn set_style(s: Style) {
    hold_style(s);
    let v = match s { Style::Cozy => "cozy", Style::Compact => "compact", Style::Bubbles => "bubbles" };
    crate::local_store::save(|t| t.set_message_style(v));
}

pub fn set_side(s: Side) {
    hold_side(s);
    crate::local_store::save(|t| t.set_own_message_side(if s == Side::Right { "right" } else { "left" }));
}

/// What was stored, before the first frame.
pub fn load(t: &gryt_core::theme::settings::ThemeSettings) {
    hold_style(match t.message_style.as_str() { "compact" => Style::Compact, "bubbles" => Style::Bubbles, _ => Style::Cozy });
    hold_side(if t.own_message_side == "right" { Side::Right } else { Side::Left });
}

fn bar(width: f32, colour: u32, height: f32) -> gpui::Div {
    div().flex_none().w(px(width)).h(px(height)).rounded(px(3.0)).bg(rgb(colour))
}

fn dot(colour: u32) -> gpui::Div {
    div().flex_none().size(px(16.0)).rounded_full().bg(rgb(colour))
}

/// `Preview`: drawn shapes, only there to show the layout.
fn preview(style: Style, side: Side) -> AnyElement {
    let rows = [(ms::OTHERS[0], 110.0, false), (ms::MINE, 80.0, true), (ms::OTHERS[1], 130.0, false)];
    div()
        .flex()
        .flex_col()
        .gap(px(if style == Style::Compact { 9.0 } else { 11.0 }))
        .p(px(12.0))
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_2))
        .children(rows.into_iter().map(|(colour, width, mine)| {
            let right = mine && side == Side::Right;
            let line = div().flex().items_center().when(right, |d| d.justify_end());
            match style {
                Style::Compact => line.gap(px(6.0)).child(bar(14.0, t::NEUTRAL_6, 5.0)).child(bar(22.0, colour, 6.0)).child(bar(width, t::NEUTRAL_9, 6.0)),
                Style::Bubbles => line
                    .gap(px(8.0))
                    .when(!right, |d| d.child(dot(colour)))
                    .child(bar(width, if mine { t::ACCENT_9 } else { t::NEUTRAL_5 }, 18.0).rounded(px(8.0))),
                Style::Cozy => div()
                    .flex()
                    .gap(px(8.0))
                    .when(right, |d| d.flex_row_reverse())
                    .child(dot(colour))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .when(right, |d| d.items_end())
                            .child(bar(30.0, t::NEUTRAL_7, 6.0))
                            .child(bar(width, t::NEUTRAL_9, 6.0)),
                    ),
            }
        }))
        .into_any_element()
}

/// `Choice`: a radio drawn as a card, `flex: 1 1 180px`.
fn choice(id: String, checked: bool, label: &'static str, hint: &'static str, art: AnyElement, pick: impl Fn() + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_col()
        .flex_grow(1.0)
        .flex_basis(px(180.0))
        .min_w(px(0.0))
        .gap(px(10.0))
        .p(px(10.0))
        .cursor_pointer()
        .rounded(px(t::radius_lg()))
        .border_2()
        .border_color(rgb(if checked { t::ACCENT_9 } else { t::NEUTRAL_5 }))
        .bg(rgb(t::NEUTRAL_3))
        .child(art)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(crate::ui::lift(label)))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(crate::ui::lift(hint))),
        )
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            pick();
            crate::wake();
            cx.notify();
        }))
        .into_any_element()
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let (now_style, now_side) = (style(), side());
    let styles: Vec<AnyElement> = ms::STYLES
        .iter()
        .map(|&(s, label, hint)| choice(format!("style-{label}"), now_style == s, label, hint, preview(s, now_side), move || set_style(s), cx))
        .collect();
    let sides: Vec<AnyElement> = ms::SIDES
        .iter()
        .map(|&(s, label, hint)| choice(format!("side-{label}"), now_side == s, label, hint, preview(now_style, s), move || set_side(s), cx))
        .collect();
    crate::user_settings::container()
        .child(crate::user_settings::heading(ms::TITLE))
        .child(crate::user_settings::group(ms::STYLE_GROUP, ms::STYLE_TEXT).child(div().flex().flex_wrap().gap(px(12.0)).children(styles)))
        .child(crate::user_settings::group(ms::SIDE_GROUP, ms::SIDE_TEXT).child(div().flex().flex_wrap().gap(px(12.0)).children(sides)))
        .into_any_element()
}
