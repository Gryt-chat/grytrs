//! `usePopoutStreams` and `popoutStream`: a share or camera in a 640×480 window of its own, with the
//! share's own volume, out of the grid until the window closes.

use gpui::{div, prelude::*, px, size, AnyWindowHandle, App, Bounds, Context, Entity, MouseButton, Window, WindowBounds, WindowControlArea, WindowOptions};
use std::sync::Mutex;

use crate::theme::{rgb, rgba};
use crate::{icons, Client};

/// `POPUP_STYLES`: the popup's own colours, the same in either theme.
const TOOLBAR: u32 = 0x111318;
const TEXT: u32 = 0xe0e0e6;
const BORDER: u32 = 0x444444;
const PINNED: u32 = 0x3b82f6;

/// Each popped-out item with its window, by grid item id.
static OPEN: Mutex<Vec<(String, AnyWindowHandle)>> = Mutex::new(Vec::new());

/// `poppedOutItems`.
pub fn popped() -> Vec<String> {
    OPEN.lock().unwrap().iter().map(|(id, _)| id.clone()).collect()
}

fn forget(item: &str) -> Option<AnyWindowHandle> {
    let mut open = OPEN.lock().unwrap();
    let i = open.iter().position(|(id, _)| id == item)?;
    Some(open.remove(i).1)
}

/// `popout`: opens `item` in its own window, or closes the one it already has.
pub fn open(item: String, title: String, cx: &mut Context<Client>) {
    if let Some(handle) = forget(&item) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        cx.notify();
        return;
    }
    let client = cx.entity();
    cx.defer(move |cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(640.0), px(480.0)), cx))),
            // Electron's `frame: false` with `minWidth: 320, minHeight: 180` for an about:blank popup.
            titlebar: None,
            window_min_size: Some(size(px(320.0), px(180.0))),
            focus: true,
            ..Default::default()
        };
        let (home, key) = (client.clone(), item.clone());
        let opened = cx.open_window(options, move |window, cx| {
            window.set_window_title(&title);
            // GPUI makes a window with no titlebar fixed-size, and `window.open` asks for `resizable=yes`.
            #[cfg(target_os = "macos")]
            crate::call_popout::with_native_window(&title, |w| unsafe {
                let mask: usize = objc2::msg_send![w, styleMask];
                let _: () = objc2::msg_send![w, setStyleMask: mask | 8];
            });
            let (back, gone) = (client.clone(), item.clone());
            window.on_window_should_close(cx, move |_, cx| {
                forget(&gone);
                back.update(cx, |_, cx| cx.notify());
                true
            });
            cx.new(|cx| {
                cx.observe(&client, |_, _, cx| cx.notify()).detach();
                VideoPopout { client, item, title, pinned: false }
            })
        });
        match opened {
            Ok(handle) => {
                OPEN.lock().unwrap().push((key, handle.into()));
                home.update(cx, |_, cx| cx.notify());
            }
            Err(e) => eprintln!("popout   could not open: {e}"),
        }
    });
}

pub struct VideoPopout {
    client: Entity<Client>,
    item: String,
    title: String,
    pinned: bool,
}

impl Render for VideoPopout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let item = self.item.clone();
        let found = self.client.update(cx, |c, cx| {
            let view = crate::shown(c.call_server().0.lock().expect("ui state").clone());
            let (underlay, audio) = crate::voice_view::popout_item(&view, &item)?;
            let volume = audio.map(|a| {
                let at = crate::voice_view::share_volume(a);
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .occlude()
                    .child(
                        div()
                            .id("popout-video-mute")
                            .flex()
                            .p(px(4.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff14)))
                            .aria_label(if at > 0 { "Mute" } else { "Unmute" })
                            .child(icons::icon(if at > 0 { icons::SPEAKER_HIGH_FILL } else { icons::SPEAKER_SLASH_FILL }, 16.0, TEXT))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                this.set_share_volume(a, if at > 0 { 0 } else { 100 });
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(80.0)).child(crate::display::slider(crate::voice_view::share_slider_id(a, "popout"), at, 0, 200, 1, move |c, v| c.set_share_volume(a, v), cx)))
            });
            Some((underlay, volume))
        });
        // `onClose` when the item leaves the grid or its tracks end.
        let Some((underlay, volume)) = found else {
            let client = self.client.clone();
            forget(&self.item);
            cx.defer_in(window, move |_, window, cx| {
                window.remove_window();
                client.update(cx, |_, cx| cx.notify());
            });
            return div().into_any_element();
        };
        let pinned = self.pinned;
        let pin = div()
            .id("popout-video-pin")
            .flex()
            .items_center()
            .gap_1()
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(rgb(if pinned { PINNED } else { BORDER }))
            .text_size(px(12.0))
            .text_color(rgb(if pinned { PINNED } else { TEXT }))
            .cursor_pointer()
            .occlude()
            .hover(|s| s.bg(rgba(0xffffff14)))
            .child(icons::icon(icons::PUSH_PIN_FILL, 14.0, if pinned { PINNED } else { TEXT }))
            .child(if pinned { "Pinned" } else { "Pin" })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.pinned = !this.pinned;
                #[cfg(target_os = "macos")]
                crate::call_popout::keep_on_top(&this.title, this.pinned);
                cx.notify();
            }));
        let close = div()
            .id("popout-video-close")
            .flex()
            .p(px(4.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .occlude()
            .hover(|s| s.bg(rgba(0xff3c3c4d)))
            .aria_label("Close")
            .child(icons::icon(icons::X_BOLD, 14.0, TEXT))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                forget(&this.item);
                this.client.update(cx, |_, cx| cx.notify());
                window.remove_window();
            }));
        let toolbar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px(px(12.0))
            .py(px(6.0))
            .bg(rgb(TOOLBAR))
            .text_size(px(13.0))
            .window_control_area(WindowControlArea::Drag)
            .child(div().flex_1().min_w_0().truncate().font_weight(gpui::FontWeight::MEDIUM).child(self.title.clone()))
            .child(div().flex().items_center().gap(px(6.0)).children(volume).child(pin).child(close));
        div()
            .id("video-popout")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .text_color(rgb(TEXT))
            .child(toolbar)
            .child(div().relative().flex_1().min_h(px(0.0)).children(underlay.map(|id| crate::video_presenter::video_tile(crate::video_presenter::popout_view(id), 0.0))))
            .into_any_element()
    }
}

/// `shot video:<path>` and `tree video:<path>` on the debug socket: the first popout window.
pub fn debug(path: String, tree: bool, cx: &mut App) {
    let Some(handle) = OPEN.lock().unwrap().first().map(|(_, h)| *h) else {
        eprintln!("debug    no video popout is open");
        return;
    };
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            if tree {
                window.capture_layout();
            }
            window.draw(cx).clear(cx);
            let done = if tree {
                window.debug_layout_json().ok_or("nothing captured yet; ask again".to_string()).and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()))
            } else {
                shot(window, &path)
            };
            match done {
                Ok(()) => println!("debug    {path}"),
                Err(e) => eprintln!("debug    {path}: {e}"),
            }
            window.refresh();
        });
    });
}

#[cfg(feature = "shot")]
fn shot(window: &mut Window, path: &str) -> Result<(), String> {
    window.render_to_image().map_err(|e| e.to_string()).and_then(|img| img.save(path).map_err(|e| e.to_string()))
}

#[cfg(not(feature = "shot"))]
fn shot(_: &mut Window, _: &str) -> Result<(), String> {
    Err("needs a build with --features shot".into())
}
