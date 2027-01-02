use gryt_core::lang::tr;
use gryt_core::trf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use gryt_core::call_controls::State;
use gryt_core::stream_quality as sq;
use serde_json::json;

use crate::call_devices::Menu;
use crate::select::Pick;
use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client, Shared};

static PREVIEW_ERROR: Mutex<Option<&'static str>> = Mutex::new(None);
static DRAFT: Mutex<Option<(String, String, f64)>> = Mutex::new(None);
static WAS_ON: AtomicBool = AtomicBool::new(false);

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

fn shown() -> (String, String, f64) {
    DRAFT.lock().unwrap().clone().unwrap_or_else(|| (camera_id(), camera_quality(), f64::from(camera_fps())))
}

pub fn open_preview() {
    *DRAFT.lock().unwrap() = Some((camera_id(), camera_quality(), f64::from(camera_fps())));
    restart_preview();
}

pub fn preview_error() -> Option<&'static str> {
    PREVIEW_ERROR.lock().unwrap().or_else(crate::camera::error)
}

pub fn start_page_preview() {
    *DRAFT.lock().unwrap() = None;
    restart_preview();
}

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
    let _ = crate::camera::start(&camera_id(), &camera_quality(), camera_fps(), 0, true);
    crate::face::follow(c.call_server().1);
}

pub fn sync(menu_open: bool) -> bool {
    let on = crate::camera::running();
    let flipped = WAS_ON.swap(on, Ordering::Relaxed) != on;
    if !menu_open && !crate::camera_settings::showing() {
        if crate::camera::previewing() {
            crate::camera::stop();
        }
        *DRAFT.lock().unwrap() = None;
        *PREVIEW_ERROR.lock().unwrap() = None;
    }
    let mirrored = stored_flag("cameraMirrored", true);
    crate::video_presenter::set_mirrored(crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, crate::camera::CAMERA_TRACK), mirrored);
    menu_open && flipped
}

type Click = Box<dyn Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App)>;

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

fn press(this: &mut Client, on: bool) {
    if !on && this.has_no_video() {
        return;
    }
    if on {
        this.set_camera(false);
    } else if stored_flag("cameraPreviewFirst", true) {
        this.toggle_device_menu(Menu::Camera);
        open_preview();
    } else {
        this.set_camera(true);
    }
}

pub fn rail_button(allowed: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let on = crate::camera::running();
    if !allowed && !on {
        return None;
    }
    let button = crate::call_capsule::media_button("rail-camera", if on { icons::CAMERA_FILL } else { icons::CAMERA_SLASH_FILL }, on)
        .aria_label(if on { tr("Turn camera off") } else { tr("Turn camera on") })
        .on_release(cx.listener(move |this, _, _, cx| {
            if !on {
                this.back_to_call();
            }
            press(this, on);
            cx.notify();
        }));
    Some(button.into_any_element())
}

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
        .on_release(cx.listener(move |_, _, _, cx| {
            crate::user_store_file::set(key, json!(!on));
            cx.notify();
        }))
        .into_any_element()
}

fn pick(f: impl Fn(&mut Client) + 'static) -> Pick {
    Rc::new(f)
}

fn fields(cx: &mut Context<Client>) -> Vec<AnyElement> {
    let (device, quality, fps) = shown();
    let devices = crate::camera::devices();
    let (current, device_label) = devices.iter().find(|(d, _)| *d == device).or(devices.first()).map_or((String::new(), tr("No cameras found").to_string()), |(d, n)| (d.clone(), n.clone()));
    let device_options = devices.into_iter().map(|(d, n)| (n, d == current, pick(move |c| change(c, Some(d.clone()), None, None)))).collect();
    let mut rows = vec![field_row(tr("Camera"), crate::select::select_small("camera-select", device_label, device_options, cx))];

    let caps = crate::camera::capabilities(&device);
    let max_height = caps.ceiling.or(caps.live).map(|m| m.height);
    let native = sq::native_detail(&caps, quality == "native" && (crate::camera::running() || crate::camera::previewing())).map_or(tr("Native").to_string(), |d| trf!("Native \u{b7} {size}", size = d));
    let sizes = sq::camera_quality_order()
        .filter(|q| *q == "native" || max_height.is_none_or(|mh| sq::quality_box(q).is_none_or(|(_, h)| f64::from(h) <= mh)))
        .map(|q| {
            let label = match sq::quality_box(q) {
                Some((w, h)) => format!("{q} \u{b7} {w}\u{d7}{h}"),
                None => native.clone(),
            };
            (label, q == quality, pick(move |c| change(c, None, Some(q.to_string()), None)))
        })
        .collect::<Vec<_>>();
    let size_label = sizes.iter().find(|(_, on, _)| *on).map_or(quality.clone(), |(l, _, _)| l.clone());
    rows.push(field_row(tr("Resolution"), crate::select::select_small("camera-resolution", size_label, sizes, cx)));
    let max_fps = caps.ceiling.or(caps.live).map(|m| m.fps);
    let mut rates: Vec<f64> = sq::CAMERA_FPS_OPTIONS.iter().copied().filter(|f| max_fps.is_none_or(|m| *f <= m + 0.5)).collect();
    if !rates.contains(&fps) {
        rates.push(fps);
    }
    rates.sort_by(f64::total_cmp);
    let rate_options = rates.into_iter().map(|f| (format!("{f} fps"), f == fps, pick(move |c| change(c, None, None, Some(f))))).collect();
    rows.push(field_row(tr("Frame rate"), crate::select::select_small("camera-fps", format!("{fps} fps"), rate_options, cx)));
    rows.push(switch_row("camera-mirror", tr("Mirror my own view"), "cameraMirrored", true, cx));
    rows
}

