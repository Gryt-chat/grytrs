//! `DebugOverlay`, `MicrophoneDebugOverlay` and the Advanced page that shows it. The
//! overlay reads the voice engine, so WebRTC's own numbers in Gryt's are "—" here.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::theme::{rgb};
use gryt_core::debug_overlay as dbg;

use crate::{icons, theme as t, Client, Shared};

pub static SHOW_ADVANCED: AtomicBool = AtomicBool::new(false);
pub static SHOW_MIC: AtomicBool = AtomicBool::new(false);
pub static SHOW_VIDEO: AtomicBool = AtomicBool::new(false);
pub static SHOW_PEER_LATENCY: AtomicBool = AtomicBool::new(true);

/// `AdvancedSettings`. The latency panel, the experimental voice switch and the
/// peer latency and video overlay toggles aren't here; see PORT.md.
/// `AdvancedSettings`. The port only has Gryt's own voice connection, so the switch for it isn't
/// drawn and the voice quality slider always is.
pub fn advanced_page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let shown = SHOW_ADVANCED.load(Ordering::Relaxed);
    let mut page = crate::user_settings::container()
        .child(crate::user_settings::plain_heading(dbg::ADVANCED_TITLE))
        .child(crate::user_settings::toggle("show-advanced", dbg::SHOW_ADVANCED, dbg::SHOW_ADVANCED_TEXT, shown, |_, on| crate::prefs::set(&SHOW_ADVANCED, on), cx));
    if shown {
        page = page.child(crate::latency_panel::panel(c, cx));
        let kbps = (c.bitrate / 1000).max(0) as u32;
        let (min, max, step) = dbg::VOICE_QUALITY_RANGE;
        page = page
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
            .child(crate::user_settings::group(dbg::voice_quality_title(kbps), dbg::VOICE_QUALITY_TEXT).child(crate::display::slider(
                "voice-quality",
                kbps,
                min,
                max,
                step,
                |c, v| {
                    c.set_bitrate(v as i32 * 1000);
                    crate::user_store_file::set("voiceBitrateKbps", serde_json::json!(v));
                },
                cx,
            )))
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
            .child(div().text_color(rgb(t::MUTED)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(dbg::DIAGNOSTICS))
            .child(crate::user_settings::toggle("show-peer-latency", dbg::SHOW_PEER_LATENCY, dbg::SHOW_PEER_LATENCY_TEXT, SHOW_PEER_LATENCY.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_PEER_LATENCY, on), cx))
            .child(crate::user_settings::toggle("show-mic-overlay", dbg::SHOW_MIC_OVERLAY, dbg::SHOW_MIC_OVERLAY_TEXT, SHOW_MIC.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_MIC, on), cx))
            .child(crate::user_settings::toggle("show-video-overlay", dbg::SHOW_VIDEO_OVERLAY, dbg::SHOW_VIDEO_OVERLAY_TEXT, SHOW_VIDEO.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_VIDEO, on), cx));
    }
    page.into_any_element()
}

fn section(title: &'static str, lines: Vec<AnyElement>) -> gpui::Div {
    div()
        .mb(px(8.0))
        .child(div().text_color(rgb(t::SECONDARY_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).child(title))
        .child(div().ml(px(8.0)).text_size(px(11.0)).flex().flex_col().children(lines))
}

fn line(text: impl Into<gpui::SharedString>) -> AnyElement {
    div().child(text.into()).into_any_element()
}

fn dot(on: bool) -> gpui::Div {
    div().size(px(8.0)).rounded_full().bg(rgb(if on { t::SUCCESS_11 } else { t::DANGER_11 }))
}

/// `DebugOverlay`'s frame: 320 wide, the title with its icon on the left and the status on the right.
fn frame(right: f32, icon: &'static str, title: &'static str, on: bool, status: String) -> gpui::Div {
    div()
        .absolute()
        .top(px(10.0))
        .right(px(right))
        .w(px(320.0))
        .p(px(12.0))
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::NEUTRAL_7))
        // `neutral-a3` behind a 12px blur there. GPUI has no backdrop blur, so this is that
        // tint laid over the app's own background, opaque.
        .bg(rgb(0x1e2029))
        .shadow_md()
        .text_color(rgb(t::NEUTRAL_12))
        .font_family(t::font_mono())
        .text_size(px(12.0))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .gap(px(8.0))
                .mb(px(8.0))
                .pb(px(6.0))
                .border_b_1()
                .border_color(rgb(t::NEUTRAL_7))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(rgb(t::SUCCESS_11))
                        .font_family(t::font_mono_semibold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(icons::icon(icon, 16.0, t::SUCCESS_11))
                        .child(title),
                )
                .child(div().flex().items_center().gap(px(4.0)).text_size(px(10.0)).text_color(rgb(t::NEUTRAL_9)).child(dot(on)).child(status)),
        )
}

