//! `PushToTalkModal`: push to talk turned on with nothing bound asks for a key or mouse button
//! before anything else. Cancel goes back to voice activity.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::hotkeys as hk;
use gryt_core::push_to_talk as ptt;

use crate::theme::rgb;
use crate::{theme as t, ui, Client};

static OPEN: AtomicBool = AtomicBool::new(false);
static CAPTURED: Mutex<String> = Mutex::new(String::new());

pub fn open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// A key or mouse button pressed while it's open.
pub fn capture(combo: String) {
    *CAPTURED.lock().expect("ptt") = combo;
    crate::wake();
}

pub fn cancel(c: &mut Client) {
    CAPTURED.lock().expect("ptt").clear();
    if c.esports_mode {
        c.esports_mode = false;
        c.apply_audio();
    }
    c.push_to_talk = false;
}

pub fn confirm(cx: &mut gpui::App) {
    let combo = std::mem::take(&mut *CAPTURED.lock().expect("ptt"));
    if !combo.is_empty() {
        crate::hotkeys::set(crate::hotkeys::PTT, combo, cx);
    }
}

pub fn dialog(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let showing = ptt::needs_key(c.push_to_talk_now(), &crate::hotkeys::binding(crate::hotkeys::PTT));
    if OPEN.swap(showing, Ordering::Relaxed) != showing && showing {
        CAPTURED.lock().expect("ptt").clear();
    }
    if !showing {
        return None;
    }
    let captured = CAPTURED.lock().expect("ptt").clone();
    let has = !captured.is_empty();
    let chip = div()
        .min_w(px(120.0))
        .px_4()
        .py_2()
        .rounded_full()
        .bg(rgb(if has { t::SUCCESS_3 } else { t::ACCENT_3 }))
        .text_color(rgb(if has { t::SUCCESS_11 } else { t::ACCENT_11 }))
        .font_family(t::font_mono())
        .text_size(px(16.0))
        .text_center()
        .child(if has { hk::format_combo(&captured) } else { ptt::MODAL_WAITING.to_string() });
    let confirm_button = ui::button("ptt-confirm", ui::Tone::Primary, ui::Size::Small).child(ptt::CONFIRM);
    let confirm_button = if has {
        confirm_button.on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            confirm(cx);
            cx.notify();
        }))
    } else {
        confirm_button.opacity(0.5)
    };
    let card = div()
        .flex()
        .flex_col()
        .gap_2()
        .w(px(450.0))
        .max_w_full()
        .p_4()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(div().text_size(px(18.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::BOLD).child(ptt::MODAL_TITLE))
        .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ui::lift(ptt::MODAL_TEXT)))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .py_4()
                .child(chip)
                .children(has.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ptt::MODAL_CHANGE))),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_3()
                .justify_end()
                .child(ui::button("ptt-cancel", ui::Tone::Neutral, ui::Size::Small).child(ptt::CANCEL).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cancel(this);
                        cx.notify();
                    }),
                ))
                .child(confirm_button),
        );
    Some(
        div()
            .id("ptt-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(crate::theme::rgba(0x06070ab8))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                cancel(this);
                cx.notify();
            }))
            .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(card))
            .into_any_element(),
    )
}
