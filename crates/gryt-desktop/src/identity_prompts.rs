//! `IdentityClaimPrompt`, `KeyResetDialog` and `SaveWordsDialog`. The
//! dialogs draw here. What their answers do needs a signed-in account or MLS,
//! which the port has neither of, so those say so.

use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::identity_prompts as ip;

pub(crate) fn backdrop(id: &'static str, popup: impl IntoElement) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000099))
        .backdrop_blur(px(t::BACKDROP_BLUR))
        .child(popup)
        .into_any_element()
}

/// `Dialog.Popup`: a column with 16px between its children, on top of
/// whatever margins they carry.
pub(crate) fn popup(width: f32) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(width))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
}

pub(crate) fn title(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text_size(px(t::TEXT_BASE))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(text.into())
}

pub(crate) fn button(
    id: &'static str,
    tone: ui::Tone,
    size: ui::Size,
    label: &'static str,
    on: impl Fn(&mut Client) + 'static,
    cx: &mut Context<Client>,
) -> gpui::Stateful<gpui::Div> {
    ui::button(id, tone, size).child(label).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            on(this);
            cx.notify();
        }),
    )
}

/// `IdentityClaimPrompt`: 36rem, and the buttons in a row because the card
/// is wider than the 33rem the container query switches at.
pub fn claim(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (server, last_used) = view.claim_ask.clone()?;
    let (before, name, after) = ip::claim_description(&server, last_used, crate::now_ms());
    let close = |c: &mut Client| c.shared.lock().expect("ui state").claim_ask = None;
    let p = popup(576.0)
        .child(title(ip::CLAIM_TITLE))
        .child(
            div()
                .mt_2()
                .mb_3()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(
                    gpui::StyledText::new(format!("{before}{name}{after}")).with_highlights(vec![(
                        before.len()..before.len() + name.len(),
                        gpui::HighlightStyle { color: Some(rgb(t::TEXT).into()), ..Default::default() },
                    )]),
                ),
        )
        .child(div().mb_3().text_size(px(t::TEXT_SM)).child(ip::CLAIM_MOVE))
        .child(div().mb_3().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ip::CLAIM_WARN))
        .child(div().mb_4().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ip::CLAIM_LATER_NOTE))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap_2()
                .child(div().mr_auto().child(button("claim-later", ui::Tone::Ghost, ui::Size::Small, ip::CLAIM_POSTPONE, close, cx)))
                .child(button("claim-no", ui::Tone::Neutral, ui::Size::Small, ip::CLAIM_NO, move |c| {
                    close(c);
                    c.say_not_ported("Keeping a guest apart from an account");
                }, cx))
                .child(button("claim-yes", ui::Tone::Primary, ui::Size::Small, ip::CLAIM_YES, move |c| {
                    close(c);
                    c.say_not_ported("Moving a guest to an account");
                }, cx)),
        );
    Some(backdrop("claim-prompt", p))
}

/// `KeyResetDialog`, 28rem.
pub fn key_reset(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let asking = std::collections::HashSet::new();
    let pending = ip::pending(&view.key_resets, &asking, &view.key_seen)?.clone();
    let seen = ip::seen_key(&pending);
    let close = move |c: &mut Client| {
        c.shared.lock().expect("ui state").key_seen.insert(seen.clone());
    };
    let p = popup(448.0)
        .child(title(ip::RESET_TITLE))
        .child(
            div()
                .mt_3()
                .flex()
                .flex_col()
                .gap_3()
                .text_size(px(t::TEXT_SM))
                .child(ip::reset_body(&pending.host, pending.at))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button("reset-stop", ui::Tone::Danger, ui::Size::Medium, ip::RESET_STOP, |c| {
                            c.say_not_ported("Stopping a key reset");
                        }, cx))
                        .child(button("reset-me", ui::Tone::Neutral, ui::Size::Medium, ip::RESET_ME, close, cx)),
                ),
        );
    Some(backdrop("key-reset", p))
}

