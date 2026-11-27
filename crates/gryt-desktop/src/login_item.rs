//! Open at login, as Gryt's `applyStartWithWindowsSetting`: `startWithWindows` in `gryt-config.json`,
//! and on macOS `SMAppService.mainAppService`, which Electron's `setLoginItemSettings` calls there.

const KEY: &str = "startWithWindows";

#[cfg(target_os = "macos")]
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

/// `canOpenAtLogin`: only a packaged app, which on macOS means one running from a `.app`.
/// Off on Windows until the port has an installer.
pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_foundation::NSBundle::mainBundle().bundlePath().to_string().ends_with(".app");
    #[allow(unreachable_code)]
    false
}

/// Off on macOS until asked for, as Gryt has it.
pub fn enabled() -> bool {
    supported() && crate::tray::config_bool(KEY, false)
}

pub fn set(on: bool) {
    if !supported() {
        return;
    }
    crate::tray::set_config(KEY, on);
    #[cfg(target_os = "macos")]
    mac::apply(on);
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};

    fn service() -> Option<*mut AnyObject> {
        let class = AnyClass::get(c"SMAppService")?;
        let service: *mut AnyObject = unsafe { msg_send![class, mainAppService] };
        (!service.is_null()).then_some(service)
    }

    pub fn apply(on: bool) {
        let Some(service) = service() else { return };
        let mut error: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: the shared service object, and an out-pointer the call fills or leaves null.
        let ok: Bool = unsafe {
            if on {
                msg_send![service, registerAndReturnError: &mut error]
            } else {
                msg_send![service, unregisterAndReturnError: &mut error]
            }
        };
        println!("login    {} {}", if on { "register" } else { "unregister" }, ok.as_bool());
    }

    /// `SMAppServiceStatus`: 0 not registered, 1 enabled, 2 needs approval, 3 not found.
    #[cfg(test)]
    pub fn status() -> Option<isize> {
        let service = service()?;
        Some(unsafe { msg_send![service, status] })
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn the_service_answers_without_registering_anything() {
            assert!(!super::super::supported(), "a test binary isn't an app bundle");
            assert!(matches!(super::status(), Some(0..=3)));
        }
    }
}
