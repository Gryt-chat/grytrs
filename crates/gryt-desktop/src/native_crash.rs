// Saves where a crash in native code happened. A panic has its own hook in crash.rs.

pub const FILE: &str = "native-crash.log";

#[cfg(unix)]
mod os {
    use std::ffi::{c_int, c_void, CString};
    use std::os::fd::IntoRawFd;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::OnceLock;

    static OUT: AtomicI32 = AtomicI32::new(-1);
    static NOTE: OnceLock<CString> = OnceLock::new();

    fn put(text: &[u8]) {
        unsafe { libc::write(OUT.load(Ordering::Relaxed), text.as_ptr().cast(), text.len()) };
    }

    // No formatting or allocating in a signal handler.
    fn put_hex(mut n: usize) {
        let mut buf = [0u8; 18];
        let mut at = buf.len();
        loop {
            at -= 1;
            buf[at] = b"0123456789abcdef"[n & 15];
            n >>= 4;
            if n == 0 {
                break;
            }
        }
        put(b"0x");
        put(&buf[at..]);
    }

    fn name(signal: c_int) -> &'static [u8] {
        match signal {
            libc::SIGSEGV => b"SIGSEGV",
            libc::SIGBUS => b"SIGBUS",
            libc::SIGILL => b"SIGILL",
            libc::SIGFPE => b"SIGFPE",
            libc::SIGTRAP => b"SIGTRAP",
            _ => b"SIGABRT",
        }
    }

    // Raised again with the default action, so the system still writes its own crash report.
    fn die(signal: c_int) {
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }

    extern "C" fn fatal(signal: c_int, info: *mut libc::siginfo_t, _: *mut c_void) {
        put(b"Crashed with ");
        put(name(signal));
        put(b" at ");
        put_hex(unsafe { (*info).si_addr() } as usize);
        put(b"\n");
        #[cfg(any(target_os = "macos", target_env = "gnu"))]
        unsafe {
            let mut frames = [std::ptr::null_mut(); 64];
            let n = libc::backtrace(frames.as_mut_ptr(), 64);
            backtrace_symbols_fd(frames.as_ptr(), n, OUT.load(Ordering::Relaxed));
        }
        die(signal);
    }

    // A logout or Ctrl-C ends the app without on_app_quit, and isn't a crash.
    extern "C" fn told_to_stop(signal: c_int) {
        if let Some(note) = NOTE.get() {
            unsafe { libc::unlink(note.as_ptr()) };
        }
        die(signal);
    }

    #[cfg(any(target_os = "macos", target_env = "gnu"))]
    unsafe extern "C" {
        fn backtrace_symbols_fd(frames: *const *mut c_void, n: c_int, fd: c_int);
    }

    pub fn install(out: std::fs::File, note: &std::path::Path) {
        use std::os::unix::ffi::OsStrExt;
        OUT.store(out.into_raw_fd(), Ordering::Relaxed);
        let _ = NOTE.set(CString::new(note.as_os_str().as_bytes()).unwrap_or_default());
        unsafe {
            // The first call loads libgcc on Linux, which a signal handler can't.
            #[cfg(any(target_os = "macos", target_env = "gnu"))]
            libc::backtrace([std::ptr::null_mut(); 1].as_mut_ptr(), 1);
            for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP, libc::SIGABRT] {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = fatal as *const () as usize;
                action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
            for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
                if libc::signal(signal, told_to_stop as *const () as usize) == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
            }
        }
    }
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::io::Write;
    use std::sync::Mutex;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};

    static OUT: Mutex<Option<std::fs::File>> = Mutex::new(None);

    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        next: *const Record,
        address: *const c_void,
    }

    #[repr(C)]
    struct Pointers {
        record: *const Record,
        context: *const c_void,
    }

    type Filter = unsafe extern "system" fn(*const Pointers) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> Option<Filter>;
        fn RtlCaptureStackBackTrace(skip: u32, take: u32, frames: *mut *const c_void, hash: *mut u32) -> u16;
    }

    // Module and offset, since addresses move on every start. The file name only, as the folder can hold the user's name.
    fn place(address: *const c_void) -> String {
        let mut module = HMODULE::default();
        let mut buf = [0u16; 512];
        let found = unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(address.cast()), &mut module) }.is_ok();
        if !found {
            return format!("{address:p}");
        }
        let len = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
        let path = String::from_utf16_lossy(&buf[..len]);
        format!("{}+{:#x}", path.rsplit('\\').next().unwrap_or_default(), address as usize - module.0 as usize)
    }

    unsafe extern "system" fn fatal(p: *const Pointers) -> i32 {
        if let Some(mut out) = OUT.try_lock().ok().and_then(|mut o| o.take()) {
            let record = unsafe { &*(*p).record };
            let _ = writeln!(out, "Crashed with {:#x} at {}", record.code, place(record.address));
            let mut frames = [std::ptr::null(); 62];
            let n = unsafe { RtlCaptureStackBackTrace(0, 62, frames.as_mut_ptr(), std::ptr::null_mut()) };
            for frame in &frames[..n as usize] {
                let _ = writeln!(out, "  {}", place(*frame));
            }
        }
        // 0 lets Windows Error Reporting have it as before.
        0
    }

    pub fn install(out: std::fs::File, _: &std::path::Path) {
        *OUT.lock().expect("native crash") = Some(out);
        unsafe { SetUnhandledExceptionFilter(Some(fatal)) };
    }
}

pub use os::install;

// When this machine started. A run from before then was cut off by the machine, not by a crash.
pub fn booted_ms() -> Option<i64> {
    #[cfg(windows)]
    return Some(crate::now_ms() - unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } as i64);
    #[cfg(target_os = "linux")]
    return std::fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse::<i64>().ok().map(|s| s * 1000);
    #[cfg(target_os = "macos")]
    unsafe {
        let mut at: libc::timeval = std::mem::zeroed();
        let mut len = size_of::<libc::timeval>();
        let ok = libc::sysctlbyname(c"kern.boottime".as_ptr(), (&raw mut at).cast(), &mut len, std::ptr::null_mut(), 0) == 0;
        return ok.then_some(at.tv_sec * 1000);
    }
    #[allow(unreachable_code)]
    None
}
