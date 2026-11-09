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

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};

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
        .rounded(px(t::RADIUS_LG))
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
                        .font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD)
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
                        .rounded(px(t::RADIUS_SM))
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

fn pins(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let _ = cx;
    if view.pins.is_empty() {
        return div()
            .px_3()
            .py_4()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::NEUTRAL_10))
            .child("Nothing pinned here yet.")
            .into_any_element();
    }
    div()
        .id("pins-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .children(view.pins.iter().cloned().enumerate().map(|(i, m)| {
            let body: String = m.body().chars().take(300).collect();
            div()
                .id(("pin", i as u64))
                .flex()
                .flex_col()
                .w_full()
                .px_3()
                .py_2()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(t::TEXT_XS))
                        .child(
                            div()
                                .font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(t::NEUTRAL_12))
                                .child(m.who().to_string()),
                        )
                        .child(div().text_color(rgb(t::NEUTRAL_10)).child(clock(&m))),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(body),
                )
        }))
        .into_any_element()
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
            // The field, as the panel draws it: `--gryt-neutral-1` behind a
            // `--gryt-accent-8` border at `--gryt-radius-md`, 34 tall. It
            // shows the query rather than taking it, because this client has
            // one text field and the composer is it.
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_h(px(34.0))
                        .px_2()
                        .py_1()
                        .rounded(px(t::RADIUS_MD))
                        .bg(rgb(t::NEUTRAL_1))
                        .border_1()
                        .border_color(rgb(t::ACCENT_8))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(t::TEXT_SM))
                                .text_color(rgb(if view.search_query.is_empty() {
                                    t::NEUTRAL_10
                                } else {
                                    t::NEUTRAL_12
                                }))
                                .child(if view.search_query.is_empty() {
                                    "Type in the composer and press enter".to_string()
                                } else {
                                    view.search_query.clone()
                                }),
                        ),
                )
                .children((!view.search_query.is_empty()).then(|| {
                    div()
                        .flex()
                        .items_center()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(match total {
                            0 => "No matches".to_string(),
                            1 => "1 match".to_string(),
                            n => format!("{n} matches"),
                        })
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_color(rgb(t::NEUTRAL_11))
                                .child("Newest first"),
                        )
                })),
        )
        .child(
            div()
                .id("search-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(6.0))
                .px(px(10.0))
                .pb_3()
                .overflow_y_scroll()
                .children(hits.into_iter().enumerate().map(|(i, h)| {
                    let channel = names
                        .get(&h.conversation_id)
                        .cloned()
                        .unwrap_or_else(|| h.conversation_id.clone());
                    // `nameOf(hit)`: the server sends a display name only for
                    // a webhook, so everyone else is looked up in the member
                    // list and falls back to the id.
                    let who = h
                        .sender_display_name
                        .clone()
                        .filter(|n| !n.is_empty())
                        .or_else(|| {
                            view.members
                                .iter()
                                .find(|m| m.id == h.sender_server_id)
                                .map(|m| m.name.clone())
                        })
                        .unwrap_or_else(|| h.sender_server_id.clone());
                    let conversation = h.conversation_id.clone();
                    let runs = h.runs();
                    div()
                        .id(("hit", i as u64))
                        .flex()
                        .w_full()
                        .gap(px(10.0))
                        .p(px(10.0))
                        .rounded(px(t::RADIUS_MD))
                        .bg(rgb(t::NEUTRAL_2))
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_6))
                        .text_color(rgb(t::NEUTRAL_12))
                        .cursor_pointer()
                        .hover(|d| d.border_color(rgb(t::ACCENT_8)).bg(rgb(t::NEUTRAL_4)))
                        .child(
                            ui::avatar_frame(32.0)
                                .text_size(px(t::TEXT_XS))
                                .child(t::initial(&who)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(px(6.0))
                                        .text_size(px(t::TEXT_XS))
                                        .child(
                                            div()
                                                .text_size(px(t::TEXT_SM))
                                                .font_family(t::FONT_BODY_SEMIBOLD).font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(who),
                                        )
                                        .child(div().flex_1())
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(rgb(t::NEUTRAL_11))
                                                .child(format!("#{channel}")),
                                        ),
                                )
                                // The server marks the match with two control
                                // characters, so the highlight is its answer
                                // rather than a guess at the snippet.
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .text_size(px(t::TEXT_SM))
                                        .text_color(rgb(t::NEUTRAL_11))
                                        .children(runs.into_iter().map(|(text, matched)| {
                                            div()
                                                .when(matched, |d| {
                                                    d.bg(rgb(t::ACCENT_5))
                                                        .text_color(rgb(t::NEUTRAL_12))
                                                        .rounded(px(3.0))
                                                        .px(px(1.0))
                                                })
                                                .child(text)
                                        })),
                                ),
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
                .rounded(px(t::RADIUS_FULL))
                .bg(rgb(if on { t::ACCENT_9 } else { t::NEUTRAL_5 }))
                .child(
                    div()
                        .size(px(12.0))
                        .ml(px(if on { 14.0 } else { 2.0 }))
                        .rounded(px(t::RADIUS_FULL))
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
                        .rounded(px(t::RADIUS_SM))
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
                    .rounded(px(t::RADIUS_SM))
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
        Panel::Pins => Some(shell("Pinned", pins(view, cx), cx)),
        // `listedConversations`: an empty one shows only while it is open,
        // and then on top. The split into pinned, listed and hidden is
        // `DmSpaceSidebar`'s, which is its own row.
        // `DmSpaceSidebar` draws its own chrome, so it is the pane rather
        // than something inside the panel shell.
        //
        // The column and the info panel are two columns of the messages
        // space there, with the conversation between them. That body is its
        // own row, so they sit next to each other across the root's own
        // `gap-4` — which this row carries itself, being one child.
        Panel::Messages => Some(
            div()
                .flex()
                .flex_none()
                .gap_4()
                .h_full()
                .child(crate::dm_space::column(view, cx))
                .children(crate::dm_info::panel(view, cx))
                .into_any_element(),
        ),
        Panel::Search => Some(shell("Search", search(view, cx), cx)),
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
                .child(crate::emoji_upload::pane(view, &this.emoji_names, cx))
                .children(crate::emoji_upload::queue(view))
                .child(crate::emote_import::pane(
                    view,
                    &this.import_url,
                    &this.import_filter,
                    &this.import_names,
                    cx,
                ))
                .child(crate::emoji_list::pane(view, &this.emoji_name, cx))
                .into_any_element(),
            cx,
        )),
    }
}
