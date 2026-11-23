//! The right-hand panel: search, pins, or settings.
//!
//! Search is `SearchPanel.tsx`: a 380px `--gryt-neutral-3` card at
//! `--gryt-radius-lg`, a header with a 1px rule under it, and hit cards on
//! `--gryt-neutral-2` with a `--gryt-neutral-6` border, matches marked in
//! `--gryt-accent-5`.
//!
//! Pins is `PinsButton.tsx`'s popover list, which in the real client hangs off
//! the header button. Here it is a panel so it has somewhere to live; the rows
//! are that popover's — `px-3 py-2`, name over a three-line clamp, hovering to
//! `--gryt-neutral-4`.
//!
//! Settings has no counterpart: Gryt's is a modal with its own fifty-odd
//! components. What is here drives the voice engine and says what this client
//! cannot decode, and it is this port's own.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::icons;
use crate::theme as t;
use crate::ui;
use crate::{clock, Client, Panel, Shared};

/// `PANEL_WIDTH` in `SearchPanel.tsx`.
const PANEL_WIDTH: f32 = 380.0;

fn shell(title: &str, body: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(PANEL_WIDTH))
        .h_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .p_3()
                .border_b_1()
                .border_color(rgb(t::NEUTRAL_6))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::NEUTRAL_12))
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .id("close-panel")
                        .flex()
                        .flex_none()
                        .items_center()
                        .p_1()
                        .rounded(px(t::radius_sm()))
                        .cursor_pointer()
                        .text_color(rgb(t::NEUTRAL_11))
                        .hover(|d| d.text_color(rgb(t::NEUTRAL_12)))
                        .child(icons::icon(icons::X_BOLD, 14.0, t::NEUTRAL_11))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.open_panel(Panel::None);
                                cx.notify();
                            }),
                        ),
                ),
        )
        .child(body)
        .into_any_element()
}

static PINS_CLOSED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub(crate) fn close_pins(c: &Client) {
    PINS_CLOSED.store(crate::now_ms(), std::sync::atomic::Ordering::Relaxed);
    c.shared.lock().expect("ui state").panel = Panel::None;
}

/// The pin button's press: a press with the list out is also a press outside it, which just shut it.
pub(crate) fn toggle_pins(c: &Client) {
    if crate::now_ms() - PINS_CLOSED.load(std::sync::atomic::Ordering::Relaxed) >= 100 {
        c.open_panel(Panel::Pins);
    }
}

/// `PinsButton`'s popup: `w-80 p-0` under the button, `side="bottom" align="end" sideOffset={6}`.
// shortcut: no Loading or failed state.
pub(crate) fn pins_popover(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id("pins-popover")
        .absolute()
        .top(px(30.0))
        .right_0()
        .w(px(320.0))
        .flex()
        .flex_col()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .overflow_hidden()
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            close_pins(this);
            cx.notify();
        }))
        .child(
            div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(rgb(t::NEUTRAL_6))
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child("Pinned messages"),
        )
        .child(pins(view, cx))
        .into_any_element()
}

fn pins(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    if view.pins.is_empty() {
        return div()
            .px_3()
            .py_4()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::NEUTRAL_10))
            .child("Nothing pinned yet. Right-click a message and pick Pin Message.")
            .into_any_element();
    }
    div()
        .id("pins-scroll")
        .flex()
        .flex_col()
        .max_h(px(384.0))
        .overflow_y_scroll()
        .children(view.pins.iter().cloned().enumerate().map(|(i, m)| {
            let body: String = m.body().chars().take(300).collect();
            let id = m.message_id.clone();
            div()
                .id(("pin", i as u64))
                .flex()
                .flex_col()
                .w_full()
                .px_3()
                .py_2()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    close_pins(this);
                    this.jump_to_message(&id);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(t::TEXT_XS))
                        .child(
                            div()
                                .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(t::NEUTRAL_12))
                                .child(m.who().to_string()),
                        )
                        .child(div().text_color(rgb(t::NEUTRAL_10)).child(clock(&m))),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .text_color(rgb(t::NEUTRAL_11))
                        .line_clamp(3)
                        .child(body),
                )
        }))
        .into_any_element()
}

/// One labelled control row.
fn setting(label: &str, value: String, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::TEXT))
                        .child(value),
                ),
        )
        .child(control)
        .into_any_element()
}

/// A row of fixed steps rather than a drag handle. A slider in GPUI is its own
/// element with its own hit testing, and steps are what these values take.
fn steps(
    id: &'static str,
    options: &'static [(&'static str, f64)],
    current: f64,
    set: impl Fn(&mut Client, f64) + 'static + Copy,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .flex()
        .gap_1()
        .children(options.iter().enumerate().map(|(i, (label, value))| {
            let value = *value;
            let on = (current - value).abs() < 0.001;
            ui::button(
                (id, i as u64),
                if on { ui::Tone::Primary } else { ui::Tone::Neutral },
                ui::Size::XSmall,
            )
            .flex_1()
            .px_2()
            .text_size(px(t::TEXT_2XS))
            .child(*label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    set(this, value);
                    cx.notify();
                }),
            )
        }))
        .into_any_element()
}

fn toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    set: impl Fn(&mut Client, bool) + 'static + Copy,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .py(px(3.0))
        .cursor_pointer()
        .child(
            div()
                .flex()
                .items_center()
                .w(px(28.0))
                .h(px(16.0))
                .flex_none()
                .rounded(px(t::radius_full()))
                .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_5 }))
                .child(
                    div()
                        .size(px(12.0))
                        .ml(px(if on { 14.0 } else { 2.0 }))
                        .rounded(px(t::radius_full()))
                        .bg(rgb(if on { t::ON_ACCENT } else { t::NEUTRAL_9 })),
                ),
        )
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::TEXT))
                .child(label),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                set(this, !on);
                cx.notify();
            }),
        )
        .into_any_element()
}

