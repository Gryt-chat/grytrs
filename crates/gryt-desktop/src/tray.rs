#[cfg(windows)]
use std::sync::atomic::AtomicIsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use gryt_core::tray::{self as rules, Command, Item, VoiceState};

#[cfg(windows)]
static WINDOW: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static TRAY: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<VoiceState>> = Mutex::new(None);
static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());
static SESSION_ENDING: AtomicBool = AtomicBool::new(false);

pub fn session_ending() -> bool {
    SESSION_ENDING.load(Ordering::Relaxed)
}

// From here a crash or a failed helper start would put a dialog up, and Windows waits on it before it restarts.
#[cfg(windows)]
fn session_ends() {
    if !SESSION_ENDING.swap(true, Ordering::Relaxed) {
        println!("tray     the Windows session is ending");
        // SAFETY: only changes this process's error mode, which its children inherit.
        unsafe { win::SetErrorMode(win::GetErrorMode() | win::SEM_FAILCRITICALERRORS | win::SEM_NOGPFAULTERRORBOX) };
    }
}

pub fn take() -> Vec<Command> {
    #[cfg(target_os = "macos")]
    if HIDE_ASKED.swap(false, Ordering::Relaxed) {
        println!("tray     hide {}", hide_window());
    }
    #[cfg(target_os = "macos")]
    mac::menu_asked(MENU_ASKED.swap(i64::MIN, Ordering::Relaxed));
    #[cfg(target_os = "macos")]
    if CLOSE_ASKED.swap(false, Ordering::Relaxed) {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            if let Some(window) = objc2_app_kit::NSApplication::sharedApplication(mtm).windows().iter().find(|w| w.canBecomeMainWindow()) {
                // On the next turn of the run loop: GPUI's close hook can't run while the app is borrowed.
                let _: () = unsafe { objc2::msg_send![&*window, performSelector: objc2::sel!(performClose:), withObject: std::ptr::null::<objc2::runtime::AnyObject>(), afterDelay: 0.0f64] };
            }
        }
    }
    std::mem::take(&mut *COMMANDS.lock().expect("tray"))
}

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

fn config_path() -> Option<std::path::PathBuf> {
    crate::local_store::config_base().map(|b| b.join("gryt-rs").join("gryt-config.json"))
}

fn config() -> Option<serde_json::Value> {
    config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok())
}

pub fn close_to_tray() -> bool {
    rules::close_to_tray(config().as_ref())
}

pub fn keep_on_close() -> bool {
    close_to_tray() || (cfg!(target_os = "macos") && state().in_voice)
}

pub fn config_bool(key: &str, default: bool) -> bool {
    config().and_then(|c| c.get(key).and_then(serde_json::Value::as_bool)).unwrap_or(default)
}

pub fn set_config(key: &str, on: bool) {
    let mut all = config().filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!({}));
    all[key] = serde_json::Value::Bool(on);
    if let (Some(path), Ok(text)) = (config_path(), serde_json::to_string_pretty(&all)) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, text);
    }
}

#[cfg(target_os = "linux")]
#[path = "tray_linux.rs"]
mod sni;

#[cfg(windows)]
pub(crate) mod win {
    use std::ffi::c_void;

    pub const WM_NULL: u32 = 0;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_RBUTTONUP: u32 = 0x0205;
    pub const WM_APP: u32 = 0x8000;
    pub const NIM_ADD: u32 = 0;
    pub const NIM_MODIFY: u32 = 1;
    pub const NIM_DELETE: u32 = 2;
    pub const NIF_MESSAGE: u32 = 1;
    pub const NIF_ICON: u32 = 2;
    pub const NIF_TIP: u32 = 4;
    pub const NIF_INFO: u32 = 0x10;
    pub const NIIF_USER: u32 = 4;
    pub const NIIF_NOSOUND: u32 = 0x10;
    pub const NIIF_LARGE_ICON: u32 = 0x20;
    pub const NIN_BALLOONUSERCLICK: u32 = 0x0405;
    pub const MF_STRING: u32 = 0;
    pub const MF_GRAYED: u32 = 1;
    pub const MF_CHECKED: u32 = 8;
    pub const MF_SEPARATOR: u32 = 0x800;
    pub const TPM_RIGHTBUTTON: u32 = 2;
    pub const TPM_RETURNCMD: u32 = 0x100;
    pub const SW_HIDE: i32 = 0;
    pub const SW_SHOW: i32 = 5;
    pub const SW_RESTORE: i32 = 9;
    pub const WS_POPUP: u32 = 0x8000_0000;

