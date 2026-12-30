use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

static DEFAULT_CHANGED: AtomicBool = AtomicBool::new(false);
static LAST_EVENT_MS: AtomicI64 = AtomicI64::new(0);
const SETTLE_MS: i64 = 500;

// Windows sends a burst of events when a monitor's speakers come or go, so this waits for them to settle.
pub fn default_changed() -> bool {
    crate::now_ms() - LAST_EVENT_MS.load(Ordering::Relaxed) >= SETTLE_MS && DEFAULT_CHANGED.swap(false, Ordering::Relaxed)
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
    const UID: u32 = u32::from_be_bytes(*b"uid ");

    fn addr(selector: u32, scope: u32) -> Addr {
        Addr { selector, scope, element: 0 }
    }

    fn streams(id: u32, scope: u32) -> bool {
        let a = addr(STREAMS, scope);
        let mut size = 0u32;
        unsafe { AudioObjectGetPropertyDataSize(id, &a, 0, std::ptr::null(), &mut size) == 0 && size > 0 }
    }

    fn name(id: u32) -> Option<String> {
        text(id, NAME)
    }

    fn text(id: u32, selector: u32) -> Option<String> {
        let a = addr(selector, GLOBAL);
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

    fn device_ids() -> Vec<u32> {
        let a = addr(DEVICES, GLOBAL);
        let mut size = 0u32;
        let mut ids: Vec<u32>;
        unsafe {
            if AudioObjectGetPropertyDataSize(SYSTEM, &a, 0, std::ptr::null(), &mut size) != 0 {
                return Vec::new();
            }
            ids = vec![0u32; size as usize / 4];
            if AudioObjectGetPropertyData(SYSTEM, &a, 0, std::ptr::null(), &mut size, ids.as_mut_ptr() as *mut c_void) != 0 {
                return Vec::new();
            }
        }
        ids
    }

    pub fn output_uid(chosen: &str) -> Option<String> {
        device_ids().into_iter().find(|id| streams(*id, OUTPUT) && name(*id).as_deref() == Some(chosen)).and_then(|id| text(id, UID))
    }

    pub fn list() -> (Vec<String>, Vec<String>) {
        let (mut mics, mut speakers) = (Vec::new(), Vec::new());
        for id in device_ids() {
            let Some(n) = name(id) else { continue };
            if streams(id, INPUT) && !mics.contains(&n) {
                mics.push(n.clone());
            }
            if streams(id, OUTPUT) && !speakers.contains(&n) {
                speakers.push(n);
            }
        }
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

    pub fn defaults() -> (Option<String>, Option<String>) {
        (default(DEFAULT_IN).and_then(name), default(DEFAULT_OUT).and_then(name))
    }

    pub fn watch() {
        for sel in [DEFAULT_IN, DEFAULT_OUT] {
            let a = addr(sel, GLOBAL);
            unsafe { AudioObjectAddPropertyListener(SYSTEM, &a, moved, std::ptr::null_mut()) };
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::io::BufRead;
    use std::process::{Command, Stdio};

    fn defaults() -> Option<String> {
        let out = Command::new("pactl").arg("info").env("LC_ALL", "C").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        out.status.success().then(|| text.lines().filter(|l| l.starts_with("Default S")).collect::<Vec<_>>().join("\n"))
    }

    pub fn watch() {
        std::thread::spawn(|| {
            let mut last = defaults();
            loop {
                let mut child = match Command::new("pactl").arg("subscribe").env("LC_ALL", "C").stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                    Ok(child) => child,
                    Err(e) => return println!("devices  no pactl ({e}), so a new default mic or speaker goes unnoticed"),
                };
                let mut check = || {
                    if let Some(now) = defaults().filter(|now| last.as_ref() != Some(now)) {
                        last = Some(now);
                        DEFAULT_CHANGED.store(true, Ordering::Relaxed);
                        crate::wake();
                    }
                };
                check();
                let events = std::io::BufReader::new(child.stdout.take().expect("piped"));
                for line in events.lines().map_while(Result::ok) {
                    if line.contains("on server") {
                        check();
                    }
                }
                let _ = child.wait();
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        });
    }
}

#[cfg(target_os = "macos")]
pub fn output_uid(chosen: &str) -> Option<String> {
    mac::output_uid(chosen)
}

pub fn list() -> Option<(Vec<String>, Vec<String>)> {
    #[cfg(target_os = "macos")]
    return Some(mac::list());
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{
        DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eCapture, eConsole, eRender,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, STGM_READ};
    use windows::core::{PCWSTR, Result, implement};

    fn moved() {
        LAST_EVENT_MS.store(crate::now_ms(), Ordering::Relaxed);
        DEFAULT_CHANGED.store(true, Ordering::Relaxed);
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS as u64 + 50));
            crate::wake();
        });
    }

    #[implement(IMMNotificationClient)]
    struct Watcher;

    impl IMMNotificationClient_Impl for Watcher_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
            moved();
            Ok(())
        }
        fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
            moved();
            Ok(())
        }
        fn OnDefaultDeviceChanged(&self, _: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
            if role == eConsole {
                moved();
            }
            Ok(())
        }
        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
            Ok(())
        }
    }

    // The enumerator has to outlive the registration, so the thread that made it stays parked.
    pub fn watch() {
        std::thread::spawn(|| {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let Ok(e) = (unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else { return };
            let client: IMMNotificationClient = Watcher.into();
            if let Err(err) = unsafe { e.RegisterEndpointNotificationCallback(&client) } {
                return eprintln!("devices  cannot watch for audio devices: {err}");
            }
            loop {
                std::thread::park();
            }
        });
    }

    const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

    fn name(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Option<String> {
        unsafe {
            let store = e.GetDefaultAudioEndpoint(flow, eConsole).ok()?.OpenPropertyStore(STGM_READ).ok()?;
            Some(store.GetValue(&FRIENDLY_NAME).ok()?.to_string()).filter(|n| !n.is_empty())
        }
    }

    // The same friendly names the voice engine lists devices by.
    pub fn defaults() -> (Option<String>, Option<String>) {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        match unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(e) => (name(&e, eCapture), name(&e, eRender)),
            Err(_) => (None, None),
        }
    }
}

pub fn defaults() -> (Option<String>, Option<String>) {
    #[cfg(target_os = "macos")]
    return mac::defaults();
    #[cfg(windows)]
    return win::defaults();
    #[cfg(not(any(target_os = "macos", windows)))]
    (None, None)
}

pub fn watch() {
    #[cfg(windows)]
    win::watch();
    #[cfg(target_os = "macos")]
    mac::watch();
    #[cfg(target_os = "linux")]
    linux::watch();
}
