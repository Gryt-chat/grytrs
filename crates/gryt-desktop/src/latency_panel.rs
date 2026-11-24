//! `LatencyPanel`, on the Advanced page. Gryt reads WebRTC's stats; here the numbers come from
//! the voice engine on Gryt's own transport, and what it has no counterpart for reads "—".

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::debug_overlay as dbg;

use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};

/// Hidden to start, so a screen share of Settings doesn't show them.
static ADDRESSES_SHOWN: AtomicBool = AtomicBool::new(false);

fn chip(text: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .child(text)
}

fn row(label: &'static str, value: String, colour: Option<u32>) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .items_center()
        .py_1()
        .text_size(px(t::TEXT_XS))
        .child(div().text_color(rgb(t::MUTED)).child(label))
        .child(div().font_family(t::font_mono()).when_some(colour, |d, c| d.text_color(rgb(c))).child(value))
}

fn heading(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).text_color(rgb(t::MUTED)).child(text)
}

fn rating_colour(r: dbg::Rating) -> u32 {
    match r {
        dbg::Rating::NoData => t::NEUTRAL_11,
        dbg::Rating::Excellent => t::SUCCESS_11,
        dbg::Rating::Good => t::SECONDARY_11,
        dbg::Rating::Fair => t::WARNING_11,
        dbg::Rating::Poor => t::DANGER_11,
    }
}

pub fn panel(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let (rtt, buffered) = crate::call_stats::worst();
    let connected = c.shared.lock().expect("ui state").voice_state == gryt_core::voice_lifecycle::Connection::Connected;
    let (rtt, buffered) = if connected { (rtt, buffered) } else { (None, None) };
    let one_way = rtt.map(|r| r / 2.0);
    // `estimatedOneWayMs`: the local pipeline, which the engine doesn't report, plus half the round trip.
    let estimated = one_way;
    let rating = dbg::rating(estimated);
    let sfu = c.shared.lock().expect("ui state").sfu_hosts.first().cloned();
    let shown = ADDRESSES_SHOWN.load(Ordering::Relaxed);
    let dash = || "\u{2014}".to_string();

    let bar = one_way.filter(|v| *v > 0.0).map(|ms| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().h(px(20.0)).rounded(px(t::radius_sm())).overflow_hidden().bg(rgb(t::NEUTRAL_4)).child(div().size_full().bg(rgb(t::SUCCESS_9))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().size(px(8.0)).rounded(px(2.0)).bg(rgb(t::SUCCESS_9)))
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("Network {ms:.1}ms"))),
            )
    });

    let mut col = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().justify_between().items_center().child(div().font_family(t::font_body_medium()).text_size(px(t::TEXT_SM)).child("Voice Latency")).child(chip(dbg::latency_mode_label(c.esports_mode, c.push_to_talk))))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(t::radius_md()))
                .bg(rgb(t::NEUTRAL_3))
                .border_1()
                .border_color(rgb(t::NEUTRAL_5))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).child("Estimated one-way"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().font_family(t::font_mono_semibold()).text_color(rgb(rating_colour(rating))).child(dbg::ms(estimated)))
                                .child(chip(dbg::rating_label(rating))),
                        ),
                )
                .children(bar),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading("Local Pipeline"))
                .child(row("AudioContext base", dash(), None))
                .child(row("AudioContext output", dash(), None))
                .child(row("RNNoise buffer", dash(), None))
                .child(row("Total pipeline", dash(), None)),
        );
    if connected && rtt.is_some() {
        col = col
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(heading("Network"))
                    .child(row("RTT", dbg::ms(rtt), None))
                    .child(row("One-way", dbg::ms(one_way), None))
                    .child(row("Jitter", dash(), None))
                    .child(row("Jitter buffer", dbg::ms(buffered), buffered.filter(|b| *b > 80.0).map(|_| t::WARNING_11))),
            )
            .children(sfu.map(|host| {
                let toggle = ui::button("latency-addresses", ui::Tone::Ghost, ui::Size::XSmall)
                    .child(div().flex().items_center().gap_1().child(icons::icon(icons::EYE_FILL, 14.0, t::MUTED)).child(if shown { "Hide addresses" } else { "Show addresses" }))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                        ADDRESSES_SHOWN.store(!shown, Ordering::Relaxed);
                        cx.notify();
                    }));
                let address = host.trim_start_matches("wss://").trim_start_matches("ws://").to_string();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().flex().justify_between().items_center().child(heading("Connection")).child(toggle))
                    .child(if shown { row("SFU endpoint", address, None) } else { row("SFU endpoint", "Hidden".into(), Some(t::MUTED)) })
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(heading("Transport"))
                    .child(row("Codec", "audio/opus".into(), None))
                    // Gryt measures what went out; the engine doesn't count bytes, so there's nothing to show.
                    .child(row("Bitrate", dash(), None))
                    .child(row("Available out", dash(), None))
                    .child(row("Packets sent / recv", format!("{} / {}", dash(), dash()), None))
                    .child(row("Packets lost", dash(), None)),
            );
    } else {
        col = col.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child("Connect to a voice channel to see network latency metrics."));
    }
    col.into_any_element()
}
