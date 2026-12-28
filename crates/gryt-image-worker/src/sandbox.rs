pub const FLAG: &str = "--sandboxed";
#[cfg(unix)]
const MEMORY_BYTES: u64 = crate::jail::JAIL_MEMORY_BYTES;

// Called before the first byte of an upload is read. From here on the process has the pipes it was given and nothing else.
pub fn enter() -> Result<(), String> {
    #[cfg(unix)]
    for (what, max) in [(libc::RLIMIT_CORE, 0), (libc::RLIMIT_FSIZE, 0), (libc::RLIMIT_CPU, 60), (libc::RLIMIT_DATA, MEMORY_BYTES)] {
        let limit = libc::rlimit { rlim_cur: max, rlim_max: max };
        // SAFETY: a plain struct read by the call. These come on top of the sandbox, so a refused one is left alone.
        unsafe { libc::setrlimit(what, &limit) };
    }
    platform::enter()?;
    if !inside() {
        return Err("the sandbox didn't take".into());
    }
    Ok(())
}

#[cfg(unix)]
fn inside() -> bool {
    std::fs::File::open("/").is_err() && std::net::UdpSocket::bind("127.0.0.1:0").is_err()
}

#[cfg(windows)]
use crate::app_container::inside;

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{c_char, c_int};

    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    }

    pub fn enter() -> Result<(), String> {
        let mut error = std::ptr::null_mut();
        // SAFETY: a static profile, and an out-pointer the call may fill; the process exits soon after, so it isn't freed.
        let ok = unsafe { sandbox_init(c"(version 1)(deny default)(allow sysctl-read)".as_ptr(), 0, &mut error) } == 0;
        ok.then_some(()).ok_or_else(|| "macOS refused the sandbox".into())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::ffi::c_ulong;

    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc000_00b7;

    const ALLOWED: &[libc::c_long] = &[
        libc::SYS_read, libc::SYS_readv, libc::SYS_write, libc::SYS_writev, libc::SYS_close, libc::SYS_lseek, libc::SYS_fstat, libc::SYS_fcntl,
        libc::SYS_mmap, libc::SYS_munmap, libc::SYS_mprotect, libc::SYS_mremap, libc::SYS_madvise, libc::SYS_brk,
        libc::SYS_futex, libc::SYS_clone, libc::SYS_set_robust_list, libc::SYS_rseq, libc::SYS_gettid, libc::SYS_getpid,
        libc::SYS_sched_yield, libc::SYS_sched_getaffinity, libc::SYS_nanosleep, libc::SYS_clock_nanosleep, libc::SYS_clock_gettime, libc::SYS_getrandom,
        libc::SYS_rt_sigaction, libc::SYS_rt_sigprocmask, libc::SYS_rt_sigreturn, libc::SYS_sigaltstack, libc::SYS_restart_syscall,
        libc::SYS_exit, libc::SYS_exit_group,
    ];

    fn program() -> Vec<libc::sock_filter> {
        let op = |code: u32, k: u32, jt: u8, jf: u8| libc::sock_filter { code: code as u16, jt, jf, k };
        let refuse = |errno: i32| op(libc::BPF_RET | libc::BPF_K, libc::SECCOMP_RET_ERRNO | errno as u32, 0, 0);
        let equals = |k: u32, jt: u8, jf: u8| op(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, k, jt, jf);
        let load = |at: u32| op(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, at, 0, 0);
        // seccomp_data is nr at 0, then arch at 4.
        let mut p = vec![load(4), equals(ARCH, 1, 0), op(libc::BPF_RET | libc::BPF_K, libc::SECCOMP_RET_KILL_PROCESS, 0, 0), load(0)];
        // glibc falls back to clone only on ENOSYS.
        p.extend([equals(libc::SYS_clone3 as u32, 0, 1), refuse(libc::ENOSYS)]);
        for (i, nr) in ALLOWED.iter().enumerate() {
            p.push(equals(*nr as u32, (ALLOWED.len() - i) as u8, 0));
        }
        p.push(refuse(libc::EPERM));
        p.push(op(libc::BPF_RET | libc::BPF_K, libc::SECCOMP_RET_ALLOW, 0, 0));
        p
    }

    pub fn enter() -> Result<(), String> {
        let mut filter = program();
        let prog = libc::sock_fprog { len: filter.len() as u16, filter: filter.as_mut_ptr() };
        // SAFETY: the kernel copies the filter during the call, and `filter` outlives it.
        let ok = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1 as c_ulong, 0 as c_ulong, 0 as c_ulong, 0 as c_ulong) == 0 && libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER as c_ulong, &raw const prog) == 0 };
        ok.then_some(()).ok_or_else(|| format!("seccomp: {}", std::io::Error::last_os_error()))
    }
}

#[cfg(windows)]
mod platform {
    // The parent starts this process inside its AppContainer, so there is nothing left to give up here.
    pub fn enter() -> Result<(), String> {
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    pub fn enter() -> Result<(), String> {
        Err("no sandbox on this system".into())
    }
}
