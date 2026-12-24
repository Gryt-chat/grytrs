use std::sync::Mutex;

#[cfg(windows)]
use gpui::{div, prelude::*, px, Window};
use gpui::{AnyWindowHandle, App};

static OPEN: Mutex<Option<AnyWindowHandle>> = Mutex::new(None);
static PICKED: Mutex<Option<String>> = Mutex::new(None);
// The window the picker was opened from, brought back to the front after a pick.
static ORIGIN: Mutex<Option<AnyWindowHandle>> = Mutex::new(None);

pub fn take() -> Option<String> {
    PICKED.lock().expect("eyedropper").take()
}

#[cfg(windows)]
mod win {
    pub use crate::tray::win::{GetCursorPos, GetMessageW, GetModuleHandleW, Msg, Point};
    #[repr(C)]
    pub struct KeyboardHook {
        pub vk: u32,
        pub scan: u32,
        pub flags: u32,
        pub time: u32,
        pub extra: usize,
    }
    #[repr(C)]
    pub struct MouseHook {
        pub x: i32,
        pub y: i32,
        pub mouse_data: u32,
        pub flags: u32,
        pub time: u32,
        pub extra: usize,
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
        pub fn SetWindowsHookExW(id: i32, f: unsafe extern "system" fn(i32, usize, isize) -> isize, instance: isize, thread: u32) -> isize;
        pub fn UnhookWindowsHookEx(hook: isize) -> i32;
        pub fn CallNextHookEx(hook: isize, code: i32, wparam: usize, lparam: isize) -> isize;
        pub fn PostThreadMessageW(thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        pub fn GetDC(window: isize) -> isize;
        pub fn ReleaseDC(window: isize, dc: isize) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetCurrentThreadId() -> u32;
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
const CELLS: i32 = 11;
#[cfg(windows)]
const CELL: f32 = 11.0;

// A square of the live screen around (x, y) in physical pixels, row by row as 0xRRGGBB.
#[cfg(windows)]
fn sample(x: i32, y: i32, n: i32) -> Option<Vec<u32>> {
    use win::*;
    const SRCCOPY: u32 = 0x00CC_0020;
    // SAFETY: plain GDI calls on handles made and released here; the buffer is sized for them.
    unsafe {
        let screen = GetDC(0);
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, n, n);
        let before = SelectObject(memory, bitmap);
        let copied = BitBlt(memory, 0, 0, n, n, screen, x - n / 2, y - n / 2, SRCCOPY) != 0;
        let mut header = BitmapInfoHeader { size: 40, width: n, height: -n, planes: 1, bit_count: 32, ..Default::default() };
        let mut bgra = vec![0u8; (n * n * 4) as usize];
        SelectObject(memory, before);
        let read = copied && GetDIBits(memory, bitmap, 0, n as u32, bgra.as_mut_ptr(), &mut header, 0) == n;
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(0, screen);
        read.then(|| bgra.chunks_exact(4).map(|p| u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0])).collect())
    }
}

#[cfg(windows)]
fn hex_at(x: i32, y: i32) -> Option<String> {
    sample(x, y, 1).and_then(|s| s.first().map(|c| format!("#{c:06x}")))
}

#[cfg(windows)]
enum Outcome {
    Pick(i32, i32),
    Cancel,
}

#[cfg(windows)]
static OUTCOME: Mutex<Option<Outcome>> = Mutex::new(None);
#[cfg(windows)]
static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// While it's up, the hooks take the left click, right click and Esc for themselves and let everything else through.
#[cfg(windows)]
unsafe extern "system" fn mouse(code: i32, wparam: usize, lparam: isize) -> isize {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL, lparam is an MSLLHOOKSTRUCT for the length of this call.
        let m = unsafe { &*(lparam as *const win::MouseHook) };
        match wparam {
            0x201 => {
                *OUTCOME.lock().expect("eyedropper") = Some(Outcome::Pick(m.x, m.y));
                return 1;
            }
            0x204 => {
                *OUTCOME.lock().expect("eyedropper") = Some(Outcome::Cancel);
                return 1;
            }
            0x202 | 0x205 => return 1,
            _ => {}
        }
    }
    // SAFETY: everything else is handed on.
    unsafe { win::CallNextHookEx(0, code, wparam, lparam) }
}

