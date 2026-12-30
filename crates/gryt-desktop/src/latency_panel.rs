use gryt_core::trf;
use gryt_core::lang::{msg, tr};
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use gryt_core::call_timeline;
use gryt_core::debug_overlay as dbg;

use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};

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
    let denoise = c.denoising();
    let devices = crate::call_stats::devices().filter(|_| connected);
    let devices_ms = devices.map(|(mic, out)| f64::from(mic + out));
    let estimated = gryt_core::call_timeline::one_way_ms(denoise, devices_ms, crate::call_stats::worst_path().filter(|_| connected));
    let rating = dbg::rating(estimated);
    let sfu = c.shared.lock().expect("ui state").sfu_hosts.first().cloned();
    let shown = ADDRESSES_SHOWN.load(Ordering::Relaxed);
    let dash = || "\u{2014}".to_string();

    let bar = one_way.filter(|v| *v > 0.0).map(|ms| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().h(px(20.0)).rounded(px(t::radius_sm())).overflow_hidden().bg(rgb(t::NEUTRAL_4)).child(div().size_full().rounded(px(t::radius_sm())).bg(rgb(t::SUCCESS_9))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().size(px(8.0)).rounded(px(2.0)).bg(rgb(t::SUCCESS_9)))
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(trf!("Network {ms}ms", ms = format!("{ms:.1}")))),
            )
    });

    let mut col = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().flex().justify_between().items_center().child(div().font_family(t::font_body_medium()).text_size(px(t::TEXT_SM)).child(tr("Voice Latency"))).child(chip(dbg::latency_mode_label(c.esports_mode, c.push_to_talk))))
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
                        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).child(tr("Estimated one-way")))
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
                .child(heading(msg("Local Pipeline").english()))
                .child(row(tr("Packet size"), dbg::ms(Some(call_timeline::PACKET_MS)), None))
                .child(row(tr("Noise suppression"), if denoise { dbg::ms(Some(call_timeline::DENOISE_MS)) } else { tr("Off").into() }, None))
                .children(devices.map(|(mic, _)| row(tr("Mic buffer"), dbg::ms(Some(f64::from(mic))), None)))
                .children(devices.map(|(_, out)| row(tr("Speaker buffer"), dbg::ms(Some(f64::from(out))), None)))
                .when(devices.is_none(), |d| d.child(row(tr("Mic and speaker"), tr("Not counted").into(), Some(t::MUTED))))
                .child(row(tr("Total pipeline"), dbg::ms(Some(call_timeline::send_side_ms(denoise) + devices_ms.unwrap_or(0.0))), None)),
        )
        .child(
            ui::button("latency-call-reports", ui::Tone::Ghost, ui::Size::XSmall)
                .child(tr("Open call reports"))
                .on_release(cx.listener(|_, _, _, _| {
                    if let Some(dir) = crate::call_stats::reports_dir().filter(|d| std::fs::create_dir_all(d).is_ok()) {
                        let _ = crate::sealed_files::system_open(&dir, false).spawn();
                    }
                })),
        );
    if connected && rtt.is_some() {
        col = col
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(heading(msg("Network").english()))
                    .child(row("RTT", dbg::ms(rtt), None))
                    .child(row("One-way", dbg::ms(one_way), None))
                    .child(row(tr("Jitter"), dash(), None))
                    .child(row(tr("Jitter buffer"), dbg::ms(buffered), buffered.filter(|b| *b > 80.0).map(|_| t::WARNING_11))),
            )
            .children(sfu.map(|host| {
                let toggle = ui::button("latency-addresses", ui::Tone::Ghost, ui::Size::XSmall)
                    .child(div().flex().items_center().gap_1().child(icons::icon(icons::EYE_FILL, 14.0, t::MUTED)).child(if shown { tr("Hide addresses") } else { tr("Show addresses") }))
                    .on_release(cx.listener(move |_, _, _, cx| {
                        ADDRESSES_SHOWN.store(!shown, Ordering::Relaxed);
                        cx.notify();
                    }));
                let address = host.trim_start_matches("wss://").trim_start_matches("ws://").to_string();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().flex().justify_between().items_center().child(heading(msg("Connection").english())).child(toggle))
                    .child(if shown { row(tr("SFU endpoint"), address, None) } else { row(tr("SFU endpoint"), tr("Hidden").into(), Some(t::MUTED)) })
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(heading(msg("Transport").english()))
                    .child(row(tr("Codec"), "audio/opus".into(), None))
                    .child(row(tr("Bitrate"), dash(), None))
                    .child(row(tr("Available out"), dash(), None))
                    .child(row(tr("Packets sent / recv"), format!("{} / {}", dash(), dash()), None))
                    .child(row(tr("Packets lost"), dash(), None)),
            );
    } else {
        col = col.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Connect to a voice channel to see network latency metrics.")));
    }
    col.into_any_element()
}
