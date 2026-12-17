use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::rgb;
use gryt_core::guest_claims::Decision;
use gryt_core::identity_prompts as ip;

pub(crate) fn backdrop(id: &'static str, popup: impl IntoElement) -> AnyElement {
    crate::ui::scrim(id)
        .child(popup)
        .into_any_element()
}

pub(crate) fn popup(width: f32) -> gpui::Div {
    let panel = div().flex().flex_col().gap_4().w(px(width)).max_w_full().p(px(20.0)).rounded(px(t::radius_surface()));
    let panel = match t::dialog_glass() {
        Some(g) => {
            let alpha = (g.opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
            let panel = panel.bg(gpui::rgba((t::SURFACE << 8) | alpha)).backdrop_blur(px(g.blur));
            if g.lens == gpui::BackdropLens::default() { panel } else { panel.backdrop_lens(g.lens) }
        }
        None => panel.bg(rgb(t::SURFACE)),
    };
    panel.border_1().border_color(rgb(t::BORDER)).text_color(rgb(t::TEXT))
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
) -> crate::fade::Fade {
    ui::button(id, tone, size).child(label).on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
            on(this);
            cx.notify();
        }),
    )
}

pub fn claim(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (server, last_used) = view.claim_ask.clone()?;
    let (before, name, after) = ip::claim_description(&server, last_used, crate::now_ms());
    let host = view.host.clone();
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
                .child(div().mr_auto().child(button("claim-later", ui::Tone::Ghost, ui::Size::Small, ip::CLAIM_POSTPONE, crate::guest_claim::postpone, cx)))
                .child(button("claim-no", ui::Tone::Neutral, ui::Size::Small, ip::CLAIM_NO, {
                    let host = host.clone();
                    move |c| crate::guest_claim::answer(c, &host, Decision::No)
                }, cx))
                .child(button("claim-yes", ui::Tone::Primary, ui::Size::Small, ip::CLAIM_YES, move |c| {
                    crate::guest_claim::answer(c, &host, Decision::Yes)
                }, cx)),
        );
    Some(backdrop("claim-prompt", p))
}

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

static QR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const FILE_NAME: &str = "Gryt recovery key.txt";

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

fn save_file(words: String, cx: &mut Context<Client>) {
    let dir = std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_default();
    let picked = cx.prompt_for_new_path(&dir, Some(FILE_NAME));
    cx.spawn(async move |this, cx| {
        if let Ok(Ok(Some(path))) = picked.await {
            if let Err(e) = write_private(&path, file_text(&words).as_bytes()) {
                let _ = this.update(cx, |c, cx| {
                    let text = format!("Couldn't save your recovery key: {e}");
                    crate::toasts::push(&mut c.shared.lock().expect("ui state"), crate::toasts::line("recovery-key-file", text, crate::toasts::Tone::Bad, crate::now_ms()));
                    cx.notify();
                });
            }
        }
    })
    .detach();
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut f = options.open(path)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.set_len(0)?;
    std::io::Write::write_all(&mut f, bytes)
}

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
                                let copied = copy.clone();
                                cx.spawn(async move |_, cx| {
                                    cx.background_executor().timer(std::time::Duration::from_secs(60)).await;
                                    let _ = cx.update(|cx| {
                                        if cx.read_from_clipboard().and_then(|i| i.text()).as_deref() == Some(copied.as_str()) {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new()));
                                        }
                                    });
                                })
                                .detach();
                            }),
                        ),
                )
                .child(button("words-hide", ui::Tone::Neutral, ui::Size::Small, "Hide", hide, cx)),
        )
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_recovery_file_is_owner_only_and_never_follows_a_link() {
        let dir = std::env::temp_dir().join(format!("gryt-words-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("words.txt");
        std::fs::write(&file, "older and longer contents").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::write_private(&file, b"new").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(super::write_private(&link, b"via link").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