#[cfg(windows)]
unsafe extern "system" fn keyboard(code: i32, wparam: usize, lparam: isize) -> isize {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam is a KBDLLHOOKSTRUCT for the length of this call.
        let k = unsafe { &*(lparam as *const win::KeyboardHook) };
        if k.vk == 0x1b {
            if matches!(wparam, 0x100 | 0x104) {
                *OUTCOME.lock().expect("eyedropper") = Some(Outcome::Cancel);
            }
            return 1;
        }
    }
    // SAFETY: everything else is handed on.
    unsafe { win::CallNextHookEx(0, code, wparam, lparam) }
}

#[cfg(windows)]
fn hook() -> bool {
    use win::*;
    let (ready, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: hooks for this thread's own loop, removed on the same thread when the loop ends.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let keys = SetWindowsHookExW(13, keyboard, instance, 0);
            let buttons = SetWindowsHookExW(14, mouse, instance, 0);
            HOOK_THREAD.store(GetCurrentThreadId(), std::sync::atomic::Ordering::Relaxed);
            let _ = ready.send(keys != 0 && buttons != 0);
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {}
            UnhookWindowsHookEx(keys);
            UnhookWindowsHookEx(buttons);
        }
    });
    let ok = wait.recv_timeout(std::time::Duration::from_secs(2)) == Ok(true);
    if !ok {
        eprintln!("eyedrop  the mouse and key hooks were refused");
    }
    ok
}

#[cfg(windows)]
fn unhook() {
    const WM_QUIT: u32 = 0x12;
    let thread = HOOK_THREAD.swap(0, std::sync::atomic::Ordering::Relaxed);
    if thread != 0 {
        // SAFETY: posts a quit to the hook thread's own message loop.
        unsafe { win::PostThreadMessageW(thread, WM_QUIT, 0, 0) };
    }
}

fn finish(picked: Option<String>, cx: &mut App) {
    let origin = ORIGIN.lock().expect("eyedropper").take();
    if let Some(hex) = picked {
        println!("eyedrop  {hex}");
        *PICKED.lock().expect("eyedropper") = Some(hex);
        crate::wake();
        if let Some(origin) = origin {
            cx.defer(move |cx| {
                let _ = origin.update(cx, |_, window, _| window.activate_window());
            });
        }
    }
    #[cfg(windows)]
    {
        unhook();
        OUTCOME.lock().expect("eyedropper").take();
    }
    if let Some(handle) = OPEN.lock().expect("eyedropper").take() {
        cx.defer(move |cx| {
            if let Err(e) = handle.update(cx, |_, window, _| window.remove_window()) {
                eprintln!("eyedrop  could not close: {e}");
            }
        });
    }
    cx.refresh_windows();
}

pub fn pick_at(x: u32, y: u32, cx: &mut App) {
    #[cfg(windows)]
    finish(hex_at(x as i32, y as i32), cx);
    #[cfg(not(windows))]
    {
        let _ = (x, y);
        finish(None, cx);
    }
}

pub fn cancel(cx: &mut App) {
    finish(None, cx);
}

#[cfg(windows)]
struct Loupe {
    cells: Vec<u32>,
}

#[cfg(windows)]
impl Render for Loupe {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let half = CELLS / 2;
        let centre_colour = self.cells.get((half * CELLS + half) as usize).copied().unwrap_or(0);
        let rows = self.cells.chunks(CELLS as usize).map(|row| {
            div().flex().children(row.iter().map(|c| div().size(px(CELL)).bg(gpui::rgb(*c)).border_1().border_color(gpui::rgba(0x0000_0020))))
        });
        let centre = half as f32 * CELL - 1.0;
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .relative()
                    .size(px(CELLS as f32 * CELL + 4.0))
                    .border_2()
                    .border_color(gpui::rgb(0xffffff))
                    .rounded_md()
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
                    .child(div().size(px(10.0)).rounded_sm().border_1().border_color(gpui::rgba(0xffff_ff80)).bg(gpui::rgb(centre_colour)))
                    .child(format!("#{centre_colour:06X}")),
            )
    }
}

