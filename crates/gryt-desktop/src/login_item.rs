const KEY: &str = "startWithWindows";
const MINIMIZED_KEY: &str = "startMinimizedOnLogin";
pub const AUTO_START_ARG: &str = "--gryt-autostart";

#[cfg(target_os = "macos")]
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    return objc2_foundation::NSBundle::mainBundle().bundlePath().to_string().ends_with(".app");
    #[cfg(not(target_os = "macos"))]
    cfg!(windows)
}

pub fn enabled() -> bool {
    supported() && crate::tray::config_bool(KEY, installed())
}

// On by default once the Windows installer put it there, as Gryt's installer does; off for a bare exe.
fn installed() -> bool {
    #[cfg(windows)]
    return crate::updater::install_root().is_some();
    #[cfg(not(windows))]
    false
}

pub fn set(on: bool) {
    if !supported() {
        return;
    }
    crate::tray::set_config(KEY, on);
    #[cfg(target_os = "macos")]
    mac::apply(on);
    #[cfg(windows)]
    win::apply(on, true);
}

pub fn sync() {
    #[cfg(windows)]
    std::thread::spawn(|| win::apply(enabled(), false));
}

pub fn start_minimized() -> bool {
    cfg!(windows) && crate::tray::config_bool(MINIMIZED_KEY, false)
}

pub fn set_start_minimized(on: bool) {
    crate::tray::set_config(MINIMIZED_KEY, on);
}

#[cfg(windows)]
pub fn start_hidden() -> bool {
    launched_at_login(std::env::args()) && start_minimized()
}

#[cfg(any(windows, test))]
fn launched_at_login<S: AsRef<str>>(args: impl IntoIterator<Item = S>) -> bool {
    args.into_iter().any(|a| a.as_ref() == AUTO_START_ARG)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn command_line(exe: &std::path::Path) -> String {
    format!("\"{}\" {AUTO_START_ARG}", exe.display())
}

#[cfg(windows)]
mod win {
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn reg(args: &[&str]) -> bool {
        let mut reg = std::process::Command::new("reg");
        std::os::windows::process::CommandExt::creation_flags(&mut reg, 0x0800_0000);
        reg.args(args).output().is_ok_and(|o| o.status.success())
    }

    // Task Manager's off switch for the Run value lives in APPROVED, so only the in-app switch clears it.
    pub fn apply(on: bool, by_user: bool) {
        let name = crate::APP_ID;
        if by_user {
            reg(&["delete", APPROVED, "/v", name, "/f"]);
        }
        if !on {
            reg(&["delete", RUN, "/v", name, "/f"]);
            return;
        }
        let Ok(exe) = crate::updater::launch_exe() else { return };
        let ok = reg(&["add", RUN, "/v", name, "/d", &super::command_line(&exe), "/f"]);
        println!("login    run {ok}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_value_quotes_the_exe_and_adds_the_autostart_flag() {
        let exe = std::path::Path::new(r"C:\Program Files\Gryt\gryt-desktop.exe");
        assert_eq!(command_line(exe), r#""C:\Program Files\Gryt\gryt-desktop.exe" --gryt-autostart"#);
    }

    #[test]
    fn only_the_autostart_flag_counts_as_a_login_launch() {
        assert!(launched_at_login(["127.0.0.1:5199", "--gryt-autostart"]));
        assert!(!launched_at_login(["127.0.0.1:5199", "--focus"]));
        assert!(!launched_at_login(["--gryt-autostart=1"]));
        assert!(!launched_at_login(Vec::<String>::new()));
    }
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
