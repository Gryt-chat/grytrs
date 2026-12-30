use gryt_core::lang::{msg, tr};
use gryt_core::trf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use gryt_core::stream_quality as sq;
use serde_json::json;

use crate::select::Pick;
use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client};

static SHOWN_IN: AtomicU64 = AtomicU64::new(0);

pub fn showing() -> bool {
    crate::FRAMES.load(Ordering::Relaxed).saturating_sub(SHOWN_IN.load(Ordering::Relaxed)) <= 1
}

fn quality_label(q: &str) -> String {
    if q == "native" { tr("Native (camera default)").into() } else { sq::quality_label(q) }
}

// Gryt's settings preview words its errors apart from the call's (cameraSettings.tsx).
fn page_error(e: &'static str) -> &'static str {
    if e.starts_with("Camera access was denied") {
        tr("Camera access was denied. Check your browser or system permissions.")
    } else if e.starts_with("No camera detected") {
        e
    } else {
        tr("Failed to start camera preview. Please try again.")
    }
}

fn block(title: &'static str, control: AnyElement) -> AnyElement {
    div().flex().flex_col().gap_2().child(div().font_family(t::font_body_medium()).child(title)).child(control).into_any_element()
}

fn store(key: &'static str, value: serde_json::Value) -> Pick {
    Rc::new(move |c: &mut Client| {
        crate::user_store_file::set(key, value.clone());
        crate::camera_ui::restart();
        if crate::camera::running() {
            crate::face::follow(c.call_server().1);
        }
    })
}

#[cfg(windows)]
fn stored(key: &str, default: f64) -> f64 {
    crate::user_store_file::read().get(key, json!(default)).as_f64().unwrap_or(default)
}

#[cfg(windows)]
pub fn face_tuning() -> gryt_core::face_framing::Tuning {
    let d = gryt_core::face_framing::TUNING;
    gryt_core::face_framing::Tuning {
        strength: stored("faceStrength", d.strength * 100.0) / 100.0,
        deadzone: stored("faceDeadzone", d.deadzone * 1000.0) / 1000.0,
        speed: stored("faceGlideSpeed", d.speed),
        damping: stored("faceGlideDamping", d.damping * 100.0) / 100.0,
    }
}

#[cfg(windows)]
fn tune(label: String, control: AnyElement) -> gpui::Div {
    div().flex().flex_col().gap_1().child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(label)).child(control)
}

#[cfg(windows)]
fn tuning(cx: &mut Context<Client>) -> Option<AnyElement> {
    let now = face_tuning();
    let set = |key: &'static str, glide: bool| {
        move |_: &mut Client, v: u32| {
            crate::user_store_file::set(key, json!(v));
            if glide {
                crate::video_presenter::set_glide(face_tuning().glide());
            }
        }
    };
    let slider = |id, v: f64, min, max, step, key, glide, cx: &mut Context<Client>| crate::display::slider(id, v.round() as u32, min, max, step, set(key, glide), cx);
    Some(
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(tune(trf!("Strength: {percent}%", percent = format!("{:.0}", now.strength * 100.0)), slider("face-strength", now.strength * 100.0, 0, 100, 5, "faceStrength", false, cx)))
            .child(tune(trf!("Deadzone: {percent}% of the frame", percent = format!("{:.1}", now.deadzone * 100.0)), slider("face-deadzone", now.deadzone * 1000.0, 0, 100, 5, "faceDeadzone", false, cx)))
            .child(tune(trf!("Speed: {speed}", speed = format!("{:.0}", now.speed)), slider("face-glide-speed", now.speed, 20, 400, 10, "faceGlideSpeed", true, cx)))
            .child(tune(if now.damping < 1.0 { trf!("Damping: {percent}%, overshoots a little", percent = format!("{:.0}", now.damping * 100.0)) } else { trf!("Damping: {percent}%", percent = format!("{:.0}", now.damping * 100.0)) }, slider("face-glide-damping", now.damping * 100.0, 30, 200, 5, "faceGlideDamping", true, cx)))
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Strength is how far toward your face the crop moves. Deadzone is how far you can move before it follows. Speed and damping set how crops glide on your screen, for everyone's camera.")))
            .into_any_element(),
    )
}

#[cfg(not(windows))]
fn tuning(_: &mut Context<Client>) -> Option<AnyElement> {
    None
}

