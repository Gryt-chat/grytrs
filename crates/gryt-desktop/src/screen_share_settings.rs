use gryt_core::lang::{msg, tr};
use gryt_core::trf;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use gryt_core::stream_quality as sq;
use serde_json::json;

use crate::select::Pick;
use crate::theme::rgb;
use crate::{theme as t, Client};

fn text(key: &str, fallback: &str) -> String {
    crate::user_store_file::read().get(key, json!(fallback)).as_str().unwrap_or(fallback).to_string()
}

fn number(key: &str, fallback: f64) -> f64 {
    crate::user_store_file::read().get(key, json!(fallback)).as_f64().unwrap_or(fallback)
}

fn flag(key: &str, fallback: bool) -> bool {
    crate::user_store_file::read().get(key, json!(fallback)).as_bool().unwrap_or(fallback)
}

static VIDEO_MAX: std::sync::Mutex<Option<sq::VideoMax>> = std::sync::Mutex::new(None);

// The limit of the server the call is on, which isn't always the one on screen.
pub fn set_video_max(max: Option<sq::VideoMax>) {
    *VIDEO_MAX.lock().unwrap() = max;
}

pub fn video_max() -> Option<sq::VideoMax> {
    *VIDEO_MAX.lock().unwrap()
}

pub fn send_kbps(kbps: u32, width: u32, height: u32, fps: u32) -> u32 {
    sq::send_kbps(kbps, (width, height), fps, video_max())
}

pub fn default_preset() -> sq::ShareChoice {
    sq::ShareChoice::of(sq::known_quality(&text("screenShareQuality", "native")).unwrap_or("native"), number("screenShareFps", 30.0))
}

pub fn kbps(choice: sq::ShareChoice) -> u32 {
    choice.kbps(flag("screenShareGamingMode", true), number("screenShareMaxBitrate", 0.0))
}

fn field(title: &'static str, description: &'static str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().font_family(t::font_body_medium()).child(title))
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(description))
        .child(control)
        .into_any_element()
}

fn codec_preference(saved: &str) -> &'static str {
    if saved == "h264" { "h264" } else { "auto" }
}

#[cfg(any(windows, target_os = "macos"))]
pub fn automatic_codec() -> bool {
    codec_preference(&text("screenShareCodec", "auto")) == "auto"
}

fn store(key: &'static str, value: serde_json::Value) -> Pick {
    std::rc::Rc::new(move |_: &mut Client| crate::user_store_file::set(key, value.clone()))
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let quality = sq::known_quality(&text("screenShareQuality", "native")).unwrap_or("native");
    let fps = number("screenShareFps", 30.0);
    let experimental = flag("experimentalScreenShare", false);
    let gaming = flag("screenShareGamingMode", true);
    let codec = codec_preference(&text("screenShareCodec", "auto"));
    let max_bitrate = number("screenShareMaxBitrate", 0.0);

    let qualities = sq::QUALITIES.iter().map(|(q, _, _)| (sq::quality_label(q), *q == quality, store("screenShareQuality", json!(q)))).collect();
    let mut rates: Vec<u32> = sq::SCREEN_FPS.iter().chain(experimental.then_some(&sq::EXPERIMENTAL_SCREEN_FPS[..]).unwrap_or(&[])).copied().collect();
    rates.sort_unstable();
    let fps_label = |f: u32| if f > 60 { trf!("{fps} FPS (Native)", fps = f) } else { trf!("{fps} FPS", fps = f) };
    let rate_options = rates.iter().map(|f| (fps_label(*f), f64::from(*f) == fps, store("screenShareFps", json!(f)))).collect();
    let codecs: &[(&str, &str)] = if cfg!(any(windows, target_os = "macos")) {
        &[("auto", tr("Auto")), ("h264", tr("H.264 only"))]
    } else {
        &[("auto", "H.264")]
    };
    let codec = if codecs.len() == 1 { "auto" } else { codec };
    let codec_help = if codecs.len() == 1 {
        tr("This platform sends H.264 with a single layer.")
    } else {
        tr("Auto starts in H.264 and can switch to HEVC when the encoder and viewers support it. H.264 only keeps new shares in compatibility mode. Both use a single layer.")
    };
    let codec_label = codecs.iter().find(|(v, _)| *v == codec).map_or(tr("Auto"), |(_, l)| l);
    let codec_options = codecs.iter().map(|(v, l)| (l.to_string(), *v == codec, store("screenShareCodec", json!(v)))).collect();
    let bitrate_label = |mbps: u32| if mbps == 0 { tr("Auto").to_string() } else { trf!("{mbps} Mbps", mbps) };
    let bitrate_options = sq::SCREEN_BITRATES_MBPS
        .iter()
        .map(|m| (bitrate_label(*m), f64::from(*m) * 1_000_000.0 == max_bitrate, store("screenShareMaxBitrate", json!(m * 1_000_000))))
        .collect();
    let gaming_switch = crate::ui::switch("share-gaming-mode", gaming).on_release(
        cx.listener(move |_, _, _, cx| {
            crate::user_store_file::set("screenShareGamingMode", json!(!gaming));
            cx.notify();
        }),
    );

    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(div().text_size(px(t::TEXT_LG)).child(tr("Screen share")))
        .child(field(tr("Quality"), tr("The size a new share starts at. Lower uses less bandwidth."), crate::select::select("share-quality-default", sq::quality_label(quality), qualities, cx)))
        .child(field(tr("Frame rate"), tr("Above 60 uses native capture, which only the Windows desktop app has."), crate::select::select("share-fps-default", fps_label(fps as u32), rate_options, cx)))
        .child(field(tr("Gaming mode"), tr("Gives fast-moving content like games 50% more bitrate, so motion stays smooth."), div().child(gaming_switch).into_any_element()))
        .child(field(tr("Codec"), codec_help, crate::select::select("share-codec", codec_label, codec_options, cx)))
        .child(field(tr("Bitrate"), tr("Auto works it out from quality and frame rate. Higher is sharper but needs more upload."), crate::select::select("share-bitrate", bitrate_label((max_bitrate / 1_000_000.0) as u32), bitrate_options, cx)))
        .child(crate::user_settings::toggle_with(
            "experimental-screen-share",
            msg("Experimental screen share"),
            tr("Unlock high frame rate options (144 and 165 FPS) for screen sharing. These require significant bandwidth and may not work on all hardware."),
            experimental,
            experimental.then_some(tr("High FPS options (144, 165) are available under Frame rate above")),
            |_, on| crate::user_store_file::set("experimentalScreenShare", json!(on)),
            cx,
        ))
        .into_any_element()
}

#[test]
fn explicit_h264_is_pinned_and_unavailable_preferences_fall_back_to_auto() {
    assert_eq!(codec_preference("h264"), "h264");
    for saved in ["auto", "vp9", "av1", ""] {
        assert_eq!(codec_preference(saved), "auto");
    }
}
