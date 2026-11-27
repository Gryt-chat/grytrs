//! Hotkeys that work while the port is in the background, as uiohook does for Gryt: a
//! low-level keyboard and mouse hook on Windows, a CGEventTap on macOS, on a thread of
//! its own. It only watches, and passes every event on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use gryt_core::hotkey_match::{Input, Matcher, Mods};

static MATCHER: Mutex<Option<Matcher>> = Mutex::new(None);
static FIRED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static RELEASED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// A mouse button pressed while an action was listening for its combo, as `buildMouseCombo`.
static CAUGHT: Mutex<Option<String>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

/// `registerHotkeys`, by action index.
pub fn set_bindings(combos: &[String]) {
    *MATCHER.lock().expect("hotkeys") = Some(Matcher::new(combos));
    // `hotkeys-set`: macOS asks for the permission once a hotkey is set, and the tap starts once it's granted.
    #[cfg(target_os = "macos")]
    if !running() && combos.iter().any(|c| !c.is_empty()) {
        mac::trusted(true);
        start();
    }
}

/// The actions pressed since last asked.
pub fn take() -> Vec<usize> {
    std::mem::take(&mut *FIRED.lock().expect("hotkeys"))
}

/// The actions let go of since last asked, which only push to talk acts on.
pub fn take_released() -> Vec<usize> {
    std::mem::take(&mut *RELEASED.lock().expect("hotkeys"))
}

pub fn take_caught() -> Option<String> {
    CAUGHT.lock().expect("hotkeys").take()
}

/// A hook event, matched. Keys aren't matched while an action listens, since the window
/// takes that key as the new combo.
fn seen(input: Input, down: bool, mods: Mods) {
    let listening = crate::hotkeys::listening().is_some() || crate::ptt_modal::open();
    if listening {
        if let (true, Input::Mouse(b)) = (down, input) {
            let mut parts: Vec<String> = [(mods.ctrl, "Ctrl"), (mods.shift, "Shift"), (mods.alt, "Alt"), (mods.meta, "Meta")]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, m)| m.to_string())
                .collect();
            parts.push(format!("Mouse{b}"));
            *CAUGHT.lock().expect("hotkeys") = Some(parts.join("+"));
            crate::wake();
        }
        return;
    }
    let mut held = MATCHER.lock().expect("hotkeys");
    let Some(matcher) = held.as_mut() else { return };
    if down {
        if let Some(action) = matcher.press(input, mods) {
            FIRED.lock().expect("hotkeys").push(action);
            crate::wake();
        }
    } else if let Some(action) = matcher.release(input) {
        RELEASED.lock().expect("hotkeys").push(action);
        crate::wake();
    }
}

#[cfg(windows)]
mod win {
    #[repr(C)]
    pub struct KeyboardHook {
        pub vk_code: u32,
        pub scan_code: u32,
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
    pub use crate::tray::win::{GetMessageW, GetModuleHandleW, Msg};
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn SetWindowsHookExW(id: i32, f: unsafe extern "system" fn(i32, usize, isize) -> isize, instance: isize, thread: u32) -> isize;
        pub fn CallNextHookEx(hook: isize, code: i32, wparam: usize, lparam: isize) -> isize;
        pub fn GetAsyncKeyState(vk: i32) -> i16;
    }
}

#[cfg(windows)]
fn mods() -> Mods {
    // SAFETY: reads the key state, nothing else.
    let down = |vk: i32| unsafe { win::GetAsyncKeyState(vk) } < 0;
    Mods { ctrl: down(0x11), shift: down(0x10), alt: down(0x12), meta: down(0x5b) || down(0x5c) }
}

#[cfg(windows)]
unsafe extern "system" fn keyboard(code: i32, wparam: usize, lparam: isize) -> isize {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lparam is a KBDLLHOOKSTRUCT for the length of this call.
        let k = unsafe { &*(lparam as *const win::KeyboardHook) };
        let down = matches!(wparam, 0x100 | 0x104);
        let up = matches!(wparam, 0x101 | 0x105);
        if down || up {
            seen(Input::Key { scan: k.scan_code as u16, extended: k.flags & 1 != 0 }, down, mods());
        }
    }
    // SAFETY: always handed on, so nothing is swallowed.
    unsafe { win::CallNextHookEx(0, code, wparam, lparam) }
}