#[cfg(windows)]
fn detection(has_picture: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shown = crate::face_debug::shown();
    let toggle = crate::user_settings::toggle(
        "camera-face-debug",
        msg("Show detection"),
        tr("Shows the frame face detection looks at, each face it finds and where it aims the crop. It runs while this is open even when centering is off."),
        shown,
        |_, on| crate::user_store_file::set("faceDebugShown", json!(on)),
        cx,
    );
    Some(div().flex().flex_col().gap_4().child(toggle).children((shown && has_picture).then(crate::face_debug::view)).into_any_element())
}

#[cfg(not(windows))]
fn detection(_: bool, _: &mut Context<Client>) -> Option<AnyElement> {
    None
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
            .child(if live { trf!("{width}\u{d7}{height} sent", width = m.width, height = m.height) } else { format!("{}\u{d7}{}", m.width, m.height) })
    });
    let error = crate::camera_ui::preview_error().map(page_error);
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
        .children(has_picture.then(|| div().size_full().child(crate::video_presenter::video_tile(crate::video_presenter::preview_view(own), t::radius_md()))))
        .children(chip)
        .children((!has_picture).then(|| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_4()
                .text_color(rgb(if error.is_some() { t::DANGER_11 } else { t::MUTED }))
                .child(error.unwrap_or(tr("No camera detected")))
                .children(error.map(|_| {
                    ui::button("camera-settings-retry", ui::Tone::Neutral, ui::Size::XSmall)
                        .child(div().flex().items_center().gap_1().child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 14.0, t::TEXT)).child(tr("Retry")))
                        .on_release(cx.listener(|_, _, _, cx| {
                            crate::camera_ui::start_page_preview();
                            cx.notify();
                        }))
                }))
        }));

    let devices = crate::camera::devices();
    let device_label = devices.iter().find(|(d, _)| *d == device).map_or(tr("Select a camera").to_string(), |(_, n)| n.clone());
    let device_options = devices.into_iter().map(|(d, n)| (n, d == device, store("cameraID", json!(d)))).collect();
    let max_height = crate::camera::capabilities(&device).ceiling.map(|m| m.height);
    if let (Some(mh), Some((_, h))) = (max_height, sq::quality_box(&quality)) {
        if f64::from(h) > mh {
            crate::user_store_file::set("cameraQuality", json!("native"));
            crate::camera_ui::restart();
        }
    }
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
        .child(crate::user_settings::plain_heading(msg("Camera")))
        .child(block(tr("Preview"), preview.into_any_element()))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(block(tr("Camera Device"), crate::select::select("camera-device", device_label, device_options, cx)))
        .child(block(tr("Video Quality"), crate::select::select("camera-quality-setting", quality_label(&quality), quality_options, cx)))
        .child(block(tr("Frame Rate"), crate::select::select("camera-fps-setting", format!("{fps} FPS"), rate_options, cx)))
        .child(crate::user_settings::toggle(
            "camera-flip",
            msg("Flip camera"),
            tr("Flips the video everyone else sees. This changes the stream itself, not just your preview."),
            crate::user_store_file::read().get("cameraFlipped", json!(false)).as_bool().unwrap_or(false),
            |_, on| {
                crate::user_store_file::set("cameraFlipped", json!(on));
                crate::camera_ui::restart();
            },
            cx,
        ))
        .children(cfg!(any(target_os = "macos", windows, target_os = "linux")).then(|| crate::user_settings::toggle(
            "camera-face",
            msg("Keep my face centered"),
            tr("Cameras get cropped to fit a tile, so a face off to one side gets cut off. This checks where yours is every few seconds and moves everyone else's crop when you've moved. Detection runs on this machine; only two numbers are sent, never video."),
            crate::face::enabled(),
            |_, on| crate::user_store_file::set("faceFramingEnabled", json!(on)),
            cx,
        )))
        .children(crate::face::enabled().then(|| tuning(cx)).flatten())
        .children(detection(has_picture, cx))
        .child(crate::user_settings::toggle(
            "camera-mirror-preview",
            msg("Mirror preview"),
            tr("Mirrors your own preview. Nobody else sees any difference."),
            crate::user_store_file::read().get("cameraMirrored", json!(true)).as_bool().unwrap_or(true),
            |_, on| crate::user_store_file::set("cameraMirrored", json!(on)),
            cx,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::page_error;

    #[test]
    fn the_preview_words_its_errors_as_gryts_settings_page_does() {
        assert_eq!(page_error("Camera access was denied. Check your permissions."), "Camera access was denied. Check your browser or system permissions.");
        assert_eq!(page_error("No camera detected. Make sure one is connected."), "No camera detected. Make sure one is connected.");
        assert_eq!(page_error("Failed to start camera — is it in use by another application?"), "Failed to start camera preview. Please try again.");
    }
}
