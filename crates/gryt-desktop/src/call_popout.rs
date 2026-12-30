use gryt_core::lang::tr;
use gpui::{div, prelude::*, px, size, AnyWindowHandle, Bounds, Context, Entity, Window, WindowBounds, WindowControlArea, WindowOptions};
use crate::ui::Release;
use std::sync::Mutex;

use crate::theme::rgb;
use crate::{icons, theme as t, Client};

const WIDTH: f32 = 480.0;
const HEIGHT: f32 = 300.0;
const BAR: f32 = 34.0;

static OPEN: Mutex<Option<(AnyWindowHandle, gryt_core::voice_grip::Stop)>> = Mutex::new(None);

pub fn is_open() -> bool {
    OPEN.lock().expect("popout").is_some()
}

pub fn open(c: &mut Client, cx: &mut Context<Client>) {
    if let Some((handle, _)) = *OPEN.lock().expect("popout") {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let (title, stop) = {
        let call = c.call_server().0;
        let st = call.lock().expect("ui state");
        let Some(channel) = st.in_voice.as_deref() else { return };
        let name = st.channels.iter().find(|ch| ch.id == channel).map_or(tr("Voice").to_string(), |ch| ch.name.clone());
        let server = if st.server.is_empty() { st.host.clone() } else { st.server.clone() };
        (format!("{name} \u{b7} {server}"), st.voice_stop)
    };
    let client = cx.entity();
    cx.defer(move |cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx))),
            titlebar: None,
            app_id: Some(crate::APP_ID.into()),
            window_min_size: Some(size(px(320.0), px(180.0))),
            focus: true,
            ..Default::default()
        };
        let home = client.clone();
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title(&title);
            #[cfg(target_os = "macos")]
            with_native_window(&title, |w| unsafe {
                let mask: usize = objc2::msg_send![w, styleMask];
                let _: () = objc2::msg_send![w, setStyleMask: mask | 8];
            });
            let back = client.clone();
            window.on_window_should_close(cx, move |_, cx| {
                back.update(cx, |c, cx| close(c, cx));
                true
            });
            cx.new(|cx| {
                cx.observe(&client, |_, _, cx| cx.notify()).detach();
                Popout { client, title, hover: false, pinned: false }
            })
        });
        match opened {
            Ok(handle) => {
                *OPEN.lock().expect("popout") = Some((handle.into(), stop));
                home.update(cx, |c, cx| {
                    c.set_voice_stop(gryt_core::voice_grip::Stop::Hidden);
                    cx.notify();
                });
            }
            Err(e) => eprintln!("popout   could not open: {e}"),
        }
    });
}

fn close(c: &mut Client, cx: &mut Context<Client>) {
    if let Some((_, stop)) = OPEN.lock().expect("popout").take() {
        c.set_voice_stop(stop);
    }
    cx.notify();
}

pub struct Popout {
    client: Entity<Client>,
    title: String,
    hover: bool,
    pinned: bool,
}

