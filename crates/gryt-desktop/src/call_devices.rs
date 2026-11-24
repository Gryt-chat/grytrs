//! `MicMenu` and `HeadsetMenu`, and `SplitControl`'s arrow that opens them. Each menu is a
//! 320px popup 12px above its control, its left edge on the control's.

use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{canvas, div, prelude::*, px, AnyElement, Bounds, Context, MouseButton, Pixels};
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

static CONTROLS: Mutex<Option<HashMap<&'static str, Bounds<Pixels>>>> = Mutex::new(None);

fn key(menu: Menu) -> &'static str {
    match menu {
        Menu::Mic => "mic",
        Menu::Speaker => "speaker",
        Menu::Camera => "camera",
    }
}

/// `SplitControl`: the arrow on the left, the button on the right, in one pill. Live greens the
/// whole pill; anything else only colours the inner button.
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
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            this.toggle_device_menu(menu);
            // Off, the camera's arrow opens the preview too.
            #[cfg(target_os = "macos")]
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
        .bg(rgb(if live { t::SUCCESS_6 } else { t::NEUTRAL_5 }))
        .child(probe)
        // `outline: 2px solid accent-9` 2px out, which takes no room.
        .children(open.then(|| div().absolute().top(px(-4.0)).bottom(px(-4.0)).left(px(-4.0)).right(px(-4.0)).rounded_full().border_2().border_color(rgb(t::ACCENT_9))))
        .child(arrow)
        .child(button)
        .into_any_element()
}

fn header(text: &'static str) -> gpui::Div {
    div().px(px(10.0)).pt_2().pb_1().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(text)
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
        .child(cd::OPEN_AUDIO_SETTINGS)
        .child(icons::icon(icons::ARROW_RIGHT_BOLD, 12.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.shared.lock().expect("ui state").device_menu = None;
            this.open_user_settings("sound-video/audio");
            cx.notify();
        }))
        .into_any_element()
}

/// `Select size="small"`, with its list drawn under it while open.
pub(crate) fn select(id: &'static str, current: &str, options: Vec<(String, Option<String>, bool)>, open: bool, menu: Menu, cx: &mut Context<Client>) -> AnyElement {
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
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            st.device_select_open = !st.device_select_open;
            drop(st);
            cx.notify();
        }));
    let list = open.then(|| {
        div()
            .absolute()
            .top(px(36.0))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            .children(options.into_iter().enumerate().map(|(ix, (label, value, fresh))| {
                let on = label == current;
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
                    .children(on.then(|| div().ml_auto().child(icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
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
    // Deferred, so the list paints over the rows that come after it.
    div().relative().child(trigger).children(list.map(|l| gpui::deferred(l).with_priority(1))).into_any_element()
}

/// The open menu, at the window's root.
pub fn menu(view: &Shared, c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let menu = view.device_menu?;
    let at = CONTROLS.lock().expect("controls").as_ref()?.get(key(menu)).copied()?;
    let select_open = view.device_select_open;
    let mut width = 320.0;
    let body: Vec<AnyElement> = match menu {
        Menu::Mic => {
            let current = cd::mic_value(Some(view.mic_name.as_str()), &view.mic_devices).unwrap_or("").to_string();
            let options = view.mic_devices.iter().map(|d| (d.clone(), Some(d.clone()), view.fresh_mics.contains(d))).collect();
            // Before the gate and the mute, so it moves whenever the mic hears you.
            let level = if view.in_voice.is_some() { cd::level(view.mic_raw_db) } else { 0.0 };
            let muted = view.muted || view.server_muted;
            let rnnoise = c.rnnoise;
            vec![
                header(cd::MICROPHONE).into_any_element(),
                div().px(px(10.0)).pt(px(2.0)).pb(px(6.0)).child(select("mic-select", &current, options, select_open, menu, cx)).into_any_element(),
                div()
                    .px(px(10.0))
                    .pt(px(6.0))
                    .pb_1()
                    .child(
                        div().h(px(6.0)).overflow_hidden().rounded_full().bg(rgb(t::NEUTRAL_6)).child(
                            div().h_full().w(gpui::relative(level)).rounded_full().bg(rgb(if muted { t::ACCENT_7 } else { t::SUCCESS_9 })),
                        ),
                    )
                    .children(muted.then(|| div().mt(px(6.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).child(cd::MUTED_LINE)))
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
                    .cursor_pointer()
                    .text_size(px(t::TEXT_SM))
                    .child(div().flex_1().child(cd::NOISE_SUPPRESSION))
                    .child(ui::switch("mic-noise-switch", rnnoise))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.rnnoise = !this.rnnoise;
                        cx.notify();
                    }))
                    .into_any_element(),
                settings_link(cx),
            ]
        }
        Menu::Speaker => {
            let options: Vec<(String, Option<String>, bool)> = cd::speaker_options(&view.speaker_devices).into_iter().map(|(l, v)| (l, v, false)).collect();
            let current = if view.speaker_name.is_empty() { cd::DEFAULT.to_string() } else { view.speaker_name.clone() };
            vec![
                header(cd::SPEAKER).into_any_element(),
                div().px(px(10.0)).pt(px(2.0)).pb(px(6.0)).child(select("speaker-select", &current, options, select_open, menu, cx)).into_any_element(),
                rule().into_any_element(),
                settings_link(cx),
            ]
        }
        Menu::Camera => {
            #[cfg(target_os = "macos")]
            let (w, body) = crate::camera_ui::body(select_open, cx);
            #[cfg(not(target_os = "macos"))]
            let (w, body) = (320.0, Vec::new());
            width = w;
            body
        }
    };
    let bottom = f32::from(at.origin.y) - crate::titlebar::HEIGHT - 12.0;
    Some(
        div()
            .id("device-menu-backdrop")
            .absolute()
            .inset_0()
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
                    .left(at.origin.x)
                    .top(px(bottom))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w(px(width))
                            .map(|d| if menu == Menu::Camera && width > 330.0 { d.p_3().rounded(px(18.0)) } else { d.p_2().rounded(px(16.0)) })
                            .bg(rgb(t::NEUTRAL_2))
                            .border_1()
                            .border_color(rgb(t::NEUTRAL_6))
                            .shadow_lg()
                            .text_color(rgb(t::TEXT))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(body),
                    ),
            )
            .into_any_element(),
    )
}
