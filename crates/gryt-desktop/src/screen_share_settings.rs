//! `ScreenShareSettings`: what a share starts with. The picker sets quality per window on top of it.

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::stream_quality as sq;
use serde_json::json;

use crate::select::Pick;
use crate::theme::rgb;
use crate::{icons, theme as t, Client};

fn text(key: &str, fallback: &str) -> String {
    crate::user_store_file::read().get(key, json!(fallback)).as_str().unwrap_or(fallback).to_string()
}

fn number(key: &str, fallback: f64) -> f64 {
    crate::user_store_file::read().get(key, json!(fallback)).as_f64().unwrap_or(fallback)
}

fn flag(key: &str, fallback: bool) -> bool {
    crate::user_store_file::read().get(key, json!(fallback)).as_bool().unwrap_or(fallback)
}

/// `screenShareQuality` and `screenShareFps`: where a newly picked window starts.
pub fn default_preset() -> sq::ShareChoice {
    sq::ShareChoice::of(sq::known_quality(&text("screenShareQuality", "native")).unwrap_or("native"), number("screenShareFps", 30.0))
}

/// The bitrate a share of `choice` asks for, with gaming mode and Bitrate as stored.
pub fn kbps(choice: sq::ShareChoice) -> u32 {
    choice.kbps(flag("screenShareGamingMode", true), number("screenShareMaxBitrate", 0.0))
}

/// `Field`: the title, the line under it, then the control.
fn field(title: &'static str, description: &'static str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().font_family(t::font_body_medium()).child(title))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(description))
        .child(control)
        .into_any_element()
}

/// A Select with its value set and nothing to pick, as `disabled` draws it.
fn disabled_select(current: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .opacity(0.5)
        .text_size(px(t::TEXT_SM))
        .child(current.to_string())
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .into_any_element()
}

fn store(key: &'static str, value: serde_json::Value) -> Pick {
    std::rc::Rc::new(move |_: &mut Client| crate::user_store_file::set(key, value.clone()))
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let quality = sq::known_quality(&text("screenShareQuality", "native")).unwrap_or("native");
    let fps = number("screenShareFps", 30.0);
    let experimental = flag("experimentalScreenShare", false);
    let gaming = flag("screenShareGamingMode", true);
    // Only H.264 is encoded here, so the list is what a machine with nothing newer would show.
    let codec = text("screenShareCodec", "auto");
    let max_bitrate = number("screenShareMaxBitrate", 0.0);
    let svc = text("screenShareScalabilityMode", "L1T3");

    let qualities = sq::QUALITIES.iter().map(|(q, _, _)| (sq::quality_label(q), *q == quality, store("screenShareQuality", json!(q)))).collect();
    let mut rates: Vec<u32> = sq::SCREEN_FPS.iter().chain(experimental.then_some(&sq::EXPERIMENTAL_SCREEN_FPS[..]).unwrap_or(&[])).copied().collect();
    rates.sort_unstable();
    // Past 60 is native capture, which this app has on every platform it shares from.
    let fps_label = |f: u32| format!("{f} FPS{}", if f > 60 { " (Native)" } else { "" });
    let rate_options = rates.iter().map(|f| (fps_label(*f), f64::from(*f) == fps, store("screenShareFps", json!(f)))).collect();
    let codecs: [(&str, &str); 2] = [("auto", "Auto (H.264)"), ("h264", "H.264")];
    let codec_label = codecs.iter().find(|(v, _)| *v == codec).map_or("Auto (H.264)", |(_, l)| l);
    let codec_options = codecs.iter().map(|(v, l)| (l.to_string(), *v == codec, store("screenShareCodec", json!(v)))).collect();
    let bitrate_label = |mbps: u32| if mbps == 0 { "Auto".to_string() } else { format!("{mbps} Mbps") };
    let bitrate_options = sq::SCREEN_BITRATES_MBPS
        .iter()
        .map(|m| (bitrate_label(*m), f64::from(*m) * 1_000_000.0 == max_bitrate, store("screenShareMaxBitrate", json!(m * 1_000_000))))
        .collect();
    let svc_label = match svc.as_str() {
        "L1T1" => "Off (L1T1)",
        "L1T2" => "2 layers (L1T2)",
        _ => "3 layers (L1T3)",
    };
    let gaming_switch = crate::ui::switch("share-gaming-mode", gaming).on_mouse_down(
        gpui::MouseButton::Left,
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
        .child(div().text_size(px(t::TEXT_LG)).child("Screen share"))
        .child(field("Quality", "The size a new share starts at. Lower uses less bandwidth.", crate::select::select("share-quality-default", sq::quality_label(quality), qualities, cx)))
        .child(field("Frame rate", "Above 60 uses native capture, which only the Windows desktop app has.", crate::select::select("share-fps-default", fps_label(fps as u32), rate_options, cx)))
        .child(field("Gaming mode", "Gives fast-moving content like games 50% more bitrate, so motion stays smooth.", div().child(gaming_switch).into_any_element()))
        .child(field("Codec", "H.264 runs on almost any GPU. VP9 and AV1 compress better but need a newer one (RTX 40+, Intel Arc, AMD RX 7000+).", crate::select::select("share-codec", codec_label, codec_options, cx)))
        .child(field("Bitrate", "Auto works it out from quality and frame rate. Higher is sharper but needs more upload.", crate::select::select("share-bitrate", bitrate_label((max_bitrate / 1_000_000.0) as u32), bitrate_options, cx)))
        .child(field("SVC layers", "Only VP9 and AV1 have these. Pick one of them above to turn it on.", disabled_select(svc_label)))
        .child(crate::user_settings::toggle_with(
            "experimental-screen-share",
            "Experimental screen share",
            "Unlock high frame rate options (144 and 165 FPS) for screen sharing. These require significant bandwidth and may not work on all hardware.",
            experimental,
            experimental.then_some("High FPS options (144, 165) are available under Frame rate above"),
            |_, on| crate::user_store_file::set("experimentalScreenShare", json!(on)),
            cx,
        ))
        .into_any_element()
}
