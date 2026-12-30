use gryt_core::lang::tr;
use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{canvas, div, prelude::*, px, AnyElement, Bounds, Context, MouseButton, Pixels};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::call_controls::State;
use gryt_core::call_devices as cd;

use crate::{icons, theme as t, ui, Client, Shared};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Mic,
    Speaker,
    Camera,
}

pub const VOICE_PANEL: &str = "voice-panel";

static CONTROLS: Mutex<Option<HashMap<&'static str, Bounds<Pixels>>>> = Mutex::new(None);

fn key(menu: Menu) -> &'static str {
    match menu {
        Menu::Mic => "mic",
        Menu::Speaker => "speaker",
        Menu::Camera => "camera",
    }
}

pub fn split(view: &Shared, menu: Menu, state: State, button: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    let open = view.device_menu == Some(menu);
    let live = state == State::Live;
    let (caret, hover) = if live { (t::SUCCESS_11, t::SUCCESS_7) } else { (t::ACCENT_11, t::NEUTRAL_6) };
    let arrow = div()
        .id(match menu {
            Menu::Mic => "mic-arrow",
            Menu::Speaker => "speaker-arrow",
            Menu::Camera => "camera-arrow",
        })
        .flex()
        .items_center()
        .justify_center()
        .h(px(44.0))
        .w(px(30.0))
        .rounded_l_full()
        .cursor_pointer()
        .when(open, |d| d.bg(rgb(if live { t::SUCCESS_7 } else { t::ACCENT_4 })))
        .when(!open, |d| d.hover(move |s| s.bg(rgb(hover))))
        .child(icons::icon(
            if open { icons::CARET_DOWN_FILL } else { icons::CARET_UP_FILL },
            11.0,
            if open && !live { t::ACCENT_12 } else { caret },
        ))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.toggle_device_menu(menu);
            if this.shared.lock().expect("ui state").device_menu == Some(menu) {
                crate::ui::menu_pressed(e.position);
            }
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            if menu == Menu::Camera && this.shared.lock().expect("ui state").device_menu == Some(Menu::Camera) && !crate::camera::running() {
                crate::camera_ui::open_preview();
            }
            cx.notify();
        }));
    let probe = canvas(
        move |bounds, _, _| {
            CONTROLS.lock().expect("controls").get_or_insert_with(HashMap::new).insert(key(menu), bounds);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    div()
        .relative()
        .flex()
        .items_center()
        .rounded_full()
        .map(|d| if !live && t::cupertino() { d.bg(crate::ui::system_fill(false)) } else { d.bg(rgb(if live { t::SUCCESS_6 } else { t::NEUTRAL_5 })) })
        .child(probe)
        .children(open.then(|| div().absolute().top(px(-4.0)).bottom(px(-4.0)).left(px(-4.0)).right(px(-4.0)).rounded_full().border_2().border_color(rgb(t::ACCENT_9))))
        .child(arrow)
        .child(button)
        .into_any_element()
}

fn header(text: &'static str) -> gpui::Div {
    div().px(px(10.0)).pt_2().pb_1().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(text)
}

// The same meter as Settings > Voice: springs to the level, green above the noise gate, grey below it.
fn mic_meter(level: Option<(f32, f32)>, gate: f32, muted: bool) -> gpui::Div {
    let (raw, shown) = level.unwrap_or((0.0, 0.0));
    let (f, moving) = crate::display::follow("call-mic-meter", 0, f64::from(shown.clamp(0.0, 100.0)) / 100.0, gryt_core::spring::LEVEL);
    let live = level.is_some() && !muted && raw > gate;
    div()
        .relative()
        .h(px(6.0))
        .rounded_full()
        .bg(rgb(t::NEUTRAL_6))
        .child(div().h_full().w(gpui::relative(f as f32)).rounded_full().bg(rgb(if live { t::SUCCESS_9 } else { t::NEUTRAL_9 })))
        .when(gate > 0.0, |d| d.child(div().absolute().top(px(-3.0)).left(gpui::relative((gate / 100.0).clamp(0.0, 1.0))).ml(px(-1.0)).w(px(2.0)).h(px(12.0)).rounded(px(1.0)).bg(rgb(t::TEXT))))
        .child(crate::display::keep_drawing(moving).absolute())
}

fn rule() -> gpui::Div {
    div().mx_1().my(px(6.0)).h(px(1.0)).bg(rgb(t::NEUTRAL_6))
}

fn settings_link(cx: &mut Context<Client>) -> AnyElement {
    div()
        .id("device-menu-settings")
        .flex()
        .items_center()
        .justify_between()
        .px(px(10.0))
        .py_2()
        .rounded(px(10.0))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .hover(|d| d.bg(rgb(t::NEUTRAL_4)).text_color(rgb(t::TEXT)))
        .child(tr(cd::OPEN_AUDIO_SETTINGS))
        .child(icons::icon(icons::ARROW_RIGHT_BOLD, 12.0, t::MUTED))
        .on_pick(cx.listener(|this, _, _, cx| {
            this.shared.lock().expect("ui state").device_menu = None;
            this.open_user_settings("sound-video/audio");
            cx.notify();
        }))
        .into_any_element()
}

pub fn default_pill() -> gpui::Div {
    div().ml_auto().px(px(6.0)).rounded_full().bg(rgb(t::NEUTRAL_6)).text_size(px(10.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(tr(cd::DEFAULT))
}

pub(crate) fn select(id: &'static str, current: &str, options: Vec<(String, Option<String>, bool)>, os_default: Option<&str>, open: bool, menu: Menu, cx: &mut Context<Client>) -> AnyElement {
    let trigger = div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .h(px(32.0))
        .px_3()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(current.to_string()))
        .child(icons::icon(icons::CARET_UP_DOWN, 14.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            st.device_select_open = !st.device_select_open;
            if st.device_select_open {
                crate::ui::menu_pressed(e.position);
            }
            drop(st);
            cx.notify();
        }));
    let rows = options.len();
    let list = open.then(|| {
        div()
            .flex()
            .flex_col()
            .children(options.into_iter().enumerate().map(|(ix, (label, value, fresh))| {
                let on = label == current;
                let system = value.is_some() && value.as_deref() == os_default;
                div()
                    .id((id, ix))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                    .children(fresh.then(|| {
                        div().ml_auto().px(px(6.0)).rounded_full().bg(rgb(t::SUCCESS_9)).text_size(px(10.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::SUCCESS_1)).child(cd::NEW)
                    }))
                    .children((system && !fresh).then(default_pill))
                    .children(on.then(|| div().ml_auto().child(icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT))))
                    .on_pick(cx.listener(move |this, _, _, cx| {
                        match menu {
                            Menu::Mic => this.choose_mic(value.clone().unwrap_or_default()),
                            Menu::Speaker => this.choose_speaker(value.clone()),
                            Menu::Camera => this.choose_camera(value.clone().unwrap_or_default()),
                        }
                        this.shared.lock().expect("ui state").device_select_open = false;
                        cx.notify();
                    }))
            }))
    });
    div().relative().child(trigger).children(list.map(|l| gpui::deferred(crate::select::dropdown(id, rows, None, l)).with_priority(1))).into_any_element()
}

