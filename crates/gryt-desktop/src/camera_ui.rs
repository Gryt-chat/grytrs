//! `CameraControl` on the call bar, with `CameraPreview` while the camera is off and `CameraMenu`
//! while it's on, and `cameraFields`' rows in both.

use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::call_controls::State;
use gryt_core::stream_quality as sq;
use serde_json::json;

use crate::call_devices::Menu;
use crate::select::Pick;
use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client, Shared};

/// Why the preview has no picture, when it failed to start.
static PREVIEW_ERROR: Mutex<Option<&'static str>> = Mutex::new(None);
/// The preview's own camera, quality and rate, kept only once it's turned on.
static DRAFT: Mutex<Option<(String, String, f64)>> = Mutex::new(None);
/// Custom picked in the Quality select, which opens Resolution and Frame rate.
static CUSTOM: AtomicBool = AtomicBool::new(false);

fn stored_text(key: &str, fallback: &str) -> String {
    crate::user_store_file::read().get(key, json!(fallback)).as_str().unwrap_or(fallback).to_string()
}

fn stored_flag(key: &str, fallback: bool) -> bool {
    crate::user_store_file::read().get(key, json!(fallback)).as_bool().unwrap_or(fallback)
}

pub fn camera_id() -> String {
    stored_text("cameraID", "")
}

pub fn camera_quality() -> String {
    stored_text("cameraQuality", "native")
}

pub fn camera_fps() -> u32 {
    crate::user_store_file::read().get("cameraFps", json!(30)).as_f64().unwrap_or(30.0) as u32
}

/// The camera, quality and rate the open popup is showing: the preview's draft, or what's stored.
fn shown() -> (String, String, f64) {
    DRAFT.lock().unwrap().clone().unwrap_or_else(|| (camera_id(), camera_quality(), f64::from(camera_fps())))
}

/// The preview, for the popup that just opened.
pub fn open_preview() {
    CUSTOM.store(false, Ordering::Relaxed);
    *DRAFT.lock().unwrap() = Some((camera_id(), camera_quality(), f64::from(camera_fps())));
    restart_preview();
}

pub fn preview_error() -> Option<&'static str> {
    *PREVIEW_ERROR.lock().unwrap()
}

/// The Camera page's preview, at what's stored.
pub fn start_page_preview() {
    *DRAFT.lock().unwrap() = None;
    restart_preview();
}

/// After the Camera page changed a stored choice: the live camera or the preview picks it up.
pub fn restart() {
    if crate::camera::running() {
        let _ = crate::camera::start(&camera_id(), &camera_quality(), camera_fps(), 0, true);
    } else {
        start_page_preview();
    }
}

fn restart_preview() {
    let (device, quality, fps) = shown();
    *PREVIEW_ERROR.lock().unwrap() = crate::camera::start(&device, &quality, fps as u32, 0, false).err();
}

/// A change from either popup: the preview's draft and its capture, or the running camera and the store.
fn change(c: &mut Client, device: Option<String>, quality: Option<String>, fps: Option<f64>) {
    if !crate::camera::running() {
        if let Some(draft) = DRAFT.lock().unwrap().as_mut() {
            if let Some(d) = device {
                draft.0 = d;
            }
            if let Some(q) = quality {
                draft.1 = q;
            }
            if let Some(f) = fps {
                draft.2 = f;
            }
        }
        return restart_preview();
    }
    if let Some(d) = device {
        crate::user_store_file::set("cameraID", json!(d));
    }
    if let Some(q) = quality {
        crate::user_store_file::set("cameraQuality", json!(q));
    }
    if let Some(f) = fps {
        crate::user_store_file::set("cameraFps", json!(f));
    }
    let _ = c;
    let _ = crate::camera::start(&camera_id(), &camera_quality(), camera_fps(), 0, true);
}

/// Each frame: a preview whose popup has closed is stopped, as unmounting `CameraPreview` does, and
/// your own view is mirrored as `cameraMirrored` says.
pub fn sync(menu_open: bool) {
    if !menu_open && !crate::camera_settings::showing() {
        if crate::camera::previewing() {
            crate::camera::stop();
        }
        *DRAFT.lock().unwrap() = None;
        *PREVIEW_ERROR.lock().unwrap() = None;
    }
    // The captured frames already carry `cameraFlipped`, so only the mirror is left to do here.
    let mirrored = stored_flag("cameraMirrored", true);
    crate::video_presenter::set_mirrored(crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, crate::camera::CAMERA_TRACK), mirrored);
}

type Click = Box<dyn Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App)>;

/// Off, it opens the preview, or turns straight on. On, pressing it turns it off and the arrow opens the menu.
pub fn button(view: &Shared, allowed: bool, bar: impl Fn(&'static str, &'static str, State, Click) -> AnyElement, cx: &mut Context<Client>) -> Option<AnyElement> {
    let on = crate::camera::running();
    if !allowed && !on {
        return None;
    }
    let state = if on { State::Live } else { State::Idle };
    let press = cx.listener(move |this, _, _, cx| {
        press(this, on);
        cx.notify();
    });
    let button = bar("call-camera", if on { icons::CAMERA_FILL } else { icons::CAMERA_SLASH_FILL }, state, Box::new(press));
    Some(crate::call_devices::split(view, Menu::Camera, state, button, cx))
}

