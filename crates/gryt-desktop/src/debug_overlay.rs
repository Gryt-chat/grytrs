use gryt_core::lang::msg;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::theme::{rgb};
use gryt_core::debug_overlay as dbg;

use crate::{float_window as fw, icons, theme as t, Client, Shared};

pub static SHOW_ADVANCED: AtomicBool = AtomicBool::new(false);
pub static SHOW_MIC: AtomicBool = AtomicBool::new(false);
pub static SHOW_VIDEO: AtomicBool = AtomicBool::new(false);
pub static SHOW_BROWSER: AtomicBool = AtomicBool::new(false);
pub static SHOW_PEER_LATENCY: AtomicBool = AtomicBool::new(true);

pub fn advanced_page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let shown = SHOW_ADVANCED.load(Ordering::Relaxed);
    let mut page = crate::user_settings::container()
        .child(crate::user_settings::plain_heading(dbg::ADVANCED_TITLE))
        .child(crate::user_settings::toggle("show-advanced", dbg::SHOW_ADVANCED, gryt_core::lang::tr(dbg::SHOW_ADVANCED_TEXT), shown, |_, on| crate::prefs::set(&SHOW_ADVANCED, on), cx));
    if shown {
        page = page.child(crate::latency_panel::panel(c, cx));
        let kbps = (c.bitrate / 1000).max(0) as u32;
        let (min, max, step) = dbg::VOICE_QUALITY_RANGE;
        page = page
            .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
            .child(crate::user_settings::group_with(msg("Voice quality"), dbg::voice_quality_title(kbps), dbg::VOICE_QUALITY_TEXT).child(crate::display::slider(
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
            .child(crate::user_settings::toggle("show-video-overlay", dbg::SHOW_VIDEO_OVERLAY, dbg::SHOW_VIDEO_OVERLAY_TEXT, SHOW_VIDEO.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_VIDEO, on), cx))
            .child(crate::user_settings::toggle("show-browser-overlay", dbg::SHOW_BROWSER_OVERLAY, gryt_core::lang::tr(dbg::SHOW_BROWSER_OVERLAY_TEXT), SHOW_BROWSER.load(Ordering::Relaxed), |_, on| crate::prefs::set(&SHOW_BROWSER, on), cx))
            .child(crate::user_settings::toggle("draw-browser-pages", dbg::DRAW_BROWSER_PAGES, gryt_core::lang::tr(dbg::DRAW_BROWSER_PAGES_TEXT), crate::drawn_page::ON.load(Ordering::Relaxed), |_, on| crate::prefs::set(&crate::drawn_page::ON, on), cx))
            .child(crate::user_settings::toggle("page-engine", dbg::PAGE_ENGINE, gryt_core::lang::tr(dbg::PAGE_ENGINE_TEXT), crate::page_engine::ON.load(Ordering::Relaxed), |_, on| crate::prefs::set(&crate::page_engine::ON, on), cx));
    }
    page.into_any_element()
}

fn section(title: impl Into<gpui::SharedString>, lines: Vec<AnyElement>) -> gpui::Div {
    div()
        .mb(px(8.0))
        .child(div().text_color(rgb(t::SECONDARY_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).child(title.into()))
        .child(div().ml(px(8.0)).text_size(px(11.0)).flex().flex_col().children(lines))
}

fn line(text: impl Into<gpui::SharedString>) -> AnyElement {
    div().child(text.into()).into_any_element()
}

fn dot(on: bool) -> gpui::Div {
    div().size(px(8.0)).rounded_full().bg(rgb(if on { t::SUCCESS_11 } else { t::DANGER_11 }))
}

fn frame(icon: &'static str, title: &'static str, on: bool, status: String) -> gpui::Div {
    div()
        .w(px(WIDTH))
        .p(px(12.0))
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::NEUTRAL_7))
        .bg(rgb(t::NEUTRAL_2))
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(4.0))
                        .text_size(px(10.0))
                        .text_color(rgb(t::MUTED))
                        .child(div().flex_none().child(icons::icon(icons::DOTS_SIX_VERTICAL_FILL, 12.0, t::NEUTRAL_9)))
                        .child(dot(on).flex_none())
                        .child(div().min_w_0().child(status)),
                ),
        )
}