    #[repr(C)]
    #[derive(Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }
    #[repr(C)]
    pub struct Msg {
        pub hwnd: isize,
        pub message: u32,
        pub wparam: usize,
        pub lparam: isize,
        pub time: u32,
        pub pt: Point,
        pub private: u32,
    }
    #[repr(C)]
    pub struct WndClass {
        pub size: u32,
        pub style: u32,
        pub proc_: unsafe extern "system" fn(isize, u32, usize, isize) -> isize,
        pub cls_extra: i32,
        pub wnd_extra: i32,
        pub instance: isize,
        pub icon: isize,
        pub cursor: isize,
        pub background: isize,
        pub menu_name: *const u16,
        pub class_name: *const u16,
        pub icon_small: isize,
    }
    #[repr(C)]
    pub struct NotifyIconData {
        pub size: u32,
        pub hwnd: isize,
        pub id: u32,
        pub flags: u32,
        pub callback_message: u32,
        pub icon: isize,
        pub tip: [u16; 128],
        pub state: u32,
        pub state_mask: u32,
        pub info: [u16; 256],
        pub timeout_or_version: u32,
        pub info_title: [u16; 64],
        pub info_flags: u32,
        pub guid: [u32; 4],
        pub balloon_icon: isize,
    }
    #[repr(C)]
    pub struct IconInfo {
        pub is_icon: i32,
        pub hotspot_x: u32,
        pub hotspot_y: u32,
        pub mask: isize,
        pub color: isize,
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
        pub fn RegisterClassExW(class: *const WndClass) -> u16;
        pub fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, instance: isize, param: *mut c_void) -> isize;
        pub fn DefWindowProcW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        pub fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
        pub fn TranslateMessage(msg: *const Msg) -> i32;
        pub fn DispatchMessageW(msg: *const Msg) -> isize;
        pub fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        pub fn RegisterWindowMessageW(name: *const u16) -> u32;
        pub fn CreatePopupMenu() -> isize;
        pub fn AppendMenuW(menu: isize, flags: u32, id: usize, item: *const u16) -> i32;
        pub fn TrackPopupMenu(menu: isize, flags: u32, x: i32, y: i32, reserved: i32, hwnd: isize, rect: *const c_void) -> i32;
        pub fn DestroyMenu(menu: isize) -> i32;
        pub fn SetForegroundWindow(hwnd: isize) -> i32;
        pub fn GetForegroundWindow() -> isize;
        pub fn GetCursorPos(p: *mut Point) -> i32;
        pub fn CreateIconIndirect(info: *const IconInfo) -> isize;
        pub fn DestroyIcon(icon: isize) -> i32;
        pub fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        pub fn IsWindowVisible(hwnd: isize) -> i32;
        pub fn IsIconic(hwnd: isize) -> i32;
        pub fn GetWindow(hwnd: isize, cmd: u32) -> isize;
        pub fn EnumThreadWindows(thread: u32, f: unsafe extern "system" fn(isize, isize) -> i32, param: isize) -> i32;
    }
    pub const SEM_FAILCRITICALERRORS: u32 = 0x0001;
    pub const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetErrorMode() -> u32;
        pub fn SetErrorMode(mode: u32) -> u32;
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        pub fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconData) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        pub fn CreateDIBSection(dc: isize, info: *const BitmapInfoHeader, usage: u32, bits: *mut *mut c_void, section: isize, offset: u32) -> isize;
        pub fn CreateBitmap(w: i32, h: i32, planes: u32, bits: u32, data: *const c_void) -> isize;
        pub fn DeleteObject(object: isize) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetModuleHandleW(name: *const u16) -> isize;
        pub fn GetCurrentThreadId() -> u32;
    }

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

