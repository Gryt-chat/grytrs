//! The OS's reduce-motion setting, which Gryt reads as `prefers-reduced-motion`: macOS Reduce
//! motion, or Windows' "Animation effects" off. While it's on, every spring lands at once.

/// Reads it now and every 2s after, since neither OS tells a process without a run-loop observer.
pub fn watch() {
    gryt_core::spring::set_reduced(read());
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let on = read();
        if on != gryt_core::spring::reduced() {
            gryt_core::spring::set_reduced(on);
            crate::wake();
        }
    });
}

/// `GRYT_RS_REDUCE_MOTION=1` or `0` stands in for the OS, for checking either way here.
fn read() -> bool {
    match std::env::var("GRYT_RS_REDUCE_MOTION").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => os(),
    }
}

#[cfg(target_os = "macos")]
fn os() -> bool {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    let Some(class) = AnyClass::get(c"NSWorkspace") else { return false };
    unsafe {
        let ws: *mut AnyObject = objc2::msg_send![class, sharedWorkspace];
        if ws.is_null() {
            return false;
        }
        let on: Bool = objc2::msg_send![ws, accessibilityDisplayShouldReduceMotion];
        on.as_bool()
    }
}

#[cfg(windows)]
fn os() -> bool {
    use windows::core::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut on = BOOL(1);
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut core::ffi::c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    read.is_ok() && !on.as_bool()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os() -> bool {
    false
}