fn or_dash(v: Option<f64>, unit: &str, decimals: usize) -> String {
    v.map_or("\u{2014}".to_string(), |v| format!("{v:.decimals$}{unit}"))
}

/// `VideoDebugOverlay`, 680px in from the right as Gryt opens it. The video is Gryt's own
/// transport, so the WebRTC numbers (ICE, RTCP, QP, NACK) have nothing to show and are left out.
pub fn video(view: &Shared) -> Option<AnyElement> {
    if !SHOW_VIDEO.load(Ordering::Relaxed) {
        return None;
    }
    #[cfg(any(windows, target_os = "macos"))]
    let (sending, inbound) = {
        let s = crate::video_send::verb("stats");
        let sending = s.get("sharing").and_then(serde_json::Value::as_bool).unwrap_or(false).then_some(s);
        let inbound: Vec<crate::video_receive::StreamStats> = crate::video_receive::shown().into_iter().filter_map(crate::video_receive::stats_of).collect();
        (sending, inbound)
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let (sending, inbound): (Option<serde_json::Value>, Vec<()>) = (None, Vec::new());
    let connected = view.voice_state == gryt_core::voice_lifecycle::Connection::Connected;
    let has_video = sending.is_some() || !inbound.is_empty();
    let (encoder, decoder) = if cfg!(target_os = "macos") { ("VideoToolbox", "VideoToolbox") } else { ("Media Foundation", "software") };
    let mut panel = frame(360.0, icons::CAMERA_FILL, dbg::VIDEO_TITLE, connected && has_video, dbg::video_status(connected, has_video).to_string()).child(section(
        "Connection:",
        vec![
            line(format!("RTT: {}", dbg::ms(connected.then(crate::call_stats::rtt).flatten()))),
            line("Path: UDP to the SFU (Gryt's own transport)"),
            line(format!("State: {}", format!("{:?}", view.voice_state).to_lowercase())),
        ],
    ));
    if let Some(s) = sending {
        let num = |k: &str| s.get(k).and_then(serde_json::Value::as_f64);
        panel = panel.child(section(
            "Outbound #1:",
            vec![
                line("Codec: H.264"),
                line(format!("FPS: {}", or_dash(num("fps"), "", 0))),
                line(format!("Bitrate: {}", or_dash(num("kbps"), " kbps", 1))),
                line(format!("Target: {}", or_dash(num("targetKbps"), " kbps", 0))),
                line(format!("Encode: {}", or_dash(num("encodeMs"), " ms/frame avg", 2))),
                line(format!("Dropped: {}", or_dash(num("dropped"), "", 0))),
                line(format!("Encoder: {encoder}")),
            ],
        ));
    }
    #[cfg(any(windows, target_os = "macos"))]
    for (i, s) in inbound.iter().enumerate() {
        let title: &'static str = Box::leak(format!("Inbound #{}:", i + 1).into_boxed_str());
        panel = panel.child(section(
            title,
            vec![
                line("Codec: H.264"),
                line(format!("Resolution: {}x{}", s.width, s.height)),
                line(format!("FPS: {:.0}", s.fps)),
                line(format!("Bitrate: {:.1} kbps", s.kbps)),
                line(format!("Decode: {:.2} ms/frame avg", s.decode_ms)),
                line(format!("Behind the sender: {}", or_dash(s.shown_ms.map(f64::from), " ms", 0))),
                line(format!("Freezes: {}", s.freezes)),
                line(format!("Decoder: {decoder}")),
            ],
        ));
    }
    Some(panel.into_any_element())
}

/// `MicrophoneDebugOverlay`, at `DebugOverlay`'s first spot: 340px in from the right, 10 down.
pub fn mic(view: &Shared, c: &Client) -> Option<AnyElement> {
    if !SHOW_MIC.load(Ordering::Relaxed) {
        return None;
    }
    let in_call = view.in_voice.is_some();
    let level = view.members.iter().find(|m| m.id == view.me).map_or(0.0, |m| f64::from(m.level) * 100.0);
    let (muted, deafened) = (view.muted, view.deafened);
    let gate = c.audio.noise_gate;
    let sending = dbg::transmitting(level, gate, muted, deafened);
    let bar = match dbg::volume_level(level) {
        dbg::Level::Hot => t::DANGER_9,
        dbg::Level::Warm => t::WARNING_9,
        dbg::Level::Low => t::SUCCESS_9,
    };
    let with_dot = |label: &'static str, on: bool| div().flex().items_center().gap(px(4.0)).child(label).child(dot(on)).child(dbg::yes_no(on)).into_any_element();
    Some(
        div()
            .absolute()
            .top(px(10.0))
            .right(px(20.0))
            .w(px(320.0))
            .p(px(12.0))
            .rounded(px(t::radius_md()))
            .border_1()
            .border_color(rgb(t::NEUTRAL_7))
            // `neutral-a3` behind a 12px blur there. GPUI has no backdrop blur, so this is that
            // tint laid over the app's own background, opaque.
            .bg(rgb(0x1e2029))
            .shadow_md()
            .text_color(rgb(t::NEUTRAL_12))
            .font_family(t::font_mono())
            .text_size(px(12.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .gap(px(8.0))
                    .mb(px(8.0))
                    .pb(px(6.0))
                    .border_b_1()
                    .border_color(rgb(t::NEUTRAL_7))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_color(rgb(t::SUCCESS_11))
                            .font_family(t::font_mono_semibold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(icons::icon(icons::MICROPHONE_FILL, 16.0, t::SUCCESS_11))
                            .child(dbg::MIC_TITLE),
                    )
                    .child(div().flex().items_center().gap(px(4.0)).text_size(px(10.0)).text_color(rgb(t::NEUTRAL_9)).child(dot(in_call)).child(dbg::status(in_call, &format!("{:?}", view.voice_state).to_lowercase()))),
            )
            .child(section("Audio Levels:", vec![line(format!("Processed: {level:.1}%")), line(format!("dB: {}", dbg::db(level)))]))
            .child(section(
                "Settings:",
                vec![
                    line(format!("Volume: {}%", c.audio.volume.round())),
                    line(format!("Noise Gate: {}%", gate.round())),
                    line(format!("Muted: {}", dbg::yes_no(muted))),
                    line(format!("Deafened: {}", dbg::yes_no(deafened))),
                ],
            ))
            .child(section("Status:", vec![with_dot("Transmitting:", sending), with_dot("Stream Active:", in_call), line(format!("Engine: {}", view.engine))]))
            .child(
                div()
                    .mt(px(8.0))
                    .child(div().text_color(rgb(t::SECONDARY_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).mb(px(4.0)).child("Level:"))
                    .child(div().w_full().h(px(8.0)).rounded(px(4.0)).overflow_hidden().bg(rgb(t::NEUTRAL_7)).child(div().h_full().w(gpui::relative((level.min(100.0) / 100.0) as f32)).bg(rgb(bar))))
                    .child(div().flex().justify_end().mt(px(2.0)).text_size(px(10.0)).text_color(rgb(t::NEUTRAL_9)).child(format!("{level:.1}%"))),
            )
            .child(
                div().mt(px(12.0)).child(section(
                    "Latency:",
                    vec![
                        line(format!("Socket RTT: {}", dbg::whole_ms(view.latency_ms.map(|v| v as f64)))),
                        line(format!("Voice RTT: {}", dbg::ms(crate::call_stats::rtt()))),
                    ],
                )),
            )
            .into_any_element(),
    )
}