#[cfg(windows)]
unsafe extern "system" fn mouse(code: i32, wparam: usize, lparam: isize) -> isize {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL, lparam is an MSLLHOOKSTRUCT for the length of this call.
        let m = unsafe { &*(lparam as *const win::MouseHook) };
        let side = || match m.mouse_data >> 16 {
            1 => Some(4),
            2 => Some(5),
            _ => None,
        };
        let event = match wparam {
            0x207 => Some((3, true)),
            0x208 => Some((3, false)),
            0x20b => side().map(|b| (b, true)),
            0x20c => side().map(|b| (b, false)),
            _ => None,
        };
        if let Some((button, down)) = event {
            seen(Input::Mouse(button), down, mods());
        }
    }
    // SAFETY: always handed on, so nothing is swallowed.
    unsafe { win::CallNextHookEx(0, code, wparam, lparam) }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    pub type Ref = *const c_void;
    pub type TapCallback = unsafe extern "C" fn(Ref, u32, Ref, *mut c_void) -> Ref;
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
        pub fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: TapCallback, info: *mut c_void) -> Ref;
        pub fn CGEventTapEnable(tap: Ref, enable: bool);
        pub fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
        pub fn CGEventGetFlags(event: Ref) -> u64;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFMachPortCreateRunLoopSource(alloc: Ref, port: Ref, order: isize) -> Ref;
        pub fn CFRunLoopGetCurrent() -> Ref;
        pub fn CFRunLoopAddSource(rl: Ref, source: Ref, mode: Ref);
        pub fn CFRunLoopRun();
        pub static kCFRunLoopCommonModes: Ref;
    }

    /// Whether a listen-only tap may watch other apps: Input Monitoring, or Accessibility, which
    /// covers it. `prompt` asks for Input Monitoring with the system's own dialog (GRYT-1286).
    pub fn trusted(prompt: bool) -> bool {
        // SAFETY: permission checks with no arguments.
        unsafe { CGPreflightListenEventAccess() || AXIsProcessTrusted() || (prompt && CGRequestListenEventAccess()) }
    }
}

#[cfg(target_os = "macos")]
static TAP: std::sync::atomic::AtomicPtr<std::ffi::c_void> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[cfg(target_os = "macos")]
unsafe extern "C" fn tapped(_proxy: mac::Ref, kind: u32, event: mac::Ref, _info: *mut std::ffi::c_void) -> mac::Ref {
    // The system turns a slow or interrupted tap off; uiohook turns it back on.
    if kind >= 0xffff_fffe {
        // SAFETY: TAP is the live tap this callback belongs to.
        unsafe { mac::CGEventTapEnable(TAP.load(Ordering::Relaxed), true) };
        return event;
    }
    // SAFETY: the event is valid for the length of this call, and only read.
    let (keycode, button, flags) = unsafe {
        (mac::CGEventGetIntegerValueField(event, 9), mac::CGEventGetIntegerValueField(event, 3), mac::CGEventGetFlags(event))
    };
    if let Some((input, down)) = gryt_core::hotkey_match::mac_event(kind, keycode, button) {
        seen(input, down, gryt_core::hotkey_match::mac_mods(flags));
    }
    event
}

/// Starts the hooks on their own thread/// Starts the hooks on their own thread, which has to pump messages for them to be called.
/// Waits until they're in or refused, so the window knows whether to bind keys itself.
pub fn start() {
    #[cfg(windows)]
    {
        let (ready, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
        use win::*;
        // SAFETY: hooks installed for this thread's loop, with procedures that only read.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let keys = SetWindowsHookExW(13, keyboard, instance, 0);
            let buttons = SetWindowsHookExW(14, mouse, instance, 0);
            if keys == 0 || buttons == 0 {
                eprintln!("hotkeys  the background hook was refused");
                let _ = ready.send(());
                return;
            }
            RUNNING.store(true, Ordering::Relaxed);
            println!("hotkeys  background hook up");
            let _ = ready.send(());
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {}
        }
        });
        let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
    }
    // A listen-only session tap: key down and up, other-mouse down and up.
    #[cfg(target_os = "macos")]
    {
        if running() {
            return;
        }
        if !mac::trusted(false) {
            eprintln!("hotkeys  macOS Input Monitoring not granted, skipping the background hook");
            return;
        }
        let (ready, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use mac::*;
            // SAFETY: the tap and its source live on this thread's run loop for good.
            unsafe {
                let mask = 1 << 10 | 1 << 11 | 1 << 25 | 1 << 26;
                let tap = CGEventTapCreate(1, 0, 1, mask, tapped, std::ptr::null_mut());
                if tap.is_null() {
                    eprintln!("hotkeys  the background hook was refused");
                    let _ = ready.send(());
                    return;
                }
                TAP.store(tap as *mut _, Ordering::Relaxed);
                CFRunLoopAddSource(CFRunLoopGetCurrent(), CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0), kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
                RUNNING.store(true, Ordering::Relaxed);
                println!("hotkeys  background hook up");
                let _ = ready.send(());
                CFRunLoopRun();
            }
        });
        let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
    }
}