pub fn menu(view: &Shared, c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let menu = view.device_menu?;
    let at = CONTROLS.lock().expect("controls").as_ref()?.get(key(menu)).copied()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| { let mut st = c.shared.lock().expect("ui state"); st.device_menu = None; st.device_select_open = false; });
    let select_open = view.device_select_open;
    let mut width = 320.0;
    let body: Vec<AnyElement> = match menu {
        Menu::Mic => {
            let current = cd::chosen(&view.mic_name).to_string();
            let options = cd::device_options(&view.mic_devices).into_iter().map(|(l, v)| { let fresh = v.as_ref().is_some_and(|d| view.fresh_mics.contains(d)); (l, v, fresh) }).collect();
            let level = view.in_voice.as_ref().and(view.gate_level).map(|raw| (raw, view.meter_shown));
            let muted = view.muted || view.server_muted;
            let rnnoise = c.rnnoise;
            let installed = crate::noise_model::state() == crate::noise_model::State::Ready;
            vec![
                header(tr(cd::MICROPHONE)).into_any_element(),
                div().px(px(10.0)).pt(px(2.0)).pb(px(6.0)).child(select("mic-select", &current, options, view.os_mic.as_deref(), select_open, menu, cx)).into_any_element(),
                div()
                    .px(px(10.0))
                    .pt(px(6.0))
                    .pb_1()
                    .child(mic_meter(level, c.audio.noise_gate as f32, muted))
                    .children(muted.then(|| div().mt(px(6.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).child(tr(cd::MUTED_LINE))))
                    .into_any_element(),
                rule().into_any_element(),
                div()
                    .id("mic-noise")
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py_2()
                    .rounded(px(10.0))
                    .text_size(px(t::TEXT_SM))
                    .child(div().flex_1().child(tr(cd::NOISE_SUPPRESSION)))
                    .when(!installed, |d| d.child(crate::noise_model::install_button("mic-noise-install", cx)))
                    .when(installed, |d| {
                        d.cursor_pointer().child(ui::switch("mic-noise-switch", rnnoise)).on_release(cx.listener(|this, _, _, cx| {
                            this.rnnoise = !this.rnnoise;
                            this.apply_audio();
                            cx.notify();
                        }))
                    })
                    .into_any_element(),
                settings_link(cx),
            ]
        }
        Menu::Speaker => {
            let options: Vec<(String, Option<String>, bool)> = cd::device_options(&view.speaker_devices).into_iter().map(|(l, v)| (l, v, false)).collect();
            let current = cd::chosen(&view.speaker_name).to_string();
            vec![
                header(tr(cd::SPEAKER)).into_any_element(),
                div().px(px(10.0)).pt(px(2.0)).pb(px(6.0)).child(select("speaker-select", &current, options, view.os_speaker.as_deref(), select_open, menu, cx)).into_any_element(),
                rule().into_any_element(),
                settings_link(cx),
            ]
        }
        Menu::Camera => {
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            let (w, body) = crate::camera_ui::body(cx);
            #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
            let (w, body) = (320.0, Vec::new());
            width = w;
            body
        }
    };
    let bottom = f32::from(at.origin.y) - crate::titlebar::height() - 12.0;
    let left = if menu == Menu::Camera {
        let panel = crate::probe::bounds(VOICE_PANEL).map_or(0.0, |b| f32::from(b.origin.x)) + if width > 330.0 { 0.0 } else { 12.0 };
        px((f32::from(at.origin.x) + f32::from(at.size.width) / 2.0 - width / 2.0).max(panel))
    } else {
        at.origin.x
    };
    Some(
        crate::ui::backdrop("device-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                st.device_menu = None;
                st.device_select_open = false;
                drop(st);
                cx.notify();
            }))
            .child(
                div()
                    .id("device-menu")
                    .absolute()
                    .left(left)
                    .top(px(bottom))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w(px(width))
                            .map(|d| if menu == Menu::Camera && width > 330.0 { d.p_3().rounded(px(18.0)) } else { d.p_2().rounded(px(16.0)) })
                            .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
                            .shadow_lg()
                            .text_color(rgb(t::TEXT))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(body),
                    ),
            )
            .into_any_element(),
    )
}