#[cfg(target_os = "macos")]
pub(crate) fn with_native_window(title: &str, f: impl FnOnce(&objc2::runtime::AnyObject)) {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::NSString;
    let Some(class) = AnyClass::get(c"NSApplication") else { return };
    // SAFETY: NSApplication, NSArray and NSWindow reads, as AppKit declares them.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class, sharedApplication];
        let windows: Retained<AnyObject> = msg_send![&*app, windows];
        let count: usize = msg_send![&*windows, count];
        for i in 0..count {
            let window: Retained<AnyObject> = msg_send![&*windows, objectAtIndex: i];
            let name: Option<Retained<NSString>> = msg_send![&*window, title];
            if name.is_some_and(|n| n.to_string() == title) {
                return f(&window);
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn keep_on_top(title: &str, on: bool) {
    // SAFETY: NSWindow's `setLevel:`.
    with_native_window(title, |w| unsafe {
        let _: () = objc2::msg_send![w, setLevel: if on { 3isize } else { 0isize }];
    });
}

#[cfg(windows)]
fn keep_on_top_windows(window: &Window, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE};
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    // SAFETY: this window's own handle; only its z-order changes.
    let _ = unsafe { SetWindowPos(HWND(h.hwnd.get() as *mut _), Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

impl Render for Popout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
        let (hover, pinned) = (self.hover, self.pinned);
        let (body, controls) = self.client.update(cx, |c, cx| {
            let call = c.call_server().0;
            let view = crate::shown(call.lock().expect("ui state").clone());
            crate::shared_browser::follow_focus(window, cx);
            let body = crate::voice_view::popout_panel(&view, w - 2.0, (h - BAR - 2.0).max(0.0), cx);
            let controls = crate::call_capsule::capsule_row(view.call_since.is_some(), crate::voice_rail_controls(true, view.muted, view.deafened, (view.may_in_call("share_video"), view.may_in_call("share_screen")), cx));
            (body, controls)
        });
        let Some(body) = body else {
            let client = self.client.clone();
            cx.defer_in(window, move |_, window, cx| {
                client.update(cx, |c, cx| close(c, cx));
                window.remove_window();
            });
            return div().into_any_element();
        };
        let pin = div()
            .id("popout-pin")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded_full()
            .cursor_pointer()
            .occlude()
            .when(pinned, |d| d.bg(rgb(t::ACCENT_9)))
            .child(icons::icon(icons::PUSH_PIN_FILL, 13.0, if pinned { t::ON_ACCENT } else { t::NEUTRAL_11 }))
            .on_release(cx.listener(|this, _, _window, cx| {
                this.pinned = !this.pinned;
                #[cfg(target_os = "macos")]
                keep_on_top(&this.title, this.pinned);
                #[cfg(windows)]
                keep_on_top_windows(_window, this.pinned);
                cx.notify();
            }));
        let back = div()
            .id("popout-close")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded_full()
            .cursor_pointer()
            .occlude()
            .hover(|s| s.bg(rgb(t::NEUTRAL_5)))
            .child(icons::icon(icons::X_BOLD, 13.0, t::MUTED))
            .on_release(cx.listener(|this, _, window, cx| {
                this.client.update(cx, |c, cx| close(c, cx));
                window.remove_window();
            }));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(BAR))
            .pl_3()
            .pr_2()
            .border_b_1()
            .border_color(rgb(t::NEUTRAL_5))
            .text_size(px(13.0))
            .font_weight(gpui::FontWeight::EXTRA_BOLD)
            .window_control_area(WindowControlArea::Drag)
            .child(div().flex_none().size(px(8.0)).rounded_full().bg(rgb(t::SUCCESS_9)))
            .child(div().flex_1().min_w_0().truncate().child(self.title.clone()))
            .child(pin)
            .child(back);
        let tray = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(14.0))
            .flex()
            .justify_center()
            .opacity(if hover { 1.0 } else { 0.0 })
            .when(hover, |d| d.child(controls));
        div()
            .id("call-popout")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(t::NEUTRAL_2))
            .border_1()
            .border_color(rgb(if pinned { t::ACCENT_9 } else { t::NEUTRAL_6 }))
            .text_color(rgb(t::TEXT))
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                this.hover = *on;
                cx.notify();
            }))
            .child(bar)
            .child(div().relative().flex_1().min_h(px(0.0)).child(body).child(tray))
            .into_any_element()
    }
}

#[cfg(feature = "shot")]
pub fn shot(path: String, cx: &mut gpui::App) {
    let Some((handle, _)) = *OPEN.lock().expect("popout") else {
        eprintln!("shot     no popout is open");
        return;
    };
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            match window.render_to_image().map_err(|e| e.to_string()).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
                Ok(()) => println!("shot     {path}"),
                Err(e) => eprintln!("shot     {path}: {e}"),
            }
            window.refresh();
        });
    });
}
