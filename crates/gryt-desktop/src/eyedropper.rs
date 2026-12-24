use std::sync::{Arc, Mutex};

#[cfg(windows)]
use gpui::{div, prelude::*, px, FocusHandle, MouseButton, Pixels, Point, Window};
use gpui::{AnyWindowHandle, App};

struct Shot {
    bgra: Arc<Vec<u8>>,
    width: u32,
    height: u32,
}

static OPEN: Mutex<Vec<(AnyWindowHandle, Arc<Shot>)>> = Mutex::new(Vec::new());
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
        pub fn ShowCursor(show: i32) -> i32;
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
fn cursor_monitor() -> isize {
    const NEAREST: u32 = 2;
    let mut at = gdi::Point::default();
    // SAFETY: plain user32 calls with a stack point.
    unsafe {
        gdi::GetCursorPos(&mut at);
        gdi::MonitorFromPoint(at, NEAREST)
    }
}

#[cfg(windows)]
fn capture(monitor: isize) -> Option<Shot> {
    use gdi::*;
    const SRCCOPY_CAPTUREBLT: u32 = 0x00CC_0020 | 0x4000_0000;
    // SAFETY: plain GDI calls on handles made and released here; the buffer is sized for them.
    unsafe {
        let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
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
        Some(Shot { bgra: Arc::new(bgra), width: w as u32, height: h as u32 })
    }
}

fn rgb_at(shot: &Shot, x: i64, y: i64) -> Option<u32> {
    if x < 0 || y < 0 || x >= shot.width as i64 || y >= shot.height as i64 {
        return None;
    }
    let i = ((y as usize * shot.width as usize) + x as usize) * 4;
    let p = shot.bgra.get(i..i + 4)?;
    Some(u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0]))
}

fn pixel(shot: &Shot, x: u32, y: u32) -> Option<String> {
    rgb_at(shot, x.into(), y.into()).map(|c| format!("#{c:06x}"))
}

// The loupe stands in for the cursor, so the system one is hidden while it's up.
#[cfg(windows)]
fn show_cursor(show: bool) {
    // SAFETY: ShowCursor only moves a per-thread counter; every hide is paired with one show in finish.
    unsafe { gdi::ShowCursor(show as i32) };
}

fn finish(picked: Option<String>, cx: &mut App) {
    if let Some(hex) = picked {
        println!("eyedrop  {hex}");
        *PICKED.lock().expect("eyedropper") = Some(hex);
        crate::wake();
    }
    let open = std::mem::take(&mut *OPEN.lock().expect("eyedropper"));
    #[cfg(windows)]
    if !open.is_empty() {
        show_cursor(true);
    }
    for (handle, _) in open {
        // A click comes from one of these windows, which can't be updated again until its handler returns.
        cx.defer(move |cx| {
            if let Err(e) = handle.update(cx, |_, window, _| window.remove_window()) {
                eprintln!("eyedrop  could not close: {e}");
            }
        });
    }
    cx.refresh_windows();
}

pub fn pick_at(x: u32, y: u32, cx: &mut App) {
    let shot = OPEN.lock().expect("eyedropper").first().map(|(_, s)| s.clone());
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
    at: Option<Point<Pixels>>,
}

#[cfg(windows)]
const CELLS: i64 = 11;
#[cfg(windows)]
const CELL: f32 = 11.0;

#[cfg(windows)]
fn loupe(shot: &Shot, at: Point<Pixels>, scale: f32) -> impl IntoElement {
    let (cx, cy) = ((f32::from(at.x) * scale) as i64, (f32::from(at.y) * scale) as i64);
    let half = CELLS / 2;
    let side = CELLS as f32 * CELL;
    let empty = gpui::rgb(0x0b0910);
    let rows = (0..CELLS).map(|r| {
        div().flex().children((0..CELLS).map(move |c| {
            let colour = rgb_at(shot, cx + c - half, cy + r - half).map(gpui::rgb).unwrap_or(empty);
            div().size(px(CELL)).bg(colour).border_1().border_color(gpui::rgba(0x0000_0020))
        }))
    });
    let hex = rgb_at(shot, cx, cy).map(|c| format!("#{c:06X}")).unwrap_or_default();
    let centre = (half as f32 * CELL) - 1.0;
    let (left, top) = (f32::from(at.x) - side / 2.0, f32::from(at.y) - side / 2.0);
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(side))
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(
            div()
                .relative()
                .size(px(side + 4.0))
                .border_2()
                .border_color(gpui::rgb(0xffffff))
                .rounded_md()
                .shadow_lg()
                .overflow_hidden()
                .children(rows)
                .child(
                    div()
                        .absolute()
                        .left(px(centre))
                        .top(px(centre))
                        .size(px(CELL + 2.0))
                        .border_2()
                        .border_color(gpui::rgb(0xffffff))
                        .child(div().size_full().border_1().border_color(gpui::rgb(0x000000))),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .px_2()
                .py_1()
                .rounded_md()
                .bg(gpui::rgba(0x0b09_10e6))
                .text_xs()
                .text_color(gpui::rgb(0xffffff))
                .font_family(crate::theme::font_mono())
                .child(
                    div()
                        .size(px(10.0))
                        .rounded_sm()
                        .border_1()
                        .border_color(gpui::rgba(0xffff_ff80))
                        .bg(rgb_at(shot, cx, cy).map(gpui::rgb).unwrap_or(empty)),
                )
                .child(hex),
        )
}