/// `SaveWordsDialog`, 30rem: the ask, then the words.
pub fn save_words(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shown = view.save_words.as_ref()?;
    let body = match shown {
        None => div()
            .flex()
            .flex_col()
            .gap_3()
            .child(ip::WORDS_INTRO)
            .child(ip::WORDS_STEP)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(button("words-save", ui::Tone::Primary, ui::Size::Medium, ip::WORDS_SAVE, crate::account_key::show_words, cx))
                    .child(button("words-later", ui::Tone::Ghost, ui::Size::Medium, ip::WORDS_LATER, crate::account_key::remind_later, cx)),
            ),
        Some(words) => {
            let copy = words.clone();
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(words_panel(words, copy, ip::WORDS_NOTE, "Copy", |c| c.shared.lock().expect("ui state").save_words = Some(None), cx))
                .child(div().flex().flex_wrap().gap_2().child(button(
                    "words-done",
                    ui::Tone::Primary,
                    ui::Size::Medium,
                    ip::WORDS_DONE,
                    crate::account_key::words_saved,
                    cx,
                )))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ip::WORDS_WHERE))
        }
    };
    let p = popup(480.0)
        .child(title(if shown.is_some() { ip::WORDS_TITLE } else { ip::WORDS_LOCKED_TITLE }))
        .child(div().mt_3().text_size(px(t::TEXT_SM)).child(body));
    Some(backdrop("save-words", p))
}

/// Show as code, open in whichever panel is on screen.
static QR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const FILE_NAME: &str = "Gryt recovery key.txt";

/// `recoveryKeyFileText`: the words, then how to use them.
fn file_text(words: &str) -> String {
    [
        "Gryt recovery key",
        "",
        words.trim(),
        "",
        "These 24 words are your encryption key. On a new device, sign in to Gryt and choose",
        "\"My phone isn't here\" and type them in, or scan the QR code from Your devices on a device that has your key.",
        "",
        "Keep this file private. Anyone with these words can read your encrypted messages and act as you.",
        "",
    ]
    .join("\n")
}

/// Save as file: the save panel, opened in Downloads.
fn save_file(words: String, cx: &mut Context<Client>) {
    let dir = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_default();
    let picked = cx.prompt_for_new_path(&dir, Some(FILE_NAME));
    cx.spawn(async move |_, _| {
        if let Ok(Ok(Some(path))) = picked.await {
            if let Err(e) = std::fs::write(&path, file_text(&words)) {
                println!("words    couldn't save {}: {e}", path.display());
            }
        }
    })
    .detach();
}

/// `RecoveryWordsPanel`: the 24 words, to copy, save as a file or scan.
pub(crate) fn words_panel(words: &str, copy: String, note: &'static str, copy_label: &'static str, hide: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(note))
        .child(
            div()
                .p_3()
                .rounded(px(t::radius_md()))
                .bg(rgb(t::SURFACE_RAISED))
                .font_family(t::font_mono())
                .text_size(px(t::TEXT_SM))
                .line_height(px(t::TEXT_SM * 1.625))
                .child(words.to_string()),
        )
        .children(QR.load(std::sync::atomic::Ordering::Relaxed).then(|| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(crate::linking::qr_code(words))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Scan this from the Gryt app on your new device."))
        }))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child({
                    let words = words.to_string();
                    ui::button("words-file", ui::Tone::Neutral, ui::Size::Small).child("Save as file").on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| save_file(words.clone(), cx)),
                    )
                })
                .child(button(
                    "words-qr",
                    ui::Tone::Neutral,
                    ui::Size::Small,
                    if QR.load(std::sync::atomic::Ordering::Relaxed) { "Hide code" } else { "Show as code" },
                    |_| {
                        QR.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                    },
                    cx,
                ))
                .child(
                    ui::button("words-copy", ui::Tone::Neutral, ui::Size::Small)
                        .gap(px(6.0))
                        .child(icons::icon(icons::COPY_SIMPLE_REGULAR, 16.0, t::TEXT))
                        .child(crate::ui::lift(copy_label))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                            }),
                        ),
                )
                .child(button("words-hide", ui::Tone::Neutral, ui::Size::Small, "Hide", hide, cx)),
        )
}