pub fn body(cx: &mut Context<Client>) -> (f32, Vec<AnyElement>) {
    if crate::camera::running() {
        let off = div()
            .id("camera-off")
            .px(px(10.0))
            .py_2()
            .rounded(px(10.0))
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::DANGER_11))
            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
            .child(tr("Turn camera off"))
            .on_pick(cx.listener(|this, _, _, cx| {
                this.set_camera(false);
                cx.notify();
            }));
        let mut rows = fields(cx);
        if cfg!(any(target_os = "macos", windows, target_os = "linux")) {
            let mirror = rows.len() - 1;
            rows.insert(mirror, switch_row("camera-face", tr("Keep my face centered"), "faceFramingEnabled", !cfg!(target_os = "linux"), cx));
        }
        let centre = (cfg!(any(target_os = "macos", windows, target_os = "linux")) && !crate::face::enabled()).then(|| {
            div()
                .id("camera-centre")
                .px(px(10.0))
                .py_2()
                .rounded(px(10.0))
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::ink(t::ACCENT_10)))
                .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                .child(tr("Center it now"))
                .on_pick(cx.listener(|this, _, _, cx| {
                    if crate::face::detecting() {
                        crate::toasts::push(&mut this.shared.lock().expect("ui state"), crate::toasts::line("camera", tr("Still looking for your face."), crate::toasts::Tone::Plain, crate::now_ms()));
                    } else {
                        crate::face::recentre_once(this.call_server().1);
                    }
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
    let error = preview_error();
    let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, crate::camera::CAMERA_TRACK);
    let picture = div()
        .relative()
        .h(px(198.0))
        .rounded(px(12.0))
        .overflow_hidden()
        .bg(rgb(0x000000))
        .children(has_picture.then(|| crate::video_presenter::video_tile(crate::video_presenter::preview_view(own), 12.0)))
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
                .child(error.unwrap_or(tr("Starting camera\u{2026}")))
                .children(error.map(|_| {
                    ui::button("camera-retry", ui::Tone::Neutral, ui::Size::XSmall)
                        .child(div().flex().items_center().gap_1().child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 14.0, t::TEXT)).child(tr("Retry")))
                        .on_release(cx.listener(|_, _, _, cx| {
                            restart_preview();
                            cx.notify();
                        }))
                }))
        }));
    let cancel = ui::button("camera-cancel", ui::Tone::Ghost, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").device_menu = None;
        crate::camera::stop();
        *DRAFT.lock().unwrap() = None;
        cx.notify();
    }));
    let start = ui::button("camera-start", ui::Tone::Primary, ui::Size::Small).child(tr("Turn camera on")).on_release(cx.listener(move |this, _, _, cx| {
        if has_picture {
            if let Some((device, quality, fps)) = DRAFT.lock().unwrap().take() {
                crate::user_store_file::set("cameraID", json!(device));
                crate::user_store_file::set("cameraQuality", json!(quality));
                crate::user_store_file::set("cameraFps", json!(fps));
            }
            this.set_camera(true);
        } else {
            let why = error.unwrap_or(tr("Your camera is still starting."));
            crate::toasts::push(&mut this.shared.lock().expect("ui state"), crate::toasts::line("camera", why, crate::toasts::Tone::Bad, crate::now_ms()));
        }
        cx.notify();
    }));
    let mut rows = fields(cx);
    if cfg!(any(target_os = "macos", windows, target_os = "linux")) {
        let mirror = rows.len() - 1;
        rows.insert(mirror, switch_row("camera-face", tr("Keep my face centered"), "faceFramingEnabled", !cfg!(target_os = "linux"), cx));
    }
    rows.push(switch_row("camera-preview-first", tr("Show this preview first"), "cameraPreviewFirst", true, cx));
    (
        380.0,
        vec![
            div().px_1().pt_1().pb(px(10.0)).text_size(px(15.0)).font_family(t::font_body_extrabold()).child(tr("Turn your camera on")).into_any_element(),
            picture.into_any_element(),
            div().flex().flex_col().gap(px(6.0)).px_1().py_3().children(rows).into_any_element(),
            div().flex().justify_end().gap_2().child(cancel).child(start).into_any_element(),
        ],
    )
}