#[cfg(windows)]
impl Render for Dropper {
    fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let shot = self.shot.clone();
        div()
            .id("eyedropper")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .cursor(gpui::CursorStyle::Crosshair)
            .child(gpui::img(gpui::ImageSource::Render(self.image.clone())).size_full())
            .children(self.at.map(|at| loupe(&self.shot, at, scale)))
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                this.at = Some(e.position);
                cx.notify();
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.at = None;
                    cx.notify();
                }
            }))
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

// Clicking another screen's overlay moves activation between two of ours; only a switch to anything else cancels.
#[cfg(windows)]
fn cancel_unless_ours_active(cx: &mut App) {
    let open = OPEN.lock().expect("eyedropper");
    if open.is_empty() || open.iter().any(|(h, _)| Some(*h) == cx.active_window()) {
        return;
    }
    drop(open);
    cancel(cx);
}

#[cfg(windows)]
fn open_on(display: &std::rc::Rc<dyn gpui::PlatformDisplay>, focus: bool, cx: &mut App) -> Option<(AnyWindowHandle, Arc<Shot>)> {
    let shot = Arc::new(capture(u64::from(display.id()) as isize)?);
    let buffer = image::RgbaImage::from_raw(shot.width, shot.height, shot.bgra.to_vec())?;
    let image = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]));
    let options = gpui::WindowOptions {
        // The display's own logical bounds, so each overlay sits at its monitor's scale.
        window_bounds: Some(gpui::WindowBounds::Windowed(display.bounds())),
        display_id: Some(display.id()),
        titlebar: None,
        kind: gpui::WindowKind::PopUp,
        focus,
        show: true,
        is_movable: false,
        ..Default::default()
    };
    let held = shot.clone();
    let opened = cx.open_window(options, move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.new(|cx| {
            cx.observe_window_activation(window, |_: &mut Dropper, window, cx| {
                if !window.is_window_active() {
                    cx.spawn(async move |_, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
                        let _ = cx.update(cancel_unless_ours_active);
                    })
                    .detach();
                }
            })
            .detach();
            Dropper { image, shot: held, focus, at: None }
        })
    });
    match opened {
        Ok(handle) => Some((handle.into(), shot)),
        Err(e) => {
            eprintln!("eyedrop  could not open: {e}");
            None
        }
    }
}

pub fn start(scale: f32, cx: &mut App) -> bool {
    #[cfg(windows)]
    {
        let _ = scale;
        if !OPEN.lock().expect("eyedropper").is_empty() {
            return true;
        }
        let here = cursor_monitor();
        let mut displays = cx.displays();
        // The one under the cursor opens last, so it ends up in front with the keyboard.
        displays.sort_by_key(|d| u64::from(d.id()) as isize == here);
        let mut opened = Vec::new();
        for display in &displays {
            let focus = u64::from(display.id()) as isize == here;
            if let Some(o) = open_on(display, focus, cx) {
                opened.push(o);
            }
        }
        if opened.is_empty() {
            return false;
        }
        show_cursor(false);
        *OPEN.lock().expect("eyedropper") = opened;
        true
    }
    // macOS has its own, with the loupe and Esc: NSColorSampler. It calls back with nil on Esc.
    #[cfg(target_os = "macos")]
    {
        let _ = (scale, cx);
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
        let _ = (scale, cx);
        false
    }
}
