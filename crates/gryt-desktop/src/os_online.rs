use std::sync::atomic::{AtomicBool, Ordering};

static ONLINE: AtomicBool = AtomicBool::new(true);
static BACK: AtomicBool = AtomicBool::new(false);

pub fn online() -> bool {
    ONLINE.load(Ordering::Relaxed)
}

pub fn came_back() -> bool {
    BACK.swap(false, Ordering::Relaxed)
}

fn set(online: bool) {
    if ONLINE.swap(online, Ordering::Relaxed) != online {
        if online {
            BACK.store(true, Ordering::Relaxed);
        }
        crate::wake();
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    #[repr(C)]
    struct SockAddrIn {
        len: u8,
        family: u8,
        port: u16,
        addr: u32,
        zero: [u8; 8],
    }
    type Callback = extern "C" fn(*const c_void, u32, *mut c_void);

    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCNetworkReachabilityCreateWithAddress(alloc: *const c_void, address: *const SockAddrIn) -> *const c_void;
        fn SCNetworkReachabilitySetCallback(target: *const c_void, callback: Option<Callback>, context: *mut c_void) -> u8;
        fn SCNetworkReachabilitySetDispatchQueue(target: *const c_void, queue: *mut c_void) -> u8;
        fn SCNetworkReachabilityGetFlags(target: *const c_void, flags: *mut u32) -> u8;
    }
    unsafe extern "C" {
        fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    }

    extern "C" fn changed(_: *const c_void, flags: u32, _: *mut c_void) {
        super::set(gryt_core::service_status::reachability_online(flags));
    }

    pub fn watch() {
        let any = SockAddrIn { len: 16, family: 2, port: 0, addr: 0, zero: [0; 8] };
        unsafe {
            let target = SCNetworkReachabilityCreateWithAddress(std::ptr::null(), &any);
            if target.is_null() {
                return;
            }
            let mut flags = 0u32;
            if SCNetworkReachabilityGetFlags(target, &mut flags) != 0 {
                super::set(gryt_core::service_status::reachability_online(flags));
            }
            SCNetworkReachabilitySetCallback(target, Some(changed), std::ptr::null_mut());
            SCNetworkReachabilitySetDispatchQueue(target, dispatch_get_global_queue(0, 0));
        }
    }
}

#[cfg(windows)]
mod win {
    use std::time::Duration;
    use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};

    pub fn watch() {
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let manager: INetworkListManager = match CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) {
                Ok(m) => m,
                Err(_) => return,
            };
            loop {
                if let Ok(connectivity) = manager.GetConnectivity() {
                    super::set(gryt_core::service_status::nlm_online(connectivity.0));
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        });
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    async fn state(conn: &zbus::Connection) -> Option<u32> {
        let nm = zbus::Proxy::new(conn, "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager").await.ok()?;
        nm.get_property::<u32>("State").await.ok()
    }

    pub fn watch() {
        std::thread::spawn(|| {
            let mut conn = None;
            loop {
                if conn.is_none() {
                    conn = futures_lite::future::block_on(zbus::Connection::system()).ok();
                }
                if let Some(state) = conn.as_ref().and_then(|c| futures_lite::future::block_on(state(c))) {
                    set_from(state);
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        });
    }

    fn set_from(state: u32) {
        super::set(gryt_core::service_status::nm_online(state));
    }
}

pub fn watch() {
    #[cfg(target_os = "macos")]
    mac::watch();
    #[cfg(windows)]
    win::watch();
    #[cfg(target_os = "linux")]
    linux::watch();
}
