#![cfg_attr(windows, windows_subsystem = "windows")]

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
#[cfg(unix)]
use std::sync::atomic::Ordering;
use std::time::Duration;

use gryt_helper::{RunError, channel, platform};

const IPC_DIR_ENV: &str = "GRYT_RS_DISCORD_IPC_DIR";

#[cfg(unix)]
static SIGNALLED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(_: libc::c_int) {
    SIGNALLED.store(true, Ordering::Relaxed);
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    {
        unsafe {
            libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
            libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        }
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !SIGNALLED.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(100));
            }
            stop.store(true, Ordering::Relaxed);
        });
    }
    let dir = std::env::var_os(IPC_DIR_ENV).filter(|d| !d.is_empty()).map(Into::into);
    match gryt_helper::run(&channel::private_path(), platform::discord_platform(dir), Duration::from_secs(3), stop) {
        Ok(()) => {}
        Err(RunError::AlreadyRunning) => eprintln!("gryt-helper: another helper is already running"),
        Err(RunError::Io(e)) => {
            eprintln!("gryt-helper: {e}");
            std::process::exit(1);
        }
    }
}
