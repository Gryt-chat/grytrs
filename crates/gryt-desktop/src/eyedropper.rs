use std::sync::{Arc, Mutex};

#[cfg(windows)]
use gpui::{div, prelude::*, px, FocusHandle, MouseButton, Window};
use gpui::{AnyWindowHandle, App};

struct Shot {
    bgra: Arc<Vec<u8>>,
    width: u32,
    height: u32,
}

static OPEN: Mutex<Option<(AnyWindowHandle, Arc<Shot>)>> = Mutex::new(None);
static PICKED: Mutex<Option<String>> = Mutex::new(None);

pub fn take() -> Option<String> {
    PICKED.lock().expect("eyedropper").take()
}

#[cfg(windows)]
mod gdi {
    pub use crate::tray::win::{GetCursorPos, Point};
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct MonitorInfo {
        pub size: u32,
        pub monitor: Rect,
        pub work: Rect,
        pub flags: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct BitmapInfoHeader {
        pub size: u32,
        pub width: i32,
        pub height: i32,
        pub planes: u16,
        pub bit_count: u16,
        pub compression: u32,
        pub size_image: u32,
        pub x_ppm: i32,
        pub y_ppm: i32,
        pub clr_used: u32,
        pub clr_important: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn MonitorFromPoint(p: Point, flags: u32) -> isize;
        pub fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
        pub fn GetDC(window: isize) -> isize;
        pub fn ReleaseDC(window: isize, dc: isize) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        pub fn CreateCompatibleDC(dc: isize) -> isize;
        pub fn CreateCompatibleBitmap(dc: isize, w: i32, h: i32) -> isize;
        pub fn SelectObject(dc: isize, object: isize) -> isize;
        pub fn BitBlt(dst: isize, x: i32, y: i32, w: i32, h: i32, src: isize, sx: i32, sy: i32, rop: u32) -> i32;
        pub fn GetDIBits(dc: isize, bitmap: isize, start: u32, lines: u32, bits: *mut u8, info: *mut BitmapInfoHeader, usage: u32) -> i32;
        pub fn DeleteObject(object: isize) -> i32;
        pub fn DeleteDC(dc: isize) -> i32;
    }
}

#[cfg(windows)]
fn capture() -> Option<(gdi::Rect, Shot)> {
    use gdi::*;
    const NEAREST: u32 = 2;
    const SRCCOPY_CAPTUREBLT: u32 = 0x00CC_0020 | 0x4000_0000;
    // SAFETY: plain GDI calls on handles made and released here; the buffer is sized for them.
    unsafe {
        let mut at = Point::default();
        GetCursorPos(&mut at);
        let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromPoint(at, NEAREST), &mut info) == 0 {
            return None;
        }
        let r = info.monitor;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(0);
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let before = SelectObject(memory, bitmap);
        let copied = BitBlt(memory, 0, 0, w, h, screen, r.left, r.top, SRCCOPY_CAPTUREBLT) != 0;
        let mut header = BitmapInfoHeader { size: 40, width: w, height: -h, planes: 1, bit_count: 32, ..Default::default() };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        SelectObject(memory, before);
        let read = copied && GetDIBits(memory, bitmap, 0, h as u32, bgra.as_mut_ptr(), &mut header, 0) == h;
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(0, screen);
        if !read {
            return None;
        }
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Some((r, Shot { bgra: Arc::new(bgra), width: w as u32, height: h as u32 }))
    }
}

#[cfg(not(windows))]
fn capture() -> Option<((), Shot)> {
    None
}

fn pixel(shot: &Shot, x: u32, y: u32) -> Option<String> {
    if x >= shot.width || y >= shot.height {
        return None;
    }
    let i = ((y * shot.width + x) * 4) as usize;
    let p = shot.bgra.get(i..i + 4)?;
    Some(format!("#{:02x}{:02x}{:02x}", p[2], p[1], p[0]))
}