const VOLUMES: &[(&str, f64)] = &[("50%", 50.0), ("100%", 100.0), ("150%", 150.0), ("200%", 200.0)];
const GATES: &[(&str, f64)] = &[("off", 0.0), ("-60", -60.0), ("-45", -45.0), ("-30", -30.0)];
const BITRATES: &[(&str, f64)] = &[
    ("24k", 24000.0),
    ("48k", 48000.0),
    ("64k", 64000.0),
    ("96k", 96000.0),
];
const OUTPUTS: &[(&str, f64)] = &[("25%", 0.25), ("50%", 0.5), ("100%", 1.0), ("150%", 1.5)];

fn settings(this: &Client, view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let fx = this.effects;
    let output = this.output_gain;
    let bitrate = this.bitrate;
    let engine = match (this.real_voice, this.routed) {
        (true, true) => ("engine carrying audio", t::SUCCESS_9),
        (true, false) => ("engine running, no route yet", t::WARNING_9),
        _ => ("synthetic levels", t::NEUTRAL_11),
    };
    div()
        .id("settings-scroll")
        .flex()
        .flex_col()
        .gap_3()
        .flex_1()
        .min_h(px(0.0))
        .p_3()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child("Identity"),
                )
                .child(
                    div()
                        .id("copy-subject")
                        .p_2()
                        .rounded(px(t::radius_sm()))
                        .bg(rgb(t::NEUTRAL_2))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                        .child(
                            div()
                                .text_size(px(t::TEXT_2XS))
                                .text_color(rgb(t::TEXT))
                                .child(view.subject.clone()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                let subject =
                                    this.shared.lock().expect("ui state").subject.clone();
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(subject));
                                this.shared.lock().expect("ui state").status =
                                    "subject copied".into();
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_2XS))
                        .text_color(rgb(t::MUTED))
                        .child(format!(
                            "{} \u{b7} {} permissions{}",
                            if view.role.is_empty() { "no role" } else { &view.role },
                            view.permissions.len(),
                            match view.latency_ms {
                                Some(ms) => format!(" \u{b7} {ms} ms"),
                                None => String::new(),
                            }
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().size(px(6.0)).rounded(px(3.0)).bg(rgb(engine.1)))
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(engine.0),
                ),
        )
        .children({
            let bad = crate::images::cache().unreadable();
            (!bad.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded(px(t::radius_sm()))
                    .bg(rgb(t::NEUTRAL_2))
                    .child(
                        div()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::WARNING_11))
                            .child("Pictures this client cannot decode"),
                    )
                    .children(bad.into_iter().map(|(mime, n)| {
                        div()
                            .text_size(px(t::TEXT_2XS))
                            .text_color(rgb(t::MUTED))
                            .child(format!("{n} \u{d7} {mime}"))
                    }))
                    .child(
                        div()
                            .text_size(px(t::TEXT_2XS))
                            .text_color(rgb(t::MUTED))
                            .child(
                                "GPUI carries no AV1 decoder and Gryt re-encodes avatars to \
                                 AVIF, so initials are drawn instead.",
                            ),
                    )
            })
        })
        .child(setting(
            "Microphone volume",
            format!("{:.0}%", fx[0]),
            steps("vol", VOLUMES, fx[0], |c, v| c.set_effect(0, v), cx),
        ))
        .child(setting(
            "Noise gate",
            if fx[1] == 0.0 { "off".into() } else { format!("{:.0} dB", fx[1]) },
            steps("gate", GATES, fx[1], |c, v| c.set_effect(1, v), cx),
        ))
        .child(toggle("agc", "Automatic gain", fx[4] != 0.0, |c, on| {
            c.set_effect(4, if on { 1.0 } else { 0.0 })
        }, cx))
        .child(toggle("comp", "Compressor", fx[6] != 0.0, |c, on| {
            c.set_effect(6, if on { 1.0 } else { 0.0 })
        }, cx))
        .child(toggle("limiter", "Limiter", fx[8] != 0.0, |c, on| {
            c.set_effect(8, if on { 1.0 } else { 0.0 })
        }, cx))
        .child(setting(
            "Output volume",
            format!("{:.0}%", output * 100.0),
            steps("out", OUTPUTS, output as f64, |c, v| c.set_output(v as f32), cx),
        ))
        .child(setting(
            "Bitrate",
            format!("{} kbps", bitrate / 1000),
            steps("br", BITRATES, bitrate as f64, |c, v| c.set_bitrate(v as i32), cx),
        ))
        .into_any_element()
}

pub fn pane(this: &Client, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    match view.panel {
        Panel::None => None,
        // `PinsButton` is a popover under its button, which `chat.rs` draws; the member list stays.
        Panel::Pins => None,
        // `dmSpace`: the column takes the channel list's slot and the info
        // panel the member list's, so this slot draws nothing of its own.
        Panel::Messages => view.dm_search.then(|| crate::search_panel::pane(this, view, cx)),
        Panel::Search => Some(crate::search_panel::pane(this, view, cx)),
        Panel::Settings => Some(shell("Voice settings", settings(this, view, cx), cx)),
        Panel::Emoji => Some(shell(
            "Server emoji",
            // `ServerEmojisTab`: the upload box, then the list.
            div()
                .id("emoji-tab")
                .flex()
                .flex_col()
                .gap_4()
                .flex_1()
                .min_h(px(0.0))
                .p_3()
                .overflow_y_scroll()
                .child(crate::emoji_upload::tab(view, &this.emoji_fields(), cx))
                .into_any_element(),
            cx,
        )),
    }
}
