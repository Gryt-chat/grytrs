use std::sync::{Arc, Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, Window};

use crate::theme::rgb;
use crate::ui::Release;
use crate::{theme as t, Client};

const KEY: &str = "appIcon";

pub struct Icon {
    pub id: &'static str,
    pub label: &'static str,
    png: &'static [u8],
}

macro_rules! icon {
    ($id:literal, $label:literal) => {
        Icon { id: $id, label: $label, png: include_bytes!(concat!("../assets/app-icons/", $id, ".png")) }
    };
}

pub static ICONS: &[Icon] = &[
    Icon { id: "default", label: "Gryt", png: include_bytes!("../assets/icon-macos.png") },
    icon!("glass", "Glass"),
    icon!("night", "Night"),
    icon!("light", "Light"),
    icon!("gradient", "Gradient"),
    icon!("inverse", "Inverse"),
    icon!("sunset", "Sunset"),
];

static CHOSEN: Mutex<Option<String>> = Mutex::new(None);

pub fn chosen() -> String {
    let mut c = CHOSEN.lock().expect("app icon");
    c.get_or_insert_with(|| {
        let id = crate::user_store_file::read().get(KEY, "default".into()).as_str().unwrap_or("default").to_string();
        if ICONS.iter().any(|i| i.id == id) { id } else { "default".into() }
    })
    .clone()
}

fn preview(icon: &Icon) -> Arc<gpui::Image> {
    static CACHE: OnceLock<Vec<Arc<gpui::Image>>> = OnceLock::new();
    let all = CACHE.get_or_init(|| ICONS.iter().map(|i| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, i.png.to_vec()))).collect());
    all[ICONS.iter().position(|i| i.id == icon.id).unwrap_or(0)].clone()
}

pub fn choose(id: &str, window: &Window) {
    *CHOSEN.lock().expect("app icon") = Some(id.to_string());
    crate::user_store_file::set(KEY, id.into());
    apply(window);
}

pub fn apply(window: &Window) {
    let id = chosen();
    let png = (id != "default").then(|| ICONS.iter().find(|i| i.id == id).map(|i| i.png)).flatten();
    platform::set(window, png);
}

pub fn supported() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

#[cfg(windows)]
mod platform {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, SendMessageW, HICON, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR, WM_SETICON};
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // None hands the window back to the exe's own icon.
    pub fn set(window: &gpui::Window, png: Option<&[u8]>) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        for (which, size) in [(ICON_BIG, 256), (ICON_SMALL, 32)] {
            // SAFETY: the bytes are a whole PNG, which Windows accepts as icon resource data since Vista.
            let icon = png.and_then(|png| unsafe { CreateIconFromResourceEx(png, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }.ok());
            // SAFETY: this window's own handle; the old icon is one this function made, or null.
            let old = unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.map_or(0, |i| i.0 as isize)))) };
            if old.0 != 0 {
                // SAFETY: only this function sets WM_SETICON, so a non-null old icon is ours to free.
                let _ = unsafe { DestroyIcon(HICON(old.0 as *mut _)) };
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    // Sets the Dock icon; None hands it back to the bundle's.
    pub fn set(_window: &gpui::Window, png: Option<&[u8]>) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let image = png.and_then(|png| NSImage::initWithData(mtm.alloc(), &NSData::with_bytes(png)));
        // SAFETY: AppKit documents nil as "use the bundle's icon".
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image.as_deref()) };
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn set(_window: &gpui::Window, _png: Option<&[u8]>) {}
}

pub fn section(cx: &mut Context<Client>) -> Option<AnyElement> {
    if !supported() {
        return None;
    }
    let current = chosen();
    let tiles = ICONS.iter().map(|icon| {
        let on = icon.id == current;
        let id = icon.id;
        div()
            .id(gpui::SharedString::from(format!("app-icon-{id}")))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .p_1p5()
            .rounded(px(18.0))
            .border_2()
            .border_color(gpui::transparent_black())
            .when(on, |d| d.border_color(rgb(t::ACCENT_9)).bg(rgb(t::SURFACE_RAISED)))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
            .child(gpui::img(preview(icon)).size(px(72.0)).object_fit(gpui::ObjectFit::Contain))
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(if on { t::TEXT } else { t::MUTED })).child(icon.label))
            .on_release(cx.listener(move |_, _, window, cx| {
                choose(id, window);
                cx.notify();
            }))
    });
    Some(
        crate::user_settings::anchored("App icon", div().flex().flex_col().gap_2())
            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child("App icon"))
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child("Shown on the taskbar and the window."))
            .child(div().flex().flex_wrap().gap_2().children(tiles))
            .into_any_element(),
    )
}