fn finish(picked: Option<String>, cx: &mut App) {
    if let Some(hex) = picked {
        println!("eyedrop  {hex}");
        *PICKED.lock().expect("eyedropper") = Some(hex);
        crate::wake();
    }
    if let Some((handle, _)) = OPEN.lock().expect("eyedropper").take() {
        // The click comes from this very window, which can't be updated again until its handler returns.
        cx.defer(move |cx| {
            if let Err(e) = handle.update(cx, |_, window, _| window.remove_window()) {
                eprintln!("eyedrop  could not close: {e}");
            }
        });
    }
    cx.refresh_windows();
}

pub fn pick_at(x: u32, y: u32, cx: &mut App) {
    let shot = OPEN.lock().expect("eyedropper").as_ref().map(|(_, s)| s.clone());
    finish(shot.and_then(|s| pixel(&s, x, y)), cx);
}

pub fn cancel(cx: &mut App) {
    finish(None, cx);
}

#[cfg(windows)]
struct Dropper {
    image: Arc<gpui::RenderImage>,
    shot: Arc<Shot>,
    focus: FocusHandle,
    shown: bool,
}

#[cfg(windows)]
impl Render for Dropper {
    fn render(&mut self, window: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let shot = self.shot.clone();
        div()
            .id("eyedropper")
            .size_full()
            .track_focus(&self.focus)
            .cursor(gpui::CursorStyle::Crosshair)
            .child(gpui::img(gpui::ImageSource::Render(self.image.clone())).size_full())
            .on_mouse_down(MouseButton::Left, move |e: &gpui::MouseDownEvent, _, cx| {
                let (x, y) = (f32::from(e.position.x) * scale, f32::from(e.position.y) * scale);
                finish(pixel(&shot, x as u32, y as u32), cx);
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| cancel(cx))
            .on_key_down(|e: &gpui::KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    cancel(cx);
                }
            })
    }
}

pub fn start(scale: f32, cx: &mut App) -> bool {
    #[cfg(windows)]
    {
        if OPEN.lock().expect("eyedropper").is_some() {
            return true;
        }
        let Some((rect, shot)) = capture() else { return false };
        let buffer = image::RgbaImage::from_raw(shot.width, shot.height, shot.bgra.to_vec());
        let Some(buffer) = buffer else { return false };
        let image = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]));
        let at = |v: i32| px(v as f32 / scale);
        let bounds = gpui::Bounds::new(gpui::point(at(rect.left), at(rect.top)), gpui::size(at(rect.right - rect.left), at(rect.bottom - rect.top)));
        let shot = Arc::new(shot);
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: gpui::WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            ..Default::default()
        };
        let held = shot.clone();
        let opened = cx.open_window(options, move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|cx| {
                // It covers the screen, so switching away from it puts it away too.
                cx.observe_window_activation(window, |this: &mut Dropper, window, cx| {
                    if window.is_window_active() {
                        this.shown = true;
                    } else if this.shown {
                        cancel(cx);
                    }
                })
                .detach();
                Dropper { image, shot: held, focus, shown: false }
            })
        });
        match opened {
            Ok(handle) => {
                *OPEN.lock().expect("eyedropper") = Some((handle.into(), shot));
                true
            }
            Err(e) => {
                eprintln!("eyedrop  could not open: {e}");
                false
            }
        }
    }
    // macOS has its own, with the loupe and Esc: NSColorSampler. It calls back with nil on Esc.
    #[cfg(target_os = "macos")]
    {
        let _ = (scale, cx, capture);
        let handler = block2::RcBlock::new(|color: *mut objc2_app_kit::NSColor| {
            // SAFETY: the sampler hands over a live NSColor or nil, on the main thread.
            let Some(color) = (unsafe { color.as_ref() }) else { return };
            let Some(srgb) = color.colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace()) else { return };
            let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            *PICKED.lock().expect("eyedropper") = Some(format!("#{:02x}{:02x}{:02x}", byte(srgb.redComponent()), byte(srgb.greenComponent()), byte(srgb.blueComponent())));
            crate::wake();
        });
        // SAFETY: AppKit's own sampler, started on the main thread; it keeps itself until done.
        unsafe { objc2_app_kit::NSColorSampler::new().showSamplerWithSelectionHandler(&handler) };
        true
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (scale, cx, capture);
        false
    }
}
