use std::sync::atomic::{AtomicBool, Ordering};

static LOCKED: AtomicBool = AtomicBool::new(false);
static SLEPT: AtomicBool = AtomicBool::new(false);
static PRETEND_LOCKED: AtomicBool = AtomicBool::new(false);

pub fn locked() -> bool {
    LOCKED.load(Ordering::Relaxed) || PRETEND_LOCKED.load(Ordering::Relaxed)
}

pub fn pretend(word: &str) {
    match word {
        "lock" => PRETEND_LOCKED.store(true, Ordering::Relaxed),
        "unlock" => PRETEND_LOCKED.store(false, Ordering::Relaxed),
        "sleep" => SLEPT.store(true, Ordering::Relaxed),
        _ => {}
    }
}

pub fn slept() -> bool {
    SLEPT.swap(false, Ordering::Relaxed)
}

#[cfg(windows)]
pub fn watch() {
    win::watch();
}

#[cfg(not(windows))]
pub fn watch() {}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Power::{DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification};
    use windows::Win32::System::RemoteDesktop::{WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx};
    use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};
    use windows::core::PWSTR;

    fn session_locked() -> Option<bool> {
        let mut buffer = PWSTR::null();
        let mut bytes = 0u32;
        // SAFETY: on success the buffer is a WTSINFOEXW the API allocated, read once and freed with WTSFreeMemory.
        unsafe {
            WTSQuerySessionInformationW(Some(WTS_CURRENT_SERVER_HANDLE), WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut buffer, &mut bytes).ok()?;
            let info = (bytes as usize >= size_of::<WTSINFOEXW>() && (*(buffer.0 as *const WTSINFOEXW)).Level == 1)
                .then(|| (*(buffer.0 as *const WTSINFOEXW)).Data.WTSInfoExLevel1.SessionFlags);
            WTSFreeMemory(buffer.0 as *mut c_void);
            info.map(|flags| flags == WTS_SESSIONSTATE_LOCK as i32)
        }
    }

    unsafe extern "system" fn power(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
        if kind == PBT_APMSUSPEND {
            super::SLEPT.store(true, Ordering::Relaxed);
            crate::wake();
            // Suspend waits on this callback, which gives the deafen a moment to reach the server.
            std::thread::sleep(Duration::from_millis(500));
        }
        0
    }

    pub fn watch() {
        let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(power), Context: std::ptr::null_mut() }));
        let mut handle = std::ptr::null_mut();
        // SAFETY: the parameters are leaked so they outlive the registration, which lasts as long as the process.
        let _ = unsafe { PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, HANDLE(std::ptr::from_mut(params).cast()), &mut handle) };
        std::thread::spawn(|| loop {
            if let Some(locked) = session_locked() {
                if super::LOCKED.swap(locked, Ordering::Relaxed) != locked {
                    crate::wake();
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        });
    }
}