fn or_dash(v: Option<f64>, unit: &str, decimals: usize) -> String {
    v.map_or("\u{2014}".to_string(), |v| format!("{v:.decimals$}{unit}"))
}

pub fn video(view: &Shared) -> Option<AnyElement> {
    if !SHOW_VIDEO.load(Ordering::Relaxed) {
        fw::forget("video");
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
    let encoder = if cfg!(target_os = "macos") { "VideoToolbox" } else { "Media Foundation" };
    let active = connected && has_video;
    let mut panel = frame(icons::CAMERA_FILL, dbg::VIDEO_TITLE, active, dbg::status(active, dbg::video_status(connected, has_video))).child(section(
        "Connection:",
        vec![
            line(format!("RTT: {}", dbg::ms(connected.then(crate::call_stats::rtt).flatten()))),
            line(if crate::video_receive::THROUGH_WEB.load(std::sync::atomic::Ordering::Relaxed) { "Path: WebSocket through the web server" } else { "Path: UDP to the SFU (Gryt's own transport)" }),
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
        panel = panel.child(section(
            format!("Inbound #{}:", i + 1),
            vec![
                line("Codec: H.264"),
                line(format!("Resolution: {}x{}", s.width, s.height)),
                line(format!("FPS: {:.0}", s.fps)),
                line(format!("Bitrate: {:.1} kbps", s.kbps)),
                line(format!("Decode: {:.2} ms/frame avg", s.decode_ms)),
                line(format!("Behind the sender: {}", or_dash(s.shown_ms.map(f64::from), " ms", 0))),
                line(format!("Freezes: {}", s.freezes)),
                line(format!("Decoder: {}", if cfg!(target_os = "macos") { "VideoToolbox" } else { "software" })),
            ],
        ));
    }
    Some(float("video", 680.0, panel))
}

pub fn browser(view: &Shared) -> Option<AnyElement> {
    use gryt_core::channel_browser::TRACK;
    if !SHOW_BROWSER.load(Ordering::Relaxed) {
        fw::forget("browser");
        return None;
    }
    let host = crate::video_receive::sender_of(&view.browser.host);
    let figures = host.and_then(crate::shared_browser::figures);
    let spared = crate::video_receive::is_drawn(&view.browser.host, TRACK);
    #[cfg(any(windows, target_os = "macos"))]
    let here = host.and_then(|h| crate::video_receive::stats_of(crate::video_receive::underlay_of(h, TRACK)));
    #[cfg(any(windows, target_os = "macos"))]
    let shown = here.as_ref().map(|s| f64::from(s.fps));
    #[cfg(not(any(windows, target_os = "macos")))]
    let shown = None;
    let mut panel = frame(icons::GLOBE_BOLD, dbg::BROWSER_TITLE, figures.is_some(), if figures.is_some() { "Open".into() } else { "Not in a browser".into() });
    if let Some(([drawn, sent, late, kbps, want, encode, ready, w, h, fps, gpu], failed, last)) = figures {
        let ms = |tenths: u32| format!("{:.1} ms", f64::from(tenths) / 10.0);
        panel = panel
            .child(section("Held up by:", vec![line(dbg::browser_holdup(drawn, sent, f64::from(encode) / 10.0, fps, shown))]))
            .child(section(
                "On the server:",
                vec![
                    line(format!("Page: {w}x{h}, drawn {drawn} times a second")),
                    line(format!("Sent: {sent} a second, at most {fps}")),
                    line(format!("Skipped: {late} a second")),
                    line(format!("Bitrate: {kbps} of {want} kbps")),
                    line(format!("Encode: {} a picture, on the {}", ms(encode), if gpu == 1 { "GPU" } else { "CPU" })),
                    line(format!("Drawn to sent: {}", ms(ready))),
                    line(if failed == 0 { "Failed requests: none".to_string() } else { format!("Failed requests: {failed}, last {last}") }),
                ],
            ));
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(s) = here.filter(|_| !spared) {
        panel = panel.child(section(
            "Here:",
            vec![
                line(format!("Resolution: {}x{}", s.width, s.height)),
                line(format!("Shown: {:.0} a second", s.fps)),
                line(format!("Bitrate: {:.0} kbps", s.kbps)),
                line(format!("Behind the server: {}", or_dash(s.shown_ms.map(f64::from), " ms", 0))),
                line(format!("Longest gap: {:.0} ms", s.max_shown_gap_ms)),
                line(format!("Freezes: {}, hitches: {}", s.freezes, s.hitches)),
                line(format!("Decode: {:.1} ms a picture", s.decode_ms)),
                line(if crate::video_receive::THROUGH_WEB.load(Ordering::Relaxed) { "Path: WebSocket through the web server" } else { "Path: UDP to the SFU" }),
            ],
        ));
    }
    if spared {
        panel = panel.child(section("Here:", vec![line("Video: off, nothing on the page needs it")]));
    }
    if let Some(f) = crate::drawn_page::figures() {
        use gryt_core::page_list::What;
        let p = &f.page;
        let of = |is: fn(&What) -> bool| p.items.iter().filter(|i| is(&i.what)).count();
        let (words, canvases) = (of(|w| matches!(w, What::Text(_))), of(|w| matches!(w, What::Canvas { .. })));
        let (here, missing) = crate::paint_list::pictures();
        panel = panel.child(section(
            "Drawn by Gryt:",
            vec![
                line(format!("Page: {:.0}x{:.0}, window {:.0}x{:.0}", p.width, p.height, p.view[0], p.view[1])),
                line(format!("New versions: {:.1} a second, {:.0} kbps", f.steps, f.kbps)),
                line(format!("Last change: {}", f.since_ms.map_or("-".into(), |ms| format!("{ms} ms ago")))),
                line(format!("Things: {}, {words} of them text", p.items.len())),
                line(format!("Pictures: {here} here, {missing} missing")),
                line(format!("Films: {}, canvases: {canvases}, fonts: {}", p.films.len(), p.fonts.len())),
            ],
        ));
    }
    Some(float("browser", 1020.0, panel))
}

pub fn mic(view: &Shared, c: &Client) -> Option<AnyElement> {
    if !SHOW_MIC.load(Ordering::Relaxed) {
        fw::forget("mic");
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
    let panel = frame(icons::MICROPHONE_FILL, dbg::MIC_TITLE, in_call, dbg::status(in_call, &format!("{:?}", view.voice_state).to_lowercase()))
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
                .child(div().flex().justify_end().mt(px(2.0)).text_size(px(10.0)).text_color(rgb(t::MUTED)).child(format!("{level:.1}%"))),
        )
        .child(
            div().mt(px(12.0)).child(section(
                "Latency:",
                vec![
                    line(format!("Socket RTT: {}", dbg::whole_ms(view.latency_ms.map(|v| v as f64)))),
                    line(format!("Voice RTT: {}", dbg::ms(crate::call_stats::rtt()))),
                ],
            )),
        );
    Some(float("mic", 340.0, panel))
}

const WIDTH: f32 = 320.0;
const TOP: f32 = 10.0;

fn float(key: &'static str, inset: f32, panel: gpui::Div) -> AnyElement {
    let drawn = crate::probe::bounds(&format!("debug-{key}")).map_or((WIDTH, 0.0), |b| (b.size.width.into(), b.size.height.into()));
    let at = fw::rect(key, |(w, _)| (w - inset, TOP, drawn.0, drawn.1));
    let panel = panel.id(key).occlude().cursor_grab().absolute().left(px(at.0)).top(px(at.1)).child(crate::probe::probe(format!("debug-{key}"))).on_mouse_down(gpui::MouseButton::Left, fw::grab(key, at, (0, 0), (0.0, 0.0)));
    div().absolute().inset_0().child(fw::tracker(key)).child(panel).into_any_element()
}