#[cfg(windows)]
const LOUPE_W: f32 = CELLS as f32 * CELL + 4.0;
#[cfg(windows)]
const LOUPE_H: f32 = LOUPE_W + 32.0;

// Beside the cursor, never under it, so the loupe stays out of what it samples. Flips at the edge of the virtual screen.
#[cfg(windows)]
fn follow(hwnd: isize, at: &win::Point, scale: f32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SetWindowPos, HWND_TOPMOST, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOSIZE};
    let gap = (20.0 * scale) as i32;
    let (w, h) = ((LOUPE_W * scale) as i32, (LOUPE_H * scale) as i32);
    // SAFETY: reads screen metrics and moves this loupe's own window without activating it.
    unsafe {
        let (left, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (right, bottom) = (left + GetSystemMetrics(SM_CXVIRTUALSCREEN), top + GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let x = if at.x + gap + w > right { at.x - gap - w } else { at.x + gap };
        let y = if at.y + gap + h > bottom { at.y - gap - h } else { at.y + gap };
        let _ = SetWindowPos(HWND(hwnd as *mut _), Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

#[cfg(windows)]
fn cursor() -> win::Point {
    let mut at = win::Point::default();
    // SAFETY: fills a stack point.
    unsafe { win::GetCursorPos(&mut at) };
    at
}

pub fn start(scale: f32, cx: &mut App) -> bool {
    #[cfg(windows)]
    {
        use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if OPEN.lock().expect("eyedropper").is_some() {
            return true;
        }
        *ORIGIN.lock().expect("eyedropper") = cx.active_window();
        let at = cursor();
        let cells = sample(at.x, at.y, CELLS).unwrap_or_else(|| vec![0; (CELLS * CELLS) as usize]);
        let origin = gpui::point(px(at.x as f32 / scale + 20.0), px(at.y as f32 / scale + 20.0));
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(origin, gpui::size(px(LOUPE_W), px(LOUPE_H))))),
            titlebar: None,
            kind: gpui::WindowKind::PopUp,
            focus: false,
            show: true,
            is_movable: false,
            is_resizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let mut hwnd = 0isize;
        let opened = cx.open_window(options, |window, cx| {
            if let Ok(handle) = HasWindowHandle::window_handle(window) {
                if let RawWindowHandle::Win32(h) = handle.as_raw() {
                    hwnd = h.hwnd.get();
                }
            }
            cx.new(|_| Loupe { cells })
        });
        let handle = match opened {
            Ok(handle) => handle,
            Err(e) => {
                eprintln!("eyedrop  could not open: {e}");
                return false;
            }
        };
        *OPEN.lock().expect("eyedropper") = Some(handle.into());
        OUTCOME.lock().expect("eyedropper").take();
        if !hook() {
            finish(None, cx);
            return false;
        }
        cx.spawn(async move |cx| {
            let mut last = (i32::MIN, i32::MIN);
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(4)).await;
                if OPEN.lock().expect("eyedropper").is_none() {
                    break;
                }
                let outcome = OUTCOME.lock().expect("eyedropper").take();
                if let Some(outcome) = outcome {
                    let picked = match outcome {
                        Outcome::Pick(x, y) => hex_at(x, y),
                        Outcome::Cancel => None,
                    };
                    let _ = cx.update(|cx| finish(picked, cx));
                    break;
                }
                let at = cursor();
                let scale = handle.update(cx, |_, window, _| window.scale_factor()).unwrap_or(1.0);
                if (at.x, at.y) != last {
                    follow(hwnd, &at, scale);
                    last = (at.x, at.y);
                }
                if let Some(cells) = sample(at.x, at.y, CELLS) {
                    let _ = handle.update(cx, |loupe, _, cx| {
                        if loupe.cells != cells {
                            loupe.cells = cells;
                            cx.notify();
                        }
                    });
                }
            }
        })
        .detach();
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
