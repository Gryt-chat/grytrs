//! `SoundSettings`: one sound's switch, volume, preset and uploaded file, as the Voice and
//! Notifications pages show it.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::sound::{preset_id_of, preset_value};

use crate::sounds::Spec;
use crate::theme::rgb;
use crate::{icons, theme as t, toasts, ui, Client};

/// `maxSizeBytes`: an uploaded sound is kept in the user store as a data URL.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

fn store(key: &str, value: serde_json::Value) {
    crate::user_store_file::set(key, value);
}

fn reset_button(id: (&'static str, usize), tip: String, live: bool, on: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    let button = ui::icon_button(id, ui::Tone::Ghost, ui::Size::XSmall)
        .aria_label(tip.clone())
        .tooltip(ui::tip(tip))
        .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 12.0, t::TEXT));
    if !live {
        return button.opacity(0.5).into_any_element();
    }
    button
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            on(this);
            cx.notify();
        }))
        .into_any_element()
}

fn small_label(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(text))
}

pub fn row(id: &'static str, spec: &'static Spec, label: &'static str, description: &'static str, cx: &mut Context<Client>) -> AnyElement {
    let enabled = spec.enabled();
    let volume = spec.volume();
    let stored = spec.stored();
    let chosen = preset_id_of(stored.as_deref()).map(str::to_string);
    let uploaded = stored.is_some() && chosen.is_none();
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(ui::lift(description)))
        .child(ui::switch((id, 0usize), enabled).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            store(spec.enabled, serde_json::json!(!enabled));
            cx.notify();
        })));
    let mut col = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(label)))
        .child(head);
    if !enabled {
        return col.into_any_element();
    }
    let reset_to = spec.reset_to;
    col = col.child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().items_center().justify_between().child(small_label("Volume")).child(reset_button(
                (id, 2),
                format!("Reset to default ({reset_to}%)"),
                volume != reset_to,
                move |_| store(spec.volume, serde_json::json!(reset_to)),
                cx,
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(crate::display::slider(id, volume, 0, 100, 1, move |_, v| {
                        store(spec.volume, serde_json::json!(v));
                        // shortcut: a ringtone plays once when the slider settles; Gryt's loops while it's dragged.
                        crate::sounds::preview_when_still(spec, v);
                    }, cx)))
                    .child(div().min_w(px(36.0)).text_size(px(t::TEXT_SM)).line_height(px(20.0)).child(ui::lift(format!("{volume}%")))),
            ),
    );
    if let Some(presets) = spec.presets {
        let current = if uploaded { "custom".to_string() } else { chosen.clone().unwrap_or_else(|| presets[0].0.to_string()) };
        let label_of = |id: &str| presets.iter().find(|(p, _)| *p == id).map_or("Your file", |(_, l)| *l).to_string();
        let mut options: Vec<(String, bool, crate::select::Pick)> = presets
            .iter()
            .map(|(pid, plabel)| {
                let next = (*pid != presets[0].0).then(|| preset_value(pid));
                let pick: crate::select::Pick = std::rc::Rc::new(move |_: &mut Client| {
                    store(spec.file, next.clone().map_or(serde_json::Value::Null, serde_json::Value::String));
                    // Picking one plays it, so the list can be listened through.
                    crate::sounds::preview(spec, next.as_deref(), volume);
                });
                (plabel.to_string(), current == *pid, pick)
            })
            .collect();
        if uploaded {
            options.push(("Your file".into(), true, std::rc::Rc::new(|_: &mut Client| {})));
        }
        col = col.child(div().flex().flex_col().gap_2().child(small_label("Sound")).child(crate::select::select(id, label_of(&current), options, cx)));
    }
    col = col.child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().items_center().justify_between().child(small_label("Custom Sound File")).child(reset_button(
                (id, 3),
                "Reset to default sound".into(),
                stored.is_some(),
                move |_| store(spec.file, serde_json::Value::Null),
                cx,
            )))
            .child(
                ui::button((id, 1usize), ui::Tone::Neutral, ui::Size::Small)
                    .w_full()
                    .child(ui::lift(if uploaded { "Change File" } else { "Choose File" }))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| choose(spec, label, volume, cx))),
            )
            .when(uploaded, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .text_color(rgb(t::SUCCESS))
                        .child(icons::icon(icons::CHECK_REGULAR, 12.0, t::SUCCESS))
                        .child(ui::lift("Custom sound file loaded")),
                )
            }),
    );
    col.into_any_element()
}

fn toast(c: &Client, text: String, tone: toasts::Tone) {
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("sound-file", text, tone, crate::now_ms()));
}

/// `handleFileUpload`: the platform picker, a 1MB cap, then the file as a data URL, played once.
// shortcut: Gryt says these in a dialog; the port says them in a toast.
fn choose(spec: &'static Spec, label: &'static str, volume: u32, cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, cx| {
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if size > MAX_FILE_BYTES {
                toast(this, format!("File Too Large: please choose a file smaller than 1MB. Your file: {:.2}MB", size as f64 / 1024.0 / 1024.0), toasts::Tone::Bad);
                return;
            }
            let Ok(bytes) = std::fs::read(&path) else { return };
            use base64::Engine as _;
            let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
                Some("wav") => "audio/wav",
                Some("m4a" | "aac" | "mp4") => "audio/mp4",
                Some("ogg" | "oga") => "audio/ogg",
                Some("aif" | "aiff") => "audio/aiff",
                _ => "audio/mpeg",
            };
            let url = format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
            store(spec.file, serde_json::Value::String(url.clone()));
            crate::sounds::preview(spec, Some(&url), volume);
            toast(this, format!("{label} sound file saved successfully"), toasts::Tone::Good);
            cx.notify();
        });
    })
    .detach();
}
