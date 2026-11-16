//! `TermsPrompt` and `termsGate`. The agreement is kept in the same folder
//! as the bug report's install id, which is this device's `localStorage`.

use crate::{theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::terms as tm;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

static AGREED: AtomicBool = AtomicBool::new(false);
static READ: Once = Once::new();

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
    Some(base.join("gryt-rs").join("terms-agreement.json"))
}

pub fn agreed() -> bool {
    READ.call_once(|| {
        let held = path().and_then(|p| std::fs::read_to_string(p).ok());
        if tm::covers(held.as_deref().and_then(tm::parse_agreement).as_ref(), tm::TERMS_VERSION) {
            AGREED.store(true, Ordering::Relaxed);
        }
    });
    AGREED.load(Ordering::Relaxed)
}

/// Holds until the app restarts even when the file can't be written, and
/// then it asks again.
pub fn agree() {
    AGREED.store(true, Ordering::Relaxed);
    let iso = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Some(p) = path() {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, tm::agreement_json(&iso));
    }
}

fn link(id: &'static str, label: &'static str, url: &'static str, cx: &mut Context<Client>) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(rgb(t::ACCENT))
        .underline()
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

/// `ConfirmDialog` with the terms in it, while a send waits on the answer.
pub fn prompt(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    view.terms_queued.as_ref()?;
    let [before, between, after] = tm::AGREE_PARTS;
    let card = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tm::TITLE))
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .line_height(px(24.0))
                .text_color(rgb(t::MUTED))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .child(before)
                        .child(link("terms-link", tm::TERMS_LINK, tm::TERMS_URL, cx))
                        .child(between)
                        .child(link("guidelines-link", tm::GUIDELINES_LINK, tm::GUIDELINES_URL, cx))
                        .child(after),
                )
                .child(div().mt_2().child(tm::ABUSE)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(ui::button("terms-no", ui::Tone::Neutral, ui::Size::Small).child(tm::NOT_NOW).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.shared.lock().expect("ui state").terms_queued = None;
                        cx.notify();
                    }),
                ))
                .child(ui::button("terms-yes", ui::Tone::Primary, ui::Size::Small).child(tm::AGREE).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.agree_to_terms(window, cx);
                        cx.notify();
                    }),
                )),
        );
    Some(
        div()
            .id("terms-prompt")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .child(card)
            .into_any_element(),
    )
}
