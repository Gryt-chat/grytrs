//! The right-hand panel: pins, search, or settings. One at a time, in the same
//! 280px column, because three panes plus members does not fit a 1020px window.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};

use crate::theme as t;
use crate::{clock, Client, Panel, Shared};

fn shell(title: &str, body: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .w(px(280.0))
        .h_full()
        .flex_none()
        .bg(rgb(t::SURFACE))
        .border_l_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .px_3()
                .h(px(48.0))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.0))
                        .text_color(rgb(t::TEXT))
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .id("close-panel")
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.0))
                        .rounded(px(t::RADIUS_SM))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(div().text_size(px(11.0)).text_color(rgb(t::MUTED)).child("✕"))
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

fn pins(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let body = if view.pins.is_empty() {
        div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p_3()
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(t::MUTED))
                    .child("Nothing pinned here"),
            )
            .into_any_element()
    } else {
        div()
            .id("pins-scroll")
            .flex()
            .flex_col()
            .gap_2()
            .flex_1()
            .p_2()
            .overflow_y_scroll()
            .children(view.pins.iter().cloned().enumerate().map(|(i, m)| {
                let body: String = m.body().chars().take(200).collect();
                div()
                    .id(("pin", i as u64))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded(px(t::RADIUS_SM))
                    .bg(rgb(t::SURFACE_RAISED))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(rgb(t::ACCENT_LIGHT))
                                    .child(m.who().to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(9.0))
                                    .text_color(rgb(t::MUTED))
                                    .child(clock(&m)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(t::TEXT))
                            .child(body),
                    )
            }))
            .into_any_element()
    };
    let _ = cx;
    body
}

fn search(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let hits = view.search_hits.clone();
    let total = view.search_total;
    let names: std::collections::HashMap<String, String> = view
        .channels
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .child(
            div()
                .px_2()
                .py_2()
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED))
                        .child(if view.search_query.is_empty() {
                            "Type in the composer and press enter to search".to_string()
                        } else {
                            format!("{} for \u{201c}{}\u{201d}", match total {
                                0 => "no matches".to_string(),
                                1 => "1 match".to_string(),
                                n => format!("{n} matches"),
                            }, view.search_query)
                        }),
                ),
        )
        .child(
            div()
                .id("search-scroll")
                .flex()
                .flex_col()
                .gap_2()
                .flex_1()
                .min_h(px(0.0))
                .p_2()
                .overflow_y_scroll()
                .children(hits.into_iter().enumerate().map(|(i, h)| {
                    let channel = names
                        .get(&h.conversation_id)
                        .cloned()
                        .unwrap_or_else(|| h.conversation_id.clone());
                    let who = h.sender_display_name.clone().unwrap_or_default();
                    let conversation = h.conversation_id.clone();
                    let runs = h.runs();
                    div()
                        .id(("hit", i as u64))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p_2()
                        .rounded(px(t::RADIUS_SM))
                        .bg(rgb(t::SURFACE_RAISED))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(rgb(t::ACCENT_LIGHT))
                                        .child(who),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.0))
                                        .text_color(rgb(t::MUTED))
                                        .child(format!("#{channel}")),
                                ),
                        )
                        // The match itself is marked by the server with two
                        // control characters, so the hit is highlighted here
                        // rather than guessed at by searching the snippet.
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .children(runs.into_iter().map(|(text, matched)| {
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(rgb(if matched { t::ON_UNREAD } else { t::TEXT }))
                                        .when(matched, |d| {
                                            d.bg(rgb(t::UNREAD)).rounded(px(3.0))
                                        })
                                        .child(text)
                                })),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.open_channel(&conversation);
                                cx.notify();
                            }),
                        )
                }))
        )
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
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_size(px(10.0))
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
            div()
                .id((id, i as u64))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .py(px(3.0))
                .rounded(px(t::RADIUS_SM))
                .bg(rgb(if on { t::ACCENT } else { t::SURFACE_RAISED }))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(if on { t::ACCENT_LIGHT } else { t::SURFACE_HOVER })))
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(rgb(if on { t::ON_ACCENT } else { t::TEXT }))
                        .child(*label),
                )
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
                .rounded(px(8.0))
                .bg(rgb(if on { t::ACCENT } else { t::SURFACE_RAISED }))
                .child(
                    div()
                        .size(px(12.0))
                        .ml(px(if on { 14.0 } else { 2.0 }))
                        .rounded(px(6.0))
                        .bg(rgb(if on { t::ON_ACCENT } else { t::MUTED })),
                ),
        )
        .child(
            div()
                .text_size(px(11.0))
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
        (true, true) => ("engine carrying audio", t::SUCCESS),
        (true, false) => ("engine running, no route yet", t::WARNING),
        _ => ("synthetic levels", t::MUTED),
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
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED))
                        .child("Identity"),
                )
                .child(
                    div()
                        .id("copy-subject")
                        .p_2()
                        .rounded(px(t::RADIUS_SM))
                        .bg(rgb(t::SURFACE_RAISED))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                        .child(
                            div()
                                .text_size(px(9.0))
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
                        .text_size(px(9.0))
                        .text_color(rgb(t::MUTED))
                        .child(format!(
                            "{} · {} permissions{}",
                            if view.role.is_empty() { "no role" } else { &view.role },
                            view.permissions.len(),
                            match view.latency_ms {
                                Some(ms) => format!(" · {ms} ms"),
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
                        .text_size(px(10.0))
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
                    .rounded(px(t::RADIUS_SM))
                    .bg(rgb(t::SURFACE_RAISED))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(t::WARNING))
                            .child("Pictures this client cannot decode"),
                    )
                    .children(bad.into_iter().map(|(mime, n)| {
                        div()
                            .text_size(px(9.0))
                            .text_color(rgb(t::MUTED))
                            .child(format!("{n} × {mime}"))
                    }))
                    .child(
                        div()
                            .text_size(px(9.0))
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
        Panel::Pins => Some(shell("Pinned", pins(view, cx), cx)),
        Panel::Search => Some(shell("Search", search(view, cx), cx)),
        Panel::Settings => Some(shell("Settings", settings(this, view, cx), cx)),
    }
}
