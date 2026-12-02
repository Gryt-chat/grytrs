#[cfg(target_os = "macos")]
pub fn until_moved() {
    objc2_app_kit::NSCursor::setHiddenUntilMouseMoves(true);
}

// GPUI's WM_SETCURSOR puts its own cursor back on the next mouse move.
#[cfg(windows)]
pub fn until_moved() {
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::SetCursor(None);
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn until_moved() {}