/// Off, the preview opens or the camera turns straight on; on, it turns off.
fn press(this: &mut Client, on: bool) {
    if on {
        this.set_camera(false);
    } else if stored_flag("cameraPreviewFirst", true) {
        this.toggle_device_menu(Menu::Camera);
        open_preview();
    } else {
        this.set_camera(true);
    }
}

/// `MiniControls`' camera: off, it brings the call back and presses the call bar's button there; on, it turns off.
pub fn rail_button(allowed: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let on = crate::camera::running();
    if !allowed && !on {
        return None;
    }
    let button = crate::call_capsule::media_button("rail-camera", if on { icons::CAMERA_FILL } else { icons::CAMERA_SLASH_FILL }, on)
        .aria_label(if on { "Turn camera off" } else { "Turn camera on" })
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            if !on {
                this.back_to_call();
            }
            press(this, on);
            cx.notify();
        }));
    Some(button.into_any_element())
}

/// `FieldRow`: the label on the left, a 190px control on the right.
fn field_row(label: &'static str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .min_h(px(36.0))
        .items_center()
        .justify_between()
        .gap_3()
        .text_size(px(t::TEXT_SM))
        .child(div().font_family(t::font_body_semibold()).child(label))
        .child(div().w(px(190.0)).child(control))
        .into_any_element()
}

/// `SwitchRow`, on a stored flag.
fn switch_row(id: &'static str, label: &'static str, key: &'static str, fallback: bool, cx: &mut Context<Client>) -> AnyElement {
    let on = stored_flag(key, fallback);
    div()
        .id(id)
        .flex()
        .min_h(px(36.0))
        .items_center()
        .justify_between()
        .gap_3()
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(div().font_family(t::font_body_semibold()).child(label))
        .child(ui::switch((id, 1usize), on))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            crate::user_store_file::set(key, json!(!on));
            cx.notify();
        }))
        .into_any_element()
}

fn pick(f: impl Fn(&mut Client) + 'static) -> Pick {
    Rc::new(f)
}