#[cfg(windows)]
const WM_QUERYENDSESSION: u32 = 0x0011;
#[cfg(windows)]
const WM_ENDSESSION: u32 = 0x0016;
#[cfg(windows)]
const WM_TRAY: u32 = win::WM_APP + 1;
#[cfg(windows)]
const WM_REFRESH: u32 = win::WM_APP + 2;
#[cfg(windows)]
const WM_BALLOON: u32 = win::WM_APP + 3;

#[cfg(windows)]
static BALLOON: Mutex<Option<(String, String)>> = Mutex::new(None);
#[cfg(windows)]
static BALLOON_CLICKED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub fn balloon(title: &str, body: &str) {
    *BALLOON.lock().expect("tray") = Some((title.to_string(), body.to_string()));
    #[cfg(windows)]
    {
        let tray = TRAY.load(Ordering::Relaxed);
        if tray != 0 {
            // SAFETY: posting to the tray's own window.
            unsafe { win::PostMessageW(tray, WM_BALLOON, 0, 0) };
        }
    }
}

#[cfg(windows)]
pub fn balloon_clicked() -> bool {
    BALLOON_CLICKED.swap(false, Ordering::Relaxed)
}

#[cfg(windows)]
pub fn main_window() -> isize {
    WINDOW.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub(crate) fn bring_window_forward() {
    let hwnd = WINDOW.load(Ordering::Relaxed);
    if hwnd != 0 {
        // SAFETY: the port's own window handle.
        unsafe {
            win::ShowWindow(hwnd, if win::IsIconic(hwnd) != 0 { win::SW_RESTORE } else { win::SW_SHOW });
            win::SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(windows)]
fn show_balloon(hwnd: isize) {
    use win::*;
    let Some((title, body)) = BALLOON.lock().expect("tray").take() else { return };
    let mut data = NotifyIconData {
        size: std::mem::size_of::<NotifyIconData>() as u32,
        hwnd,
        id: 1,
        flags: NIF_INFO,
        callback_message: 0,
        icon: 0,
        tip: [0; 128],
        state: 0,
        state_mask: 0,
        info: [0; 256],
        timeout_or_version: 0,
        info_title: [0; 64],
        info_flags: NIIF_USER | NIIF_LARGE_ICON | NIIF_NOSOUND,
        guid: [0; 4],
        balloon_icon: 0,
    };
    for (slot, unit) in data.info_title.iter_mut().take(63).zip(title.encode_utf16()) {
        *slot = unit;
    }
    for (slot, unit) in data.info.iter_mut().take(255).zip(body.encode_utf16()) {
        *slot = unit;
    }
    // SAFETY: a fully initialised NOTIFYICONDATAW for the icon this thread added.
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut data) } != 0;
    if !ok {
        eprintln!("tray     notification refused");
    }
}
#[cfg(windows)]
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn remember_window() {
    #[cfg(windows)]
    {
        use win::*;
        if WINDOW.load(Ordering::Relaxed) != 0 {
            return;
        }
        unsafe extern "system" fn first(hwnd: isize, _: isize) -> i32 {
            // SAFETY: checks on a window handle Windows just handed this callback.
            let top = unsafe { IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, 4) == 0 };
            if top {
                WINDOW.store(hwnd, Ordering::Relaxed);
                return 0;
            }
            1
        }
        // SAFETY: enumerates this thread's own windows with a callback that only reads them.
        unsafe { EnumThreadWindows(GetCurrentThreadId(), first, 0) };
        if WINDOW.load(Ordering::Relaxed) != 0 && crate::login_item::start_hidden() {
            println!("tray     start hidden {}", hide_window());
        }
    }
}

