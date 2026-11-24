//! `CameraControl` on the call bar, with `CameraPreview` while the camera is off and `CameraMenu`
//! while it's on. Quality, mirroring and face framing aren't here yet; see PORT.md.

use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use gryt_core::call_controls::State;
use serde_json::json;

use crate::call_devices::Menu;
use crate::theme::rgb;
use crate::{icons, theme as t, ui, Client, Shared};

/// Why the preview has no picture, when it failed to start.
static PREVIEW_ERROR: Mutex<Option<&'static str>> = Mutex::new(None);

pub fn camera_id() -> String {
    crate::user_store_file::read().get("cameraID", json!("")).as_str().unwrap_or("").to_string()
}

pub fn camera_fps() -> u32 {
    crate::user_store_file::read().get("cameraFps", json!(30)).as_u64().unwrap_or(30) as u32
}

fn preview_first() -> bool {
    crate::user_store_file::read().get("cameraPreviewFirst", json!(true)).as_bool().unwrap_or(true)
}

/// The preview, for the popup that just opened.
pub fn open_preview() {
    *PREVIEW_ERROR.lock().unwrap() = crate::camera::start(&camera_id(), camera_fps(), 0, false).err();
}

/// Each frame: a preview whose popup has closed is stopped, as unmounting `CameraPreview` does.
pub fn sync(view: &Shared) {
    if view.device_menu != Some(Menu::Camera) && crate::camera::previewing() {
        crate::camera::stop();
    }
}

/// Off, it opens the preview, or turns straight on. On, pressing it turns it off and the arrow opens the menu.
type Click = Box<dyn Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App)>;

pub fn button(view: &Shared, allowed: bool, bar: impl Fn(&'static str, &'static str, State, Click) -> AnyElement, cx: &mut Context<Client>) -> Option<AnyElement> {
    let on = crate::camera::running();
    if !allowed && !on {
        return None;
    }
    let state = if on { State::Live } else { State::Idle };
    let press = cx.listener(move |this, _, _, cx| {
        if on {
            this.set_camera(false);
        } else if preview_first() {
            this.toggle_device_menu(Menu::Camera);
            open_preview();
        } else {
            this.set_camera(true);
        }
        cx.notify();
    });
    let button = bar("call-camera", if on { icons::CAMERA_FILL } else { icons::CAMERA_SLASH_FILL }, state, Box::new(press));
    Some(crate::call_devices::split(view, Menu::Camera, state, button, cx))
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

fn camera_select(select_open: bool, cx: &mut Context<Client>) -> AnyElement {
    let devices = crate::camera::devices();
    let id = camera_id();
    let current = devices.iter().find(|(d, _)| *d == id).or(devices.first()).map_or(String::new(), |(_, n)| n.clone());
    let options = devices.into_iter().map(|(d, n)| (n, Some(d), false)).collect();
    crate::call_devices::select("camera-select", &current, options, select_open, Menu::Camera, cx)
}

/// The popup's width and contents: `CameraPreview` while off, `CameraMenu` while on.
pub fn body(select_open: bool, cx: &mut Context<Client>) -> (f32, Vec<AnyElement>) {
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
        return (
            330.0,
            vec![
                div().flex().flex_col().gap_1().px_2().py(px(6.0)).child(field_row("Camera", camera_select(select_open, cx))).into_any_element(),
                div().mx_1().my(px(6.0)).h(px(1.0)).bg(rgb(t::NEUTRAL_6)).into_any_element(),
                off.into_any_element(),
            ],
        );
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
                            open_preview();
                            cx.notify();
                        }))
                }))
        }));
    let first = preview_first();
    let switch_row = div()
        .id("camera-preview-first")
        .flex()
        .min_h(px(36.0))
        .items_center()
        .justify_between()
        .gap_3()
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(div().font_family(t::font_body_semibold()).child("Show this preview first"))
        .child(ui::switch("camera-preview-first-switch", first))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            crate::user_store_file::set("cameraPreviewFirst", json!(!first));
            cx.notify();
        }));
    let cancel = ui::button("camera-cancel", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").device_menu = None;
        crate::camera::stop();
        cx.notify();
    }));
    let start = ui::button("camera-start", ui::Tone::Primary, ui::Size::Small).child("Turn camera on");
    let start = if has_picture {
        start.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.set_camera(true);
            cx.notify();
        }))
    } else {
        start.opacity(0.5)
    };
    (
        380.0,
        vec![
            div().px_1().pt_1().pb(px(10.0)).text_size(px(15.0)).font_family(t::font_body_extrabold()).child("Turn your camera on").into_any_element(),
            picture.into_any_element(),
            div().flex().flex_col().gap(px(6.0)).px_1().py_3().child(field_row("Camera", camera_select(select_open, cx))).child(switch_row).into_any_element(),
            div().flex().justify_end().gap_2().child(cancel).child(start).into_any_element(),
        ],
    )
}
