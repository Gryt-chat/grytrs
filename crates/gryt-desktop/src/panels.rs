use gryt_core::trn;
use gryt_core::lang::msg;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::lang::tr;

use crate::icons;
use crate::phone_pages::column;
use crate::theme as t;
use crate::ui;
use crate::{clock, Client, Panel, Shared};

const PANEL_WIDTH: f32 = 380.0;

fn shell(title: &'static str, body: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    if crate::phone_sheet::on() {
        return column(div(), PANEL_WIDTH).child(crate::pages::header("close-panel", tr(title), |c, _, _| crate::phone_pages::close(c), cx)).child(body).into_any_element();
    }
    column(div(), PANEL_WIDTH)
        .overflow_hidden()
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
                        .on_release(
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

pub(crate) fn toggle_pins(c: &Client) {
    if crate::now_ms() - PINS_CLOSED.load(std::sync::atomic::Ordering::Relaxed) >= 100 {
        c.open_panel(Panel::Pins);
    }
}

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
        .map(crate::ui::glass)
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
                .child(tr("Pinned messages")),
        )
        .child(pins(view, cx))
        .into_any_element()
}

pub(crate) fn pins_sheet(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.panel != Panel::Pins || !view.tiny() {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, _, _| close_pins(c));
    let title = div().px_4().pt_6().pb_2().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr("Pinned messages"));
    Some(crate::ui::scrim("pins-sheet").child(crate::ui::dialog(div().flex().flex_col()).pb_4().text_color(rgb(t::TEXT)).child(title).child(pins(view, cx))).into_any_element())
}

fn pins(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let note = || div().px_3().py_4().text_size(px(t::TEXT_SM)).text_color(rgb(t::NEUTRAL_10));
    if !view.pins_loaded {
        if !view.pins_stalled(crate::now_ms()) {
            return note().child(tr("Loading\u{2026}")).into_any_element();
        }
        return note()
            .flex()
            .items_center()
            .gap_3()
            .child(div().flex_1().child(tr("Couldn\u{2019}t load the pinned messages.")))
            .child(
                div()
                    .id("pins-retry")
                    .cursor_pointer()
                    .underline()
                    .text_color(rgb(t::ACCENT_11))
                    .child(tr("Try again"))
                    .on_release(cx.listener(|this, _, _, cx| {
                        this.retry_pins();
                        cx.notify();
                    })),
            )
            .into_any_element();
    }
    if view.pins.is_empty() {
        return note()
            .child(tr("Nothing pinned yet. Right-click a message and pick Pin Message."))
            .into_any_element();
    }
    div()
        .id("pins-scroll")
        .flex()
        .flex_col()
        .max_h(px(384.0))
        .overflow_y_scroll()
        .children(view.pins.iter().cloned().enumerate().map(|(i, m)| {
            let last = i + 1 == view.pins.len();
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
                .when(last, |d| d.rounded_b(t::inner(t::radius_popup())))
                .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                .on_release(cx.listener(move |this, _, _, cx| {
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
            .on_release(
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
        .on_release(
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
                        .child(tr("Identity")),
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
                        .on_release(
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
                            "{} \u{b7} {}{}",
                            if view.role.is_empty() { tr("no role") } else { &view.role },
                            trn!(view.permissions.len(), "{count} permission", "{count} permissions"),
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
                            .child(tr("Pictures this client cannot decode")),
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
                                tr("GPUI carries no AV1 decoder and Gryt re-encodes avatars to \
                                 AVIF, so initials are drawn instead."),
                            ),
                    )
            })
        })
        .child(setting(
            msg("Microphone volume").english(),
            format!("{:.0}%", fx[0]),
            steps("vol", VOLUMES, fx[0], |c, v| c.set_effect(0, v), cx),
        ))
        .child(setting(
            msg("Noise gate").english(),
            if fx[1] == 0.0 { "off".into() } else { format!("{:.0} dB", fx[1]) },
            steps("gate", GATES, fx[1], |c, v| c.set_effect(1, v), cx),
        ))
        .child(toggle("agc", tr("Automatic gain"), fx[4] != 0.0, |c, on| {
            c.set_effect(4, if on { 1.0 } else { 0.0 })
        }, cx))
        .child(toggle("comp", tr("Compressor"), fx[6] != 0.0, |c, on| {
            c.set_effect(6, if on { 1.0 } else { 0.0 })
        }, cx))
        .child(toggle("limiter", tr("Limiter"), fx[8] != 0.0, |c, on| {
            c.set_effect(8, if on { 1.0 } else { 0.0 })
        }, cx))
        .child(setting(
            msg("Output volume").english(),
            format!("{:.0}%", output * 100.0),
            steps("out", OUTPUTS, output as f64, |c, v| c.set_output(v as f32), cx),
        ))
        .child(setting(
            msg("Bitrate").english(),
            format!("{} kbps", bitrate / 1000),
            steps("br", BITRATES, bitrate as f64, |c, v| c.set_bitrate(v as i32), cx),
        ))
        .into_any_element()
}

thread_local! {
    static SHOWN: crate::chat_motion::Ghost<(Panel, bool)> = const { crate::chat_motion::Ghost::new() };
}

// How far the right column's panel is open; a closing one keeps drawing what it showed until it's folded away.
pub fn held(this: &Client, view: &Shared, cx: &mut Context<Client>) -> (Option<AnyElement>, f32) {
    let panel = pane(this, view, cx);
    let a = crate::chat_motion::follow("right-panel", panel.is_some(), gryt_core::spring::PANEL);
    let kept = SHOWN.with(|g| g.hold(panel.is_some().then_some((view.panel, view.dm_search)), a));
    if panel.is_some() || a <= 0.0 {
        return (panel, a);
    }
    let Some((shut, search)) = kept else { return (None, 0.0) };
    let mut gone = view.clone();
    (gone.panel, gone.dm_search) = (shut, search);
    (pane(this, &gone, cx), a)
}

pub fn pane(this: &Client, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    match view.panel {
        Panel::None => None,
        Panel::Pins => None,
        Panel::Messages => view.dm_search.then(|| crate::search_panel::pane(this, view, cx)),
        Panel::Search => Some(crate::search_panel::pane(this, view, cx)),
        Panel::Settings => Some(shell(tr("Voice settings"), settings(this, view, cx), cx)),
        Panel::Emoji => Some(shell(
            tr("Server emoji"),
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