pub fn hide_window() -> bool {
    #[cfg(target_os = "macos")]
    if let (true, Some(mtm)) = (running(), objc2::MainThreadMarker::new()) {
        objc2_app_kit::NSApplication::sharedApplication(mtm).hide(None);
        VISIBLE.store(false, Ordering::Relaxed);
        return true;
    }
    #[cfg(windows)]
    {
        let hwnd = WINDOW.load(Ordering::Relaxed);
        if running() && hwnd != 0 {
            // SAFETY: the port's own window handle.
            unsafe { win::ShowWindow(hwnd, win::SW_HIDE) };
            return true;
        }
    }
    #[cfg(target_os = "linux")]
    if running() {
        sni::hide();
        return true;
    }
    false
}

#[cfg(target_os = "linux")]
pub fn apply(window: &mut gpui::Window) {
    sni::apply(window);
}

pub fn toggle_window() {
    #[cfg(target_os = "linux")]
    sni::toggle();
    #[cfg(target_os = "macos")]
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        if !app.isHidden() && app.isActive() {
            hide_window();
        } else {
            app.unhide(None);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            VISIBLE.store(true, Ordering::Relaxed);
        }
    }
    #[cfg(windows)]
    {
        use win::*;
        let hwnd = WINDOW.load(Ordering::Relaxed);
        if hwnd == 0 {
            return;
        }
        // SAFETY: the port's own window handle.
        unsafe {
            if IsWindowVisible(hwnd) != 0 && GetForegroundWindow() == hwnd && IsIconic(hwnd) == 0 {
                ShowWindow(hwnd, SW_HIDE);
            } else {
                ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(hwnd);
            }
        }
    }
}

fn window_visible() -> bool {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    return VISIBLE.load(Ordering::Relaxed);
    #[cfg(windows)]
    {
        let hwnd = WINDOW.load(Ordering::Relaxed);
        // SAFETY: the port's own window handle.
        return hwnd != 0 && unsafe { win::IsWindowVisible(hwnd) } != 0;
    }
    #[allow(unreachable_code)]
    false
}

pub fn show(state: VoiceState) {
    #[cfg(target_os = "macos")]
    mac::seen();
    let mut held = STATE.lock().expect("tray");
    if held.as_ref() == Some(&state) {
        return;
    }
    #[cfg(target_os = "macos")]
    mac::show(&state);
    *held = Some(state);
    drop(held);
    #[cfg(target_os = "linux")]
    sni::changed();
    #[cfg(windows)]
    {
        let tray = TRAY.load(Ordering::Relaxed);
        if tray != 0 {
            // SAFETY: posting to the tray's own window.
            unsafe { win::PostMessageW(tray, WM_REFRESH, 0, 0) };
        }
    }
}

fn state() -> VoiceState {
    STATE.lock().expect("tray").clone().unwrap_or_default()
}

#[cfg(any(windows, target_os = "linux"))]
static IDLE: Mutex<Option<std::sync::Arc<Vec<u8>>>> = Mutex::new(None);

