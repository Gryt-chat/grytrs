use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use gryt_core::identity_backup;

use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};

#[derive(Clone)]
enum Panel {
    Words(String),
    Restore,
    UnlockFile(String),
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);
static UNLOCKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const WORDS_NOTE: &str = "These 24 words can restore your identity. Anyone who has them can use it, so keep them like a password.";

fn close(_: &mut Client) {
    *PANEL.lock().unwrap() = None;
}

fn complain(c: &mut Client, text: String) {
    let mut st = c.shared.lock().expect("ui state");
    crate::toasts::push(&mut st, crate::toasts::line("recovery-key", text, crate::toasts::Tone::Bad, crate::now_ms()));
}

fn show_words(c: &mut Client) {
    match crate::seed_store::seed().and_then(|s| gryt_core::seed::seed_to_words(&s)) {
        Ok(words) => *PANEL.lock().unwrap() = Some(Panel::Words(words)),
        Err(e) => complain(c, e),
    }
}

pub fn become_seed(seed: &[u8; gryt_core::seed::SEED_BYTES]) -> Result<(), String> {
    crate::seed_store::replace(seed)?;
    crate::seed_store::put_imported_keys(&[])?;
    crate::account_key::set_words_unsaved(false);
    crate::mls_desktop::clear_removed_everywhere();
    Ok(())
}

fn import(text: &str) -> Result<usize, String> {
    let restored = identity_backup::restore(text)?;
    if let Some(seed) = &restored.seed {
        crate::seed_store::replace(seed)?;
    }
    let none = restored.restored_names().err();
    let count = restored.keys.len();
    let mut keys = crate::seed_store::imported_keys()?;
    for k in restored.keys {
        keys.retain(|o| o.scope != k.scope);
        keys.push(k);
    }
    crate::seed_store::put_imported_keys(&keys)?;
    if let Some(e) = none {
        return Err(e);
    }
    crate::mls_desktop::clear_removed_everywhere();
    Ok(count)
}

fn apply_backup(c: &mut Client, text: &str) {
    match import(text) {
        Ok(n) => {
            close(c);
            let mut st = c.shared.lock().expect("ui state");
            let text = format!("Restored {n} identit{}. Reloading\u{2026}", if n == 1 { "y" } else { "ies" });
            crate::toasts::push(&mut st, crate::toasts::line("recovery-key", text, crate::toasts::Tone::Good, crate::now_ms()));
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                crate::crash::relaunch();
            });
        }
        Err(e) => complain(c, e),
    }
}

fn pick_file(cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |c, cx| {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    if identity_backup::is_locked(&text) {
                        c.backup_password_input.update(cx, |f, cx| f.set_text_quietly("", cx));
                        *PANEL.lock().unwrap() = Some(Panel::UnlockFile(text));
                    } else {
                        apply_backup(c, &text);
                    }
                }
                Err(e) => complain(c, e.to_string()),
            }
            cx.notify();
        });
    })
    .detach();
}

fn unlock_file(c: &mut Client, cx: &mut Context<Client>) {
    let Some(Panel::UnlockFile(raw)) = PANEL.lock().unwrap().clone() else { return };
    let password = c.backup_password_input.read(cx).text().to_string();
    if password.is_empty() {
        return complain(c, "Enter the backup file's password first.".into());
    }
    if UNLOCKING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let unlocked = cx.background_executor().spawn(async move { identity_backup::unlock(&raw, &password) });
    cx.spawn(async move |this, cx| {
        let unlocked = unlocked.await;
        UNLOCKING.store(false, std::sync::atomic::Ordering::Relaxed);
        let _ = this.update(cx, |c, cx| {
            match unlocked {
                Ok(text) => apply_backup(c, &text),
                Err(e) => complain(c, e),
            }
            cx.notify();
        });
    })
    .detach();
}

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
    let panel = PANEL.lock().unwrap().clone();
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
        Some(Panel::Words(words)) => Some(crate::identity_prompts::words_panel(&words, words.clone(), WORDS_NOTE, "Copy recovery key", close, cx).into_any_element()),
        Some(Panel::Restore) => Some(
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
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap_1()
                        .border_t_1()
                        .border_color(rgb(t::BORDER))
                        .pt_3()
                        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Have an older Gryt backup file?"))
                        .child(ui::button("recovery-import-file", ui::Tone::Ghost, ui::Size::Small).child("Import backup file").on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| pick_file(cx)))),
                )
                .into_any_element(),
        ),
        Some(Panel::UnlockFile(_)) => Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Enter the password for this older backup file."))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_size(px(t::TEXT_XS))
                        .child("Backup file password")
                        .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(c.backup_password_input.clone())),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child({
                            let busy = UNLOCKING.load(std::sync::atomic::Ordering::Relaxed);
                            let button = ui::button("recovery-unlock-file", ui::Tone::Neutral, ui::Size::Small).child(if busy { "Importing\u{2026}" } else { "Import identity" });
                            if busy {
                                button.opacity(0.5).cursor_default()
                            } else {
                                button.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    unlock_file(this, cx);
                                    cx.notify();
                                }))
                            }
                        })
                        .child(ui::button("recovery-unlock-cancel", ui::Tone::Neutral, ui::Size::Small).child("Cancel").on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            close(this);
                            this.backup_password_input.update(cx, |f, cx| f.set_text_quietly("", cx));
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
