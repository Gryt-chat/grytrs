#[cfg(target_os = "macos")]
pub fn until_moved() {
    objc2_app_kit::NSCursor::setHiddenUntilMouseMoves(true);
}

#[cfg(not(target_os = "macos"))]
pub fn until_moved() {}