// The app icon picked in Appearance stands in for the owl while not in a call; None puts the owl back.
pub fn set_idle(png: Option<std::sync::Arc<Vec<u8>>>) {
    *IDLE.lock().expect("tray idle") = png;
    #[cfg(target_os = "linux")]
    sni::changed();
    #[cfg(windows)]
    {
        let tray = TRAY.load(Ordering::Relaxed);
        if tray != 0 {
            // SAFETY: posting to the tray's own window.
            unsafe { win::PostMessageW(tray, WM_REFRESH, 0, 0) };
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn picture(name: &str) -> Option<image::RgbaImage> {
    let custom = (name == "tray-idle").then(|| IDLE.lock().expect("tray idle").clone()).flatten();
    match custom.and_then(|png| image::load_from_memory(&png).ok()) {
        Some(p) => Some(p.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8()),
        None => image::load_from_memory(png(name)).ok().map(|p| p.to_rgba8()),
    }
}

fn png(name: &str) -> &'static [u8] {
    match name {
        "tray-live" => include_bytes!("../assets/tray/tray-live@2x.png"),
        "tray-muted" => include_bytes!("../assets/tray/tray-muted@2x.png"),
        "tray-deafened" => include_bytes!("../assets/tray/tray-deafened@2x.png"),
        _ => include_bytes!("../assets/tray/tray-idle@2x.png"),
    }
}

#[cfg(windows)]
fn icon(name: &str) -> isize {
    use win::*;
    let Some(rgba) = picture(name) else { return 0 };
    let (w, h) = (rgba.width() as i32, rgba.height() as i32);
    let header = BitmapInfoHeader { size: 40, width: w, height: -h, planes: 1, bit_count: 32, ..Default::default() };
    // SAFETY: a DIB section sized and filled within bounds; CreateIconIndirect copies both bitmaps, so they're freed after.
    unsafe {
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(0, &header, 0, &mut bits, 0, 0);
        if color == 0 || bits.is_null() {
            return 0;
        }
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (o, p) in out.chunks_exact_mut(4).zip(rgba.pixels()) {
            o.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
        let mask_bytes = vec![0u8; (((w + 15) / 16) * 2 * h) as usize];
        let mask = CreateBitmap(w, h, 1, 1, mask_bytes.as_ptr().cast());
        let made = CreateIconIndirect(&IconInfo { is_icon: 1, hotspot_x: 0, hotspot_y: 0, mask, color });
        DeleteObject(mask);
        DeleteObject(color);
        made
    }
}

#[cfg(windows)]
fn notify(message: u32, hwnd: isize, state: &VoiceState, icon: isize) {
    use win::*;
    let mut data = NotifyIconData {
        size: std::mem::size_of::<NotifyIconData>() as u32,
        hwnd,
        id: 1,
        flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        callback_message: WM_TRAY,
        icon,
        tip: [0; 128],
        state: 0,
        state_mask: 0,
        info: [0; 256],
        timeout_or_version: 0,
        info_title: [0; 64],
        info_flags: 0,
        guid: [0; 4],
        balloon_icon: 0,
    };
    for (slot, unit) in data.tip.iter_mut().take(127).zip(rules::tooltip(state).encode_utf16()) {
        *slot = unit;
    }
    // SAFETY: a fully initialised NOTIFYICONDATAW for this thread's own window.
    let ok = unsafe { Shell_NotifyIconW(message, &mut data) } != 0;
    println!("tray     {} {} {:?} -> {}", ["add", "modify", "delete"][message as usize], rules::icon(state), rules::tooltip(state), if ok { "ok" } else { "refused" });
}

#[cfg(windows)]
static SHOWN_ICON: AtomicIsize = AtomicIsize::new(0);

#[cfg(windows)]
fn refresh(hwnd: isize, add: bool) {
    let now = state();
    let next = icon(rules::icon(&now));
    notify(if add { win::NIM_ADD } else { win::NIM_MODIFY }, hwnd, &now, next);
    let old = SHOWN_ICON.swap(next, Ordering::Relaxed);
    if old != 0 {
        // SAFETY: the icon this module made for the previous state, no longer shown.
        unsafe { win::DestroyIcon(old) };
    }
}

#[cfg(windows)]
fn popup_menu(hwnd: isize) {
    use win::*;
    let items = rules::menu(&state(), window_visible());
    // SAFETY: a menu made, shown and destroyed here, owned by the tray's own window.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        for (i, item) in items.iter().enumerate() {
            match item {
                Item::Action { label, checked, .. } => {
                    let flags = MF_STRING | if *checked == Some(true) { MF_CHECKED } else { 0 };
                    AppendMenuW(menu, flags, i + 1, wide(label).as_ptr());
                }
                Item::Label(text) => {
                    AppendMenuW(menu, MF_STRING | MF_GRAYED, i + 1, wide(text).as_ptr());
                }
                Item::Separator => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
            }
        }
        let mut at = Point::default();
        GetCursorPos(&mut at);
        // The menu only closes on a click elsewhere if its owner is in front first.
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, std::ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        id
    };
    let command = (picked as usize).checked_sub(1).and_then(|i| items.get(i)).and_then(|item| match item {
        Item::Action { command, .. } => Some(*command),
        _ => None,
    });
    run(command);
}

pub fn verb(word: &str) {
    match word {
        #[cfg(target_os = "macos")]
        "hide" => {
            HIDE_ASKED.store(true, Ordering::Relaxed);
            crate::wake();
        }
        #[cfg(target_os = "macos")]
        "close" => {
            CLOSE_ASKED.store(true, Ordering::Relaxed);
            crate::wake();
        }
        #[cfg(target_os = "macos")]
        w if w.starts_with("menu") => {
            MENU_ASKED.store(w[4..].trim().parse().unwrap_or(-1), Ordering::Relaxed);
            crate::wake();
        }
        #[cfg(not(target_os = "macos"))]
        "hide" => println!("tray     hide {}", hide_window()),
        "visible" => println!("tray     visible {}", window_visible()),
        "toggle" => run(Some(Command::ToggleWindow)),
        "mute" => run(Some(Command::ToggleMute)),
        "deafen" => run(Some(Command::ToggleDeafen)),
        "quit" => run(Some(Command::Quit)),
        _ => {}
    }
}

fn run(command: Option<Command>) {
    match command {
        // AppKit wants the main thread, so on macOS it's queued like the rest.
        Some(Command::ToggleWindow) if cfg!(windows) => toggle_window(),
        Some(c) => {
            println!("tray     {c:?}");
            COMMANDS.lock().expect("tray").push(c);
            crate::wake();
        }
        None => {}
    }
}

#[cfg(windows)]
unsafe extern "system" fn window_proc(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        WM_TRAY => match lparam as u32 & 0xffff {
            win::WM_LBUTTONUP => toggle_window(),
            win::WM_RBUTTONUP => popup_menu(hwnd),
            win::NIN_BALLOONUSERCLICK => {
                BALLOON_CLICKED.store(true, Ordering::Relaxed);
                bring_window_forward();
                crate::wake();
            }
            _ => {}
        },
        WM_QUERYENDSESSION => {
            session_ends();
            return 1;
        }
        WM_ENDSESSION if wparam != 0 => session_ends(),
        WM_REFRESH => refresh(hwnd, false),
        WM_BALLOON => show_balloon(hwnd),
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => refresh(hwnd, true),
        // SAFETY: everything else goes to Windows' own handling for this window.
        _ => return unsafe { win::DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

pub fn start() {
    #[cfg(target_os = "linux")]
    sni::start();
    #[cfg(windows)]
    std::thread::spawn(|| {
        use win::*;
        let class = wide("GrytTray");
        // SAFETY: registering and making a window this thread owns, then running its loop.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let wc = WndClass {
                size: std::mem::size_of::<WndClass>() as u32,
                style: 0,
                proc_: window_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: 0,
                cursor: 0,
                background: 0,
                menu_name: std::ptr::null(),
                class_name: class.as_ptr(),
                icon_small: 0,
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Gryt tray").as_ptr(), WS_POPUP, 0, 0, 0, 0, 0, 0, instance, std::ptr::null_mut());
            if hwnd == 0 {
                eprintln!("tray     could not make its window");
                return;
            }
            TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
            TRAY.store(hwnd, Ordering::Relaxed);
            refresh(hwnd, true);
            RUNNING.store(true, Ordering::Relaxed);
            println!("tray     up");
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

pub fn stop() {
    #[cfg(windows)]
    {
        let hwnd = TRAY.swap(0, Ordering::Relaxed);
        if hwnd != 0 {
            notify(win::NIM_DELETE, hwnd, &state(), 0);
        }
    }
}

#[cfg(target_os = "macos")]
static HIDE_ASKED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static CLOSE_ASKED: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "macos")]
static MENU_ASKED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);
#[cfg(any(target_os = "macos", target_os = "linux"))]
static VISIBLE: AtomicBool = AtomicBool::new(true);

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::OnceCell;

    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, sel, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
    use objc2_foundation::{NSData, NSSize, NSString};

    use super::{rules, Command, Item, Ordering, VoiceState};

    const COMMANDS: [Command; 4] = [Command::ToggleWindow, Command::ToggleMute, Command::ToggleDeafen, Command::Quit];

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "GrytTrayTarget"]
        #[ivars = ()]
        struct Target;

        unsafe impl NSObjectProtocol for Target {}

        unsafe impl NSMenuDelegate for Target {
            #[unsafe(method(menuNeedsUpdate:))]
            fn menu_needs_update(&self, menu: &NSMenu) {
                fill(menu, self);
            }
        }

        impl Target {
            #[unsafe(method(pick:))]
            fn pick(&self, item: &NSMenuItem) {
                super::run(COMMANDS.get(item.tag() as usize).copied());
            }
        }
    );

    thread_local! {
        static ITEM: OnceCell<(Retained<NSStatusItem>, Retained<NSMenu>, Retained<Target>)> = const { OnceCell::new() };
    }

    fn fill(menu: &NSMenu, target: &Target) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        menu.removeAllItems();
        for item in rules::menu(&super::state(), super::window_visible()) {
            let made = match item {
                Item::Separator => NSMenuItem::separatorItem(mtm),
                Item::Label(label) => {
                    let made = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &NSString::from_str(&label), None, &NSString::new()) };
                    made.setEnabled(false);
                    made
                }
                Item::Action { label, command, checked } => {
                    let made = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &NSString::from_str(&label), Some(sel!(pick:)), &NSString::new()) };
                    // SAFETY: the target outlives the menu; both live in ITEM for the process.
                    unsafe { made.setTarget(Some(target)) };
                    made.setTag(COMMANDS.iter().position(|c| *c == command).unwrap_or(0) as isize);
                    if let Some(on) = checked {
                        made.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
                    }
                    made
                }
            };
            menu.addItem(&made);
        }
    }

    pub fn show(state: &VoiceState) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        ITEM.with(|cell| {
            let (item, _, _) = cell.get_or_init(|| {
                let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
                let target: Retained<Target> = unsafe { msg_send![super(mtm.alloc::<Target>().set_ivars(())), init] };
                let menu = NSMenu::new(mtm);
                menu.setAutoenablesItems(false);
                menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
                item.setMenu(Some(&menu));
                if let Some(button) = item.button(mtm) {
                    let png = NSData::with_bytes(include_bytes!("../assets/tray/trayTemplate@2x.png"));
                    if let Some(image) = NSImage::initWithData(mtm.alloc(), &png) {
                        image.setSize(NSSize::new(17.5, 16.0));
                        image.setTemplate(true);
                        button.setImage(Some(&image));
                    }
                }
                super::RUNNING.store(true, Ordering::Relaxed);
                println!("tray     up");
                (item, menu, target)
            });
            if let Some(button) = item.button(mtm) {
                button.setToolTip(Some(&NSString::from_str(&rules::tooltip(state))));
            }
        });
    }

    pub fn menu_asked(asked: i64) {
        if asked == i64::MIN {
            return;
        }
        ITEM.with(|cell| {
            let Some((_, menu, target)) = cell.get() else { return };
            fill(menu, target);
            if asked >= 0 {
                menu.performActionForItemAtIndex(asked as isize);
                return;
            }
            for item in menu.itemArray().iter() {
                let mark = if item.isSeparatorItem() { "---".into() } else { format!("{} on={} enabled={}", item.title(), item.state() == NSControlStateValueOn, item.isEnabled()) };
                println!("tray     menu {mark}");
            }
        });
    }

    pub fn seen() {
        if let Some(mtm) = MainThreadMarker::new() {
            super::VISIBLE.store(!objc2_app_kit::NSApplication::sharedApplication(mtm).isHidden(), Ordering::Relaxed);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn notify_icon_data_is_the_size_windows_expects() {
        assert_eq!(std::mem::size_of::<super::win::NotifyIconData>(), 976);
    }
}
