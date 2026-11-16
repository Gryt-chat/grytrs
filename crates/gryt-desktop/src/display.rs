//! `DisplaySettings`, `@gryt/ui`'s Slider, and the two sizes the chat reads.
//! One value each for the app, like `useTheme`'s; they live in memory here.

use gpui::{div, prelude::*, px, relative, AnyElement, Bounds, Context, MouseButton, Pixels};
use crate::theme::{rgb};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use crate::{theme as t, Client};

/// `theme.chatFontSize`, 10 to 24, default 16.
static CHAT_FONT: AtomicU32 = AtomicU32::new(16);
/// `theme.emojiSize`, 12 to 96, default 64.
static EMOJI_SIZE: AtomicU32 = AtomicU32::new(64);

pub fn chat_font() -> f32 {
    CHAT_FONT.load(Ordering::Relaxed) as f32
}

pub fn emoji_size() -> f32 {
    EMOJI_SIZE.load(Ordering::Relaxed) as f32
}

pub fn set_chat_font(px: u32) {
    CHAT_FONT.store(px.clamp(10, 24), Ordering::Relaxed);
    crate::local_store::save(|t| t.set_chat_font_size(f64::from(px)));
}

pub fn set_emoji_size(px: u32) {
    EMOJI_SIZE.store(px.clamp(12, 96), Ordering::Relaxed);
    crate::local_store::save(|t| t.set_emoji_size(f64::from(px)));
}

/// What was stored, before the first frame. `ThemeSettings` already clamped and rounded them.
pub fn load(t: &gryt_core::theme::settings::ThemeSettings) {
    CHAT_FONT.store(t.chat_font_size.clamp(10.0, 24.0) as u32, Ordering::Relaxed);
    EMOJI_SIZE.store(t.emoji_size.clamp(12.0, 96.0) as u32, Ordering::Relaxed);
}

/// Each track's bounds from the last paint, so a press can be turned into a value.
static TRACKS: Mutex<Option<HashMap<&'static str, Bounds<Pixels>>>> = Mutex::new(None);

fn value_at(id: &'static str, x: Pixels, min: u32, max: u32, step: u32) -> Option<u32> {
    let held = TRACKS.lock().expect("slider tracks");
    let b = held.as_ref()?.get(id)?;
    let w = f32::from(b.size.width).max(1.0);
    let f = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
    let raw = min as f32 + f * (max - min) as f32;
    let stepped = ((raw - min as f32) / step as f32).round() as u32 * step + min;
    Some(stepped.clamp(min, max))
}

/// `Slider`: a 6px track on `--gryt-surface-raised` with the accent filled up
/// to the value, and a 16px thumb in the text colour centred on it, inside
/// `py-2`. A press jumps to where it lands and a drag follows the pointer
/// while it stays over the control.
pub fn slider(
    id: &'static str,
    value: u32,
    min: u32,
    max: u32,
    step: u32,
    on_change: impl Fn(&mut Client, u32) + Clone + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    let f = if max > min { (value.clamp(min, max) - min) as f32 / (max - min) as f32 } else { 0.0 };
    let (down, moved) = (on_change.clone(), on_change);
    div()
        .id(id)
        .w_full()
        .py_2()
        .cursor_pointer()
        .child(
            div()
                .relative()
                .w_full()
                .h(px(6.0))
                .rounded_full()
                .bg(rgb(t::SURFACE_RAISED))
                .child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            TRACKS.lock().expect("slider tracks").get_or_insert_with(HashMap::new).insert(id, bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(div().absolute().left_0().top_0().h_full().w(relative(f)).rounded_full().bg(rgb(t::ACCENT)))
                .child(div().absolute().top(px(-5.0)).left(relative(f)).ml(px(-8.0)).size(px(16.0)).rounded_full().bg(rgb(t::TEXT))),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                // A press here is the slider's, not a click outside a menu it sits in.
                cx.stop_propagation();
                if let Some(v) = value_at(id, e.position.x, min, max, step) {
                    down(this, v);
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
            if e.pressed_button != Some(MouseButton::Left) {
                return;
            }
            if let Some(v) = value_at(id, e.position.x, min, max, step) {
                moved(this, v);
                cx.notify();
            }
        }))
        .into_any_element()
}

fn setting(title: &'static str, readout: String, control: AnyElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(title))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(readout)),
        )
        .child(control)
}

/// `DisplaySettings`, less the UI scale, which this port can't back: it draws
/// in fixed pixels rather than rems.
pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let font = CHAT_FONT.load(Ordering::Relaxed);
    let emoji = EMOJI_SIZE.load(Ordering::Relaxed);
    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(crate::user_settings::heading("Display"))
        .child(
            setting("Chat font size", format!("{font}px"), slider("chat-font-size", font, 10, 24, 1, |_, v| set_chat_font(v), cx)).child(
                div()
                    .text_size(px(font as f32))
                    .line_height(px(font as f32 * 1.5))
                    .text_color(rgb(t::MUTED))
                    .child(format!("Preview text at {font}px")),
            ),
        )
        .child(
            setting("Standalone emoji size", format!("{emoji}px"), slider("standalone-emoji-size", emoji, 12, 96, 4, |_, v| set_emoji_size(v), cx)).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_1()
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Preview:"))
                    .child(div().text_size(px(emoji as f32)).line_height(px(emoji as f32 * 1.25)).child("\u{1f600}")),
            ),
        )
        .into_any_element()
}
