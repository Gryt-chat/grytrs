//! `CameraSettings`: the preview, the camera, its quality and rate, Flip camera, Keep my face
//! centered and Mirror preview.

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::stream_quality as sq;
use serde_json::json;

use crate::select::Pick;
use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};

/// The frame the page was last drawn in, so the preview stops once it's left.
static SHOWN_IN: AtomicU64 = AtomicU64::new(0);

pub fn showing() -> bool {
    crate::FRAMES.load(Ordering::Relaxed).saturating_sub(SHOWN_IN.load(Ordering::Relaxed)) <= 1
}

/// `QUALITY_OPTIONS`' label: native says it's the camera's default.
fn quality_label(q: &str) -> String {
    if q == "native" { "Native (camera default)".into() } else { sq::quality_label(q) }
}

fn block(title: &'static str, control: AnyElement) -> AnyElement {
    div().flex().flex_col().gap_2().child(div().font_family(t::font_body_medium()).child(title)).child(control).into_any_element()
}

fn store(key: &'static str, value: serde_json::Value) -> Pick {
    Rc::new(move |_: &mut Client| {
        crate::user_store_file::set(key, value.clone());
        crate::camera_ui::restart();
    })
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    SHOWN_IN.store(crate::FRAMES.load(Ordering::Relaxed), Ordering::Relaxed);
    let live = crate::camera::running();
    if !live && !crate::camera::previewing() && crate::camera_ui::preview_error().is_none() {
        crate::camera_ui::start_page_preview();
    }
    let (device, quality, fps) = (crate::camera_ui::camera_id(), crate::camera_ui::camera_quality(), crate::camera_ui::camera_fps());
    let has_picture = crate::camera::frames() > 0 && (live || crate::camera::previewing());
    let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, crate::camera::CAMERA_TRACK);
    let size = crate::camera::capabilities(&device).live;
    let chip = size.filter(|_| has_picture).map(|m| {
        div()
            .absolute()
            .top(px(8.0))
            .right(px(8.0))
            .px_3()
            .py_1()
            .rounded(px(t::radius_control()))
            .bg(crate::theme::rgba(0x000000a6))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(0xffffff))
            .child(format!("{}\u{d7}{}{}", m.width, m.height, if live { " sent" } else { "" }))
    });
    let error = crate::camera_ui::preview_error();
    let preview = div()
        .relative()
        .w_full()
        .h(px(280.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_3))
        .children(has_picture.then(|| div().size_full().child(crate::video_presenter::video_tile(own, t::radius_md()))))
        .children(chip)
        .children((!has_picture).then(|| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_4()
                .text_color(rgb(if error.is_some() { t::DANGER } else { t::MUTED }))
                .child(error.unwrap_or("No camera detected"))
                .children(error.map(|_| {
                    ui::button("camera-settings-retry", ui::Tone::Neutral, ui::Size::XSmall)
                        .child(div().flex().items_center().gap_1().child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 14.0, t::TEXT)).child("Retry"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            crate::camera_ui::start_page_preview();
                            cx.notify();
                        }))
                }))
        }));

    let devices = crate::camera::devices();
    let device_label = devices.iter().find(|(d, _)| *d == device).or(devices.first()).map_or("No cameras found".to_string(), |(_, n)| n.clone());
    let device_options = devices.into_iter().map(|(d, n)| (n, d == device, store("cameraID", json!(d)))).collect();
    let max_height = crate::camera::capabilities(&device).ceiling.map(|m| m.height);
    let quality_options = sq::camera_quality_order()
        .filter(|q| *q == "native" || max_height.is_none_or(|mh| sq::quality_box(q).is_none_or(|(_, h)| f64::from(h) <= mh)))
        .map(|q| (quality_label(q), q == quality, store("cameraQuality", json!(q))))
        .collect();
    let rate_options = sq::CAMERA_FPS_OPTIONS.iter().map(|f| (format!("{f} FPS"), *f == f64::from(fps), store("cameraFps", json!(f)))).collect();

    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(crate::user_settings::plain_heading("Camera"))
        .child(block("Preview", preview.into_any_element()))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(block("Camera Device", crate::select::select("camera-device", device_label, device_options, cx)))
        .child(block("Video Quality", crate::select::select("camera-quality-setting", quality_label(&quality), quality_options, cx)))
        .child(block("Frame Rate", crate::select::select("camera-fps-setting", format!("{fps} FPS"), rate_options, cx)))
        .child(crate::user_settings::toggle(
            "camera-flip",
            "Flip camera",
            "Flips the video everyone else sees. This changes the stream itself, not just your preview.",
            crate::user_store_file::read().get("cameraFlipped", json!(false)).as_bool().unwrap_or(false),
            |_, on| {
                crate::user_store_file::set("cameraFlipped", json!(on));
                crate::camera_ui::restart();
            },
            cx,
        ))
        .child(crate::user_settings::toggle(
            "camera-face",
            "Keep my face centered",
            "Cameras get cropped to fit a tile, so a face off to one side gets cut off. This checks where yours is every few seconds and moves everyone else's crop when you've moved. Detection runs on this machine; only two numbers are sent, never video.",
            crate::face::enabled(),
            |_, on| crate::user_store_file::set("faceFramingEnabled", json!(on)),
            cx,
        ))
        .child(crate::user_settings::toggle(
            "camera-mirror-preview",
            "Mirror preview",
            "Mirrors your own preview. Nobody else sees any difference.",
            crate::user_store_file::read().get("cameraMirrored", json!(true)).as_bool().unwrap_or(true),
            |_, on| crate::user_store_file::set("cameraMirrored", json!(on)),
            cx,
        ))
        .into_any_element()
}
