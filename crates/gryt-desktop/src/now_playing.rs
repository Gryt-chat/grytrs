use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::now_playing::{self as np, NowPlaying};

static STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

// shortcut: macOS only, Windows' media session and Linux MPRIS read nothing yet.
#[cfg(not(target_os = "macos"))]
fn read() -> Option<NowPlaying> {
    None
}

#[cfg(target_os = "macos")]
fn run(script: &str) -> String {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new("osascript").args(["-e", script]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return String::new() };
    let end = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if status.success() && let Some(mut o) = child.stdout.take() {
                    let _ = o.read_to_string(&mut out);
                }
                return out;
            }
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn read() -> Option<NowPlaying> {
    let running = crate::watched_programs::list_running();
    np::MAC_PLAYERS.iter().filter(|p| running.iter().any(|r| r.contains(&format!("/{}.app/", p.app)))).find_map(|p| np::parse_mac(p, &run(&np::mac_script(p.app))))
}

pub fn want(on: bool) {
    let mut stop = STOP.lock().expect("now playing");
    if on == stop.is_some() {
        return;
    }
    if !on {
        stop.take().expect("running").store(true, Ordering::Relaxed);
        crate::addons::media(serde_json::Value::Null);
        return;
    }
    let flag = Arc::new(AtomicBool::new(false));
    *stop = Some(flag.clone());
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            let playing = read();
            {
                let active = STOP.lock().expect("now playing");
                if !active.as_ref().is_some_and(|current| Arc::ptr_eq(current, &flag)) {
                    return;
                }
                crate::addons::media(playing.and_then(|p| serde_json::to_value(p).ok()).unwrap_or_default());
            }
            for _ in 0..np::POLL_MS / 250 {
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    });
}