/// `CameraSelect`, then `QualityFields`: Native, the presets, then Custom with its two selects.
fn fields(cx: &mut Context<Client>) -> Vec<AnyElement> {
    let (device, quality, fps) = shown();
    let devices = crate::camera::devices();
    let device_label = devices.iter().find(|(d, _)| *d == device).or(devices.first()).map_or("No cameras found".to_string(), |(_, n)| n.clone());
    let device_options = devices.into_iter().map(|(d, n)| (n, d == device, pick(move |c| change(c, Some(d.clone()), None, None)))).collect();
    let mut rows = vec![field_row("Camera", crate::select::select_small("camera-select", device_label, device_options, cx))];

    let caps = crate::camera::capabilities(&device);
    let current = sq::preset_key(&quality, fps);
    let native_fps = sq::native_fps(&caps);
    let native_key = sq::preset_key("native", native_fps);
    let native_label = sq::native_detail(&caps, current == native_key && crate::camera::running()).map_or("Native".to_string(), |d| format!("Native \u{b7} {d}"));
    let mut quality_rows: Vec<(String, String, Option<(&'static str, f64)>)> = vec![(native_key.clone(), native_label, Some(("native", native_fps)))];
    for p in sq::CAMERA_PRESETS.iter() {
        let key = sq::preset_key(p.quality, p.fps);
        if key != native_key {
            quality_rows.push((key, format!("{} \u{b7} {}", p.hint, sq::preset_detail(p.quality, p.fps)), Some((p.quality, p.fps))));
        }
    }
    quality_rows.push((sq::CUSTOM_KEY.to_string(), "Custom".to_string(), None));
    // A pair no row covers is what Custom is for, so it lands there.
    let custom = CUSTOM.load(Ordering::Relaxed) || !quality_rows.iter().any(|(k, _, _)| *k == current);
    let chosen = if custom { sq::CUSTOM_KEY.to_string() } else { current.clone() };
    let quality_label = quality_rows.iter().find(|(k, _, _)| *k == chosen).map_or(String::new(), |(_, l, _)| l.clone());
    let quality_options = quality_rows
        .into_iter()
        .map(|(key, label, pair)| {
            let on = key == chosen;
            (label, on, pick(move |c| match pair {
                None => CUSTOM.store(true, Ordering::Relaxed),
                Some((q, f)) => {
                    CUSTOM.store(false, Ordering::Relaxed);
                    change(c, None, Some(q.to_string()), Some(f));
                }
            }))
        })
        .collect();
    rows.push(field_row("Quality", crate::select::select_small("camera-quality", quality_label, quality_options, cx)));
    if custom {
        let max_height = caps.ceiling.or(caps.live).map(|m| m.height);
        let sizes = sq::camera_quality_order()
            .filter(|q| *q == "native" || max_height.is_none_or(|mh| sq::quality_box(q).is_none_or(|(_, h)| f64::from(h) <= mh)))
            .map(|q| {
                let label = match sq::quality_box(q) {
                    Some((w, h)) => format!("{q} \u{b7} {w}\u{d7}{h}"),
                    None => "Native".to_string(),
                };
                (label, q == quality, pick(move |c| change(c, None, Some(q.to_string()), None)))
            })
            .collect::<Vec<_>>();
        let size_label = sizes.iter().find(|(_, on, _)| *on).map_or(quality.clone(), |(l, _, _)| l.clone());
        rows.push(field_row("Resolution", crate::select::select_small("camera-resolution", size_label, sizes, cx)));
        let max_fps = caps.ceiling.or(caps.live).map(|m| m.fps);
        let mut rates: Vec<f64> = sq::CAMERA_FPS_OPTIONS.iter().copied().filter(|f| max_fps.is_none_or(|m| *f <= m + 0.5)).collect();
        if !rates.contains(&fps) {
            rates.push(fps);
        }
        rates.sort_by(f64::total_cmp);
        let rate_options = rates.into_iter().map(|f| (format!("{f} fps"), f == fps, pick(move |c| change(c, None, None, Some(f))))).collect();
        rows.push(field_row("Frame rate", crate::select::select_small("camera-fps", format!("{fps} fps"), rate_options, cx)));
    }
    rows.push(switch_row("camera-mirror", "Mirror my own view", "cameraMirrored", true, cx));
    rows
}

/// The popup's width and contents: `CameraPreview` while off, `CameraMenu` while on.
pub fn body(cx: &mut Context<Client>) -> (f32, Vec<AnyElement>) {
    if crate::camera::running() {
        let off = div()
            .id("camera-off")
            .px(px(10.0))
            .py_2()
            .rounded(px(10.0))
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::DANGER))
            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
            .child("Turn camera off")
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.set_camera(false);
                cx.notify();
            }));
        let mut rows = fields(cx);
        let mirror = rows.len() - 1;
        rows.insert(mirror, switch_row("camera-face", "Keep my face centered", "faceFramingEnabled", true, cx));
        // With following on the crop is already on your face, so a one-off look would move nothing.
        let centre = (!crate::face::enabled()).then(|| {
            div()
                .id("camera-centre")
                .px(px(10.0))
                .py_2()
                .rounded(px(10.0))
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::ACCENT_10))
                .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                .when(crate::face::detecting(), |d| d.opacity(0.5))
                .child("Center it now")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    crate::face::recentre_once(this.call_server().1);
                    cx.notify();
                }))
                .into_any_element()
        });
        let mut body = vec![
            div().flex().flex_col().gap_1().px_2().py(px(6.0)).children(rows).into_any_element(),
            div().mx_1().my(px(6.0)).h(px(1.0)).bg(rgb(t::NEUTRAL_6)).into_any_element(),
        ];
        body.extend(centre);
        body.push(off.into_any_element());
        return (330.0, body);
    }
    let has_picture = crate::camera::previewing() && crate::camera::frames() > 0;
    let error = *PREVIEW_ERROR.lock().unwrap();
    let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, crate::camera::CAMERA_TRACK);
    let picture = div()
        .relative()
        .h(px(198.0))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(rgb(0x000000))
        .children(has_picture.then(|| crate::video_presenter::video_tile(own, 12.0)))
        .children((!has_picture).then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(error.unwrap_or("Starting camera\u{2026}"))
                .children(error.map(|_| {
                    ui::button("camera-retry", ui::Tone::Neutral, ui::Size::XSmall)
                        .child(div().flex().items_center().gap_1().child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 14.0, t::TEXT)).child("Retry"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            restart_preview();
                            cx.notify();
                        }))
                }))
        }));
    let cancel = ui::button("camera-cancel", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").device_menu = None;
        crate::camera::stop();
        *DRAFT.lock().unwrap() = None;
        cx.notify();
    }));
    let start = ui::button("camera-start", ui::Tone::Primary, ui::Size::Small).child("Turn camera on");
    let start = if has_picture {
        start.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            // The preview's choices are kept now, as `start` sets them in Gryt.
            if let Some((device, quality, fps)) = DRAFT.lock().unwrap().take() {
                crate::user_store_file::set("cameraID", json!(device));
                crate::user_store_file::set("cameraQuality", json!(quality));
                crate::user_store_file::set("cameraFps", json!(fps));
            }
            this.set_camera(true);
            cx.notify();
        }))
    } else {
        start.opacity(0.5)
    };
    let mut rows = fields(cx);
    let mirror = rows.len() - 1;
    rows.insert(mirror, switch_row("camera-face", "Keep my face centered", "faceFramingEnabled", true, cx));
    rows.push(switch_row("camera-preview-first", "Show this preview first", "cameraPreviewFirst", true, cx));
    (
        380.0,
        vec![
            div().px_1().pt_1().pb(px(10.0)).text_size(px(15.0)).font_family(t::font_body_extrabold()).child("Turn your camera on").into_any_element(),
            picture.into_any_element(),
            div().flex().flex_col().gap(px(6.0)).px_1().py_3().children(rows).into_any_element(),
            div().flex().justify_end().gap_2().child(cancel).child(start).into_any_element(),
        ],
    )
}
