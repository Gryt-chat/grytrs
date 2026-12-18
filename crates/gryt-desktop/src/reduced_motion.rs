static SOLID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn solid() -> bool {
    SOLID.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn watch() {
    gryt_core::spring::set_reduced(read());
    SOLID.store(read_solid(), std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let on = read();
        let solid = read_solid();
        if on != gryt_core::spring::reduced() || solid != self::solid() {
            gryt_core::spring::set_reduced(on);
            SOLID.store(solid, std::sync::atomic::Ordering::Relaxed);
            crate::wake();
        }
    });
}

fn read_solid() -> bool {
    match std::env::var("GRYT_RS_SOLID_GLASS").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => os_solid(),
    }
}

#[cfg(target_os = "macos")]
fn os_solid() -> bool {
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    let Some(class) = AnyClass::get(c"NSWorkspace") else { return false };
    unsafe {
        let ws: *mut AnyObject = objc2::msg_send![class, sharedWorkspace];
        if ws.is_null() {
            return false;
        }
        let less: Bool = objc2::msg_send![ws, accessibilityDisplayShouldReduceTransparency];
        let more: Bool = objc2::msg_send![ws, accessibilityDisplayShouldIncreaseContrast];
        less.as_bool() || more.as_bool()
    }
}

#[cfg(windows)]
fn os_solid() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let contrast = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as *mut core::ffi::c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok()
        && hc.dwFlags.contains(HCF_HIGHCONTRASTON);
    let mut on = 1u32;
    let mut len = 4u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            windows::core::w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut on as *mut u32 as *mut core::ffi::c_void),
            Some(&mut len),
        )
    };
    contrast || (read.is_ok() && on == 0)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_solid() -> bool {
    false
}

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
