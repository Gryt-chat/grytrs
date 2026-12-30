use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::smileys as sm;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::{theme as t, ui, Client};

pub static ON: AtomicBool = AtomicBool::new(true);
static DISABLED: Mutex<Vec<String>> = Mutex::new(Vec::new());

const ACCENT_A3: u32 = 0x968aff24;
const NEUTRAL_A2: u32 = 0xbed4ff0d;
const NEUTRAL_A6: u32 = 0xb3c8ff29;

pub fn convert(text: &str) -> String {
    if !ON.load(Ordering::Relaxed) {
        return text.to_string();
    }
    sm::preprocess(text, &DISABLED.lock().expect("smileys"))
}

pub fn set_on(on: bool) {
    crate::prefs::set(&ON, on);
}

pub fn load(store: &gryt_core::user_store::UserStore) {
    let off = store.get("disabledSmileys", serde_json::json!([]));
    *DISABLED.lock().expect("smileys") = off.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
}

fn save(off: &[String]) {
    crate::user_store_file::set("disabledSmileys", serde_json::json!(off));
}

// The emoji pack, like the picker: a Segoe UI Emoji glyph takes Direct2D about 2 ms to draw the first time.
fn face(glyph: &'static str, cx: &mut Context<Client>) -> AnyElement {
    crate::emoji_pack::picture(glyph, 16.0 * 1.25, cx).unwrap_or_else(|| {
        if crate::emoji_pack::in_pack(glyph) {
            crate::chat::loading_emoji(16.0 * 1.25)
        } else {
            div().text_size(px(16.0)).line_height(gpui::relative(1.4)).child(glyph).into_any_element()
        }
    })
}

fn chip(code: &'static str, active: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let glyph = crate::emoji::by_name(code)?;
    Some(
        div()
            .id(code)
            .flex()
            .items_center()
            .gap_1()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(rgba(NEUTRAL_A6))
            .bg(rgba(if active { ACCENT_A3 } else { NEUTRAL_A2 }))
            .when(!active, |d| d.opacity(0.4))
            .cursor_pointer()
            .text_size(px(13.0))
            .line_height(px(13.0 * 1.4))
            .child(div().flex_none().flex().items_center().h(px(16.0 * 1.4)).child(face(glyph, cx)))
            .child(div().font_family(t::font_mono()).text_color(rgb(t::NEUTRAL_11)).child(sm::primary(code)))
            .on_release(
                cx.listener(move |_, _, _, cx| {
                    let mut off = DISABLED.lock().expect("smileys");
                    match off.iter().position(|c| c == code) {
                        Some(at) => {
                            off.remove(at);
                        }
                        None => off.push(code.to_string()),
                    }
                    save(&off);
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

pub fn section(group: impl Fn(&'static str, &'static str) -> gpui::Div, cx: &mut Context<Client>) -> AnyElement {
    let on = ON.load(Ordering::Relaxed);
    let off: Vec<String> = DISABLED.lock().expect("smileys").clone();
    let switch = group(tr(sm::TITLE), tr(sm::TEXT)).child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(24.0))
            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(ui::lift(gryt_core::user_settings::enable_label(tr(sm::TITLE)))))
            .child(ui::switch("smiley-conversion", on).on_release(
                cx.listener(move |_, _, _, cx| {
                    set_on(!on);
                    cx.notify();
                }),
            )),
    );
    let mut col = div().flex().flex_col().gap_3().child(switch);
    if on {
        let buttons = div()
            .flex()
            .gap_2()
            .child(ui::button("smileys-all-on", ui::Tone::Neutral, ui::Size::XSmall).child(tr(sm::ENABLE_ALL)).on_release(
                cx.listener(|_, _, _, cx| {
                    DISABLED.lock().expect("smileys").clear();
                    save(&[]);
                    cx.notify();
                }),
            ))
            .child(ui::button("smileys-all-off", ui::Tone::Neutral, ui::Size::XSmall).child(tr(sm::DISABLE_ALL)).on_release(
                cx.listener(|_, _, _, cx| {
                    let all: Vec<String> = sm::CATEGORIES.iter().flat_map(|(_, c)| c.iter().map(|s| s.to_string())).collect();
                    save(&all);
                    *DISABLED.lock().expect("smileys") = all;
                    cx.notify();
                }),
            ));
        let mut list = div().flex().flex_col().gap_3().pl_1().child(buttons);
        for (label, codes) in sm::CATEGORIES {
            let chips: Vec<AnyElement> = codes.iter().filter_map(|c| chip(c, !off.iter().any(|o| o == c), cx)).collect();
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).text_color(rgb(t::MUTED)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(tr(*label))))
                    .child(div().flex().flex_wrap().gap_2().children(chips)),
            );
        }
        list = list
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
            .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr(sm::FOOT)));
        col = col.child(list);
    }
    col.into_any_element()
}
