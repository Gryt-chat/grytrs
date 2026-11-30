//! The system's input and output devices, read from CoreAudio so the pickers fill without the helper.

use std::sync::atomic::{AtomicBool, Ordering};

static DEFAULT_CHANGED: AtomicBool = AtomicBool::new(false);

/// True once after the system default input or output moved.
pub fn default_changed() -> bool {
    DEFAULT_CHANGED.swap(false, Ordering::Relaxed)
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::c_void;

    #[repr(C)]
    struct Addr {
        selector: u32,
        scope: u32,
        element: u32,
    }
    type Listener = extern "C" fn(u32, u32, *const Addr, *mut c_void) -> i32;

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyDataSize(id: u32, a: *const Addr, qs: u32, q: *const c_void, size: *mut u32) -> i32;
        fn AudioObjectGetPropertyData(id: u32, a: *const Addr, qs: u32, q: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
        fn AudioObjectAddPropertyListener(id: u32, a: *const Addr, l: Listener, client: *mut c_void) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(s: *const c_void, buf: *mut u8, size: isize, enc: u32) -> u8;
        fn CFRelease(o: *const c_void);
    }

    const SYSTEM: u32 = 1;
    const GLOBAL: u32 = u32::from_be_bytes(*b"glob");
    const INPUT: u32 = u32::from_be_bytes(*b"inpt");
    const OUTPUT: u32 = u32::from_be_bytes(*b"outp");
    const DEVICES: u32 = u32::from_be_bytes(*b"dev#");
    const DEFAULT_IN: u32 = u32::from_be_bytes(*b"dIn ");
    const DEFAULT_OUT: u32 = u32::from_be_bytes(*b"dOut");
    const STREAMS: u32 = u32::from_be_bytes(*b"stm#");
    const NAME: u32 = u32::from_be_bytes(*b"lnam");

    fn addr(selector: u32, scope: u32) -> Addr {
        Addr { selector, scope, element: 0 }
    }

    fn streams(id: u32, scope: u32) -> bool {
        let a = addr(STREAMS, scope);
        let mut size = 0u32;
        unsafe { AudioObjectGetPropertyDataSize(id, &a, 0, std::ptr::null(), &mut size) == 0 && size > 0 }
    }

    fn name(id: u32) -> Option<String> {
        let a = addr(NAME, GLOBAL);
        let mut s: *const c_void = std::ptr::null();
        let mut size = std::mem::size_of::<*const c_void>() as u32;
        unsafe {
            if AudioObjectGetPropertyData(id, &a, 0, std::ptr::null(), &mut size, &mut s as *mut _ as *mut c_void) != 0 || s.is_null() {
                return None;
            }
            let mut buf = [0u8; 256];
            let ok = CFStringGetCString(s, buf.as_mut_ptr(), buf.len() as isize, 0x0800_0100) != 0;
            CFRelease(s);
            let end = buf.iter().position(|b| *b == 0)?;
            ok.then(|| String::from_utf8_lossy(&buf[..end]).into_owned())
        }
    }

    fn default(selector: u32) -> Option<u32> {
        let a = addr(selector, GLOBAL);
        let (mut id, mut size) = (0u32, 4u32);
        let ok = unsafe { AudioObjectGetPropertyData(SYSTEM, &a, 0, std::ptr::null(), &mut size, &mut id as *mut u32 as *mut c_void) == 0 };
        (ok && id != 0).then_some(id)
    }

    pub fn list() -> (Vec<String>, Vec<String>) {
        let a = addr(DEVICES, GLOBAL);
        let mut size = 0u32;
        let mut ids: Vec<u32>;
        unsafe {
            if AudioObjectGetPropertyDataSize(SYSTEM, &a, 0, std::ptr::null(), &mut size) != 0 {
                return Default::default();
            }
            ids = vec![0u32; size as usize / 4];
            if AudioObjectGetPropertyData(SYSTEM, &a, 0, std::ptr::null(), &mut size, ids.as_mut_ptr() as *mut c_void) != 0 {
                return Default::default();
            }
        }
        let (mut mics, mut speakers) = (Vec::new(), Vec::new());
        for id in ids {
            let Some(n) = name(id) else { continue };
            if streams(id, INPUT) && !mics.contains(&n) {
                mics.push(n.clone());
            }
            if streams(id, OUTPUT) && !speakers.contains(&n) {
                speakers.push(n);
            }
        }
        // The defaults go first, as the browser lists them, so a picker with nothing chosen names the device in use.
        for (list, selector) in [(&mut mics, DEFAULT_IN), (&mut speakers, DEFAULT_OUT)] {
            if let Some(i) = default(selector).and_then(name).and_then(|n| list.iter().position(|x| *x == n)) {
                let n = list.remove(i);
                list.insert(0, n);
            }
        }
        (mics, speakers)
    }

    extern "C" fn moved(_: u32, _: u32, _: *const Addr, _: *mut c_void) -> i32 {
        DEFAULT_CHANGED.store(true, Ordering::Relaxed);
        crate::wake();
        0
    }

    pub fn watch() {
        for sel in [DEFAULT_IN, DEFAULT_OUT] {
            let a = addr(sel, GLOBAL);
            unsafe { AudioObjectAddPropertyListener(SYSTEM, &a, moved, std::ptr::null_mut()) };
        }
    }
}

/// None where there is no way to read them without the helper.
pub fn list() -> Option<(Vec<String>, Vec<String>)> {
    #[cfg(target_os = "macos")]
    return Some(mac::list());
    #[cfg(not(target_os = "macos"))]
    None
}

/// Starts telling `default_changed` when the system default input or output moves.
pub fn watch() {
    #[cfg(target_os = "macos")]
    mac::watch();
}
