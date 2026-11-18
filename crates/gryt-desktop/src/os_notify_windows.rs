//! Windows' badge and notifications. Electron's `setBadgeCount` does nothing on Windows, so Gryt only flashes
//! the taskbar there; this flashes it too and puts the count over the taskbar button as well.

use std::sync::Mutex;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, HICON,
    ICONINFO,
};
use windows::core::{HSTRING, Result};

/// Where a click on the last notification goes. The tray only says that one was clicked.
static LAST: Mutex<Option<(String, String)>> = Mutex::new(None);

thread_local! {
    static TASKBAR: std::cell::OnceCell<Option<ITaskbarList3>> = const { std::cell::OnceCell::new() };
}

pub fn badge(count: u32) {
    let hwnd = HWND(crate::tray::main_window() as *mut _);
    if hwnd.0.is_null() {
        return;
    }
    // `flashFrame(count > 0)`: until the window is next in front, as Electron's flash lasts.
    let flags = if count > 0 { FLASHW_TRAY | FLASHW_TIMERNOFG } else { FLASHW_STOP };
    let flash = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: flags, uCount: 0, dwTimeout: 0 };
    unsafe {
        let _ = FlashWindowEx(&flash);
    }
    if let Err(e) = overlay(hwnd, count) {
        eprintln!("badge    {e}");
    }
}

pub fn show(note: &super::Note) {
    *LAST.lock().unwrap() = note.to.clone();
    crate::tray::balloon(&note.title, &note.body);
}

pub fn clicked() -> Option<(String, String)> {
    crate::tray::balloon_clicked().then(|| LAST.lock().unwrap().take()).flatten()
}

fn overlay(hwnd: HWND, count: u32) -> Result<()> {
    let taskbar = TASKBAR.with(|t| {
        t.get_or_init(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            Some(list)
        })
        .clone()
    });
    let Some(taskbar) = taskbar else { return Ok(()) };
    if count == 0 {
        return unsafe { taskbar.SetOverlayIcon(hwnd, HICON::default(), &HSTRING::new()) };
    }
    let label = if count > 9 { "9+".to_string() } else { count.to_string() };
    let icon = badge_icon(&label)?;
    let shown = unsafe { taskbar.SetOverlayIcon(hwnd, icon, &HSTRING::from(format!("{count} unread"))) };
    unsafe {
        let _ = DestroyIcon(icon);
    }
    shown
}

const SIZE: usize = 32;
/// `--gryt-danger-9`, the badge red.
const RED: [u8; 3] = [0xe5, 0x48, 0x4d];

/// 5x7 digits and a plus, a row per byte, the top five bits used.
fn glyph(c: char) -> [u8; 7] {
    match c {
        '0' => [0x70, 0x88, 0x98, 0xa8, 0xc8, 0x88, 0x70],
        '1' => [0x20, 0x60, 0x20, 0x20, 0x20, 0x20, 0x70],
        '2' => [0x70, 0x88, 0x08, 0x10, 0x20, 0x40, 0xf8],
        '3' => [0xf8, 0x10, 0x20, 0x10, 0x08, 0x88, 0x70],
        '4' => [0x10, 0x30, 0x50, 0x90, 0xf8, 0x10, 0x10],
        '5' => [0xf8, 0x80, 0xf0, 0x08, 0x08, 0x88, 0x70],
        '6' => [0x30, 0x40, 0x80, 0xf0, 0x88, 0x88, 0x70],
        '7' => [0xf8, 0x08, 0x10, 0x20, 0x40, 0x40, 0x40],
        '8' => [0x70, 0x88, 0x88, 0x70, 0x88, 0x88, 0x70],
        '9' => [0x70, 0x88, 0x88, 0x78, 0x08, 0x10, 0x60],
        '+' => [0x00, 0x20, 0x20, 0xf8, 0x20, 0x20, 0x00],
        _ => [0; 7],
    }
}

/// A red disc with the count in white, as BGRA with alpha, premultiplied.
fn pixels(label: &str) -> Vec<u8> {
    let mut px = vec![0u8; SIZE * SIZE * 4];
    let centre = SIZE as f32 / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = ((x as f32 + 0.5 - centre).powi(2) + (y as f32 + 0.5 - centre).powi(2)).sqrt();
            let a = (centre - d).clamp(0.0, 1.0);
            let i = (y * SIZE + x) * 4;
            px[i] = (RED[2] as f32 * a) as u8;
            px[i + 1] = (RED[1] as f32 * a) as u8;
            px[i + 2] = (RED[0] as f32 * a) as u8;
            px[i + 3] = (255.0 * a) as u8;
        }
    }
    let scale = if label.len() > 1 { 2 } else { 3 };
    let width = label.len() * 6 * scale - scale;
    let (left, top) = ((SIZE - width) / 2, (SIZE - 7 * scale) / 2);
    for (n, c) in label.chars().enumerate() {
        for (row, bits) in glyph(c).iter().enumerate() {
            for col in 0..5 {
                if bits & (0x80 >> col) == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        let (x, y) = (left + (n * 6 + col) * scale + dx, top + row * scale + dy);
                        let i = (y * SIZE + x) * 4;
                        px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    px
}

fn badge_icon(label: &str) -> Result<HICON> {
    let px = pixels(label);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            biHeight: -(SIZE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let color: HBITMAP = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
        let mask = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, Some(vec![0u8; SIZE * SIZE / 8].as_ptr() as *const _));
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_badge_is_a_red_disc_with_white_digits() {
        let px = super::pixels("3");
        let at = |x: usize, y: usize| &px[(y * super::SIZE + x) * 4..(y * super::SIZE + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "outside the disc is clear");
        assert_eq!(at(16, 3), [0x4d, 0x48, 0xe5, 255], "the disc is the badge red");
        assert!(px.chunks(4).any(|p| p == [255, 255, 255, 255]), "the digit is drawn");
    }
}
