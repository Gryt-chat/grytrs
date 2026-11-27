//! `LocalIdentitySection`: the Security page's recovery key. View the 24 words, or restore from
//! them, which replaces this device's seed and starts the app again, as Gryt reloads.

use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};

enum Panel {
    Words(String),
    Restore,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);

const WORDS_NOTE: &str = "These 24 words can restore your identity. Anyone who has them can use it, so keep them like a password.";

fn close(_: &mut Client) {
    *PANEL.lock().unwrap() = None;
}

fn complain(c: &mut Client, text: String) {
    let mut st = c.shared.lock().expect("ui state");
    crate::toasts::push(&mut st, crate::toasts::line("recovery-key", text, crate::toasts::Tone::Bad, crate::now_ms()));
}

/// `handleShowWords`.
fn show_words(c: &mut Client) {
    match crate::seed_store::seed().and_then(|s| gryt_core::seed::seed_to_words(&s)) {
        Ok(words) => *PANEL.lock().unwrap() = Some(Panel::Words(words)),
        Err(e) => complain(c, e),
    }
}

/// `restoreIdentityFromWords`' writes. The caller starts the app again, since every key in memory is the old seed's.
pub fn become_seed(seed: &[u8; gryt_core::seed::SEED_BYTES]) -> Result<(), String> {
    crate::seed_store::replace(seed)?;
    crate::account_key::set_words_unsaved(false);
    // Knowing the words is what lets a device removed from MLS set up again.
    crate::mls_desktop::clear_removed_everywhere();
    Ok(())
}

/// `handleRestoreWords`: the words' seed in place of this one, then a fresh start.
fn restore(c: &mut Client, cx: &mut Context<Client>) {
    let typed = c.recovery_input.read(cx).text().to_string();
    match gryt_core::seed::words_to_seed(&typed).and_then(|seed| become_seed(&seed)) {
        Ok(()) => crate::crash::relaunch(),
        Err(e) => complain(c, e),
    }
}

fn icon_button(id: &'static str, tone: ui::Tone, glyph: &'static str, label: &'static str, on: impl Fn(&mut Client, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    ui::button(id, tone, ui::Size::Small)
        .gap(px(6.0))
        .child(icons::icon(glyph, 16.0, if tone == ui::Tone::Primary { t::ON_ACCENT } else { t::TEXT }))
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            on(this, cx);
            cx.notify();
        }))
}

pub fn section(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let panel = match &*PANEL.lock().unwrap() {
        Some(Panel::Words(w)) => Some(Some(w.clone())),
        Some(Panel::Restore) => Some(None),
        None => None,
    };
    let warning = crate::pairing::alert(
        crate::pairing::Severity::Warning,
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(div().flex_none().mt(px(2.0)).child(icons::icon(icons::WARNING_FILL, 15.0, t::WARNING_11)))
            .child(div().flex_1().min_w(px(0.0)).child("If you lose this device or clear its data without saving your recovery key, you lose the roles, ownership and history attached to every server you joined without an account. Keep it in a password manager or somewhere else safe.")),
    );
    let buttons = div()
        .flex()
        .flex_wrap()
        .gap_2()
        .child(icon_button("recovery-view", ui::Tone::Primary, icons::EYE_FILL, "View recovery key", |c, _| show_words(c), cx))
        .child(icon_button("recovery-restore", ui::Tone::Neutral, icons::UPLOAD_SIMPLE_REGULAR, "Restore identity", |_, _| {
            let mut p = PANEL.lock().unwrap();
            *p = if matches!(*p, Some(Panel::Restore)) { None } else { Some(Panel::Restore) };
        }, cx));
    let body = match panel {
        Some(Some(words)) => Some(crate::identity_prompts::words_panel(&words, words.clone(), WORDS_NOTE, "Copy recovery key", close, cx).into_any_element()),
        Some(None) => Some(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Paste your 24-word recovery key. Gryt will replace the local identity on this device and reload."))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_size(px(t::TEXT_XS))
                        .child("Recovery key")
                        .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(c.recovery_input.clone())),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(ui::button("recovery-use", ui::Tone::Primary, ui::Size::Small).child("Use recovery key").on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            restore(this, cx);
                            cx.notify();
                        })))
                        .child(ui::button("recovery-cancel", ui::Tone::Neutral, ui::Size::Small).child("Cancel").on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            close(this);
                            cx.notify();
                        }))),
                )
                .into_any_element(),
        ),
        None => None,
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("Recovery key"))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Your recovery key is the identity you use on servers you join without an account. It is one key for every server, and it is the only copy: nothing on our side can bring it back.")),
        )
        .child(warning)
        .child(buttons)
        .children(body)
        .into_any_element()
}
