use gryt_core::lang::tr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static MESSAGE: Mutex<Option<String>> = Mutex::new(None);
static ARMED: AtomicBool = AtomicBool::new(false);
static DIED_WITH: Mutex<Option<Vec<String>>> = Mutex::new(None);

fn log_path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("last-crash.log"))
}

fn message_of(info: &std::panic::PanicHookInfo) -> String {
    let text = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
    let text: String = text.chars().take(300).collect();
    if text.trim().is_empty() { tr("An unexpected error occurred.").into() } else { text }
}

pub fn crashed(message: String) {
    *MESSAGE.lock().expect("crash") = Some(message);
}

pub fn reopened() -> bool {
    MESSAGE.lock().expect("crash").is_some()
}

// Reads what the last run left before this one writes over it.
pub fn watch(died: bool) {
    let Some(note) = crate::run_state::path() else { return };
    let (native, log) = (note.with_file_name(crate::native_crash::FILE), note.with_file_name("last-run.log"));
    if died {
        let read = |p: &std::path::Path| std::fs::read(p).map(|b| String::from_utf8_lossy(&b).lines().map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
        let now = crate::now_ms();
        let tail: Vec<_> = read(&log).into_iter().map(|l| (now, l)).collect();
        *DIED_WITH.lock().expect("crash") = Some([read(&native), gryt_core::bug_report::recent_log(&tail, now)].concat());
        crashed(tr("The app closed without quitting.").into());
    }
    if let Ok(out) = std::fs::File::create(native) {
        crate::native_crash::install(out, &note);
    }
    // One run back too, so a bad call is still there after the restart that follows it.
    let _ = std::fs::rename(&log, log.with_file_name("previous-run.log"));
    crate::log_capture::keep(&log);
}

// A release build on Windows has no console, so this file is the only place a panic's text survives.
fn save(info: &std::panic::PanicHookInfo) {
    let Some(path) = log_path() else { return };
    let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
    let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
    let mut lines = vec![
        format!("{} GrytRS {} panicked on thread {thread} at {at}", gryt_core::js::iso_string(crate::now_ms()), env!("CARGO_PKG_VERSION")),
        message_of(info),
    ];
    lines.extend(crate::log_capture::try_recent());
    let _ = std::fs::write(path, lines.join("\n"));
}

pub fn install() {
    if MESSAGE.lock().expect("crash").is_some() || ARMED.swap(true, Ordering::SeqCst) {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        save(info);
        if std::thread::current().name() != Some("main") {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut args = launch_args();
        args.push("--crashed".into());
        args.push(message_of(info));
        if std::process::Command::new(exe).args(args).env(RESTARTED, "1").spawn().is_ok() {
            leave(101);
        }
    }));
}

// Set on every restart: the copy that starts it is still running, so the new one mustn't hand itself over to it.
pub const RESTARTED: &str = "GRYT_RS_RESTARTED";

pub fn launch_args() -> Vec<String> {
    let mut args = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--invite" || a == "--crashed" || a == "--secret" {
            it.next();
        } else if gryt_core::deep_link::in_args([a.as_str()]).is_none() {
            args.push(a);
        }
    }
    args
}

// Windows only lets the next copy take the foreground if this one, which has it, says so before it goes.
pub fn hand_focus_on() {
    #[cfg(windows)]
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX) };
}

// The next copy opens the crash form with this run's log, in case something broke.
pub fn restart_from_tray() {
    if let Some(path) = log_path() {
        let mut lines = vec![format!("{} GrytRS {} restarted from the tray", gryt_core::js::iso_string(crate::now_ms()), env!("CARGO_PKG_VERSION"))];
        lines.extend(crate::log_capture::try_recent());
        let _ = std::fs::write(path, lines.join("\n"));
    }
    hand_focus_on();
    let Ok(exe) = std::env::current_exe() else { return };
    let mut args = launch_args();
    args.push("--crashed".into());
    args.push(gryt_core::bug_report::TRAY_RESTART_NOTE.english().into());
    if std::process::Command::new(exe).args(args).env(RESTARTED, "1").spawn().is_ok() {
        leave(0);
    }
}

pub fn relaunch() {
    hand_focus_on();
    if let Ok(exe) = std::env::current_exe() {
        if std::process::Command::new(exe).args(launch_args()).env(RESTARTED, "1").spawn().is_ok() {
            leave(0);
        }
    }
}

// Ending outright skips Windows exit handlers that free Direct2D after WARP stops (0xc000000d).
pub fn leave(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::exit(code)
}

// The hook stays off until the form closes, so a crash at startup can't loop.
pub fn ask(c: &crate::Client, window: &mut gpui::Window, cx: &mut gpui::Context<crate::Client>) {
    let Some(message) = MESSAGE.lock().expect("crash").take() else { return };
    eprintln!("crash    reopened after: {message}");
    let restarted = message == gryt_core::bug_report::TRAY_RESTART_NOTE.english();
    let died_with = DIED_WITH.lock().expect("crash").take();
    let logs = died_with.unwrap_or_else(|| log_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_else(|| vec![message]));
    let copy = if restarted { gryt_core::bug_report::TRAY_RESTART } else { gryt_core::bug_report::CRASH };
    c.open_bug_report(gryt_core::bug_report::Kind::Bug, "", window, cx);
    c.bug_message.update(cx, |f, _| f.set_placeholder(copy.placeholder.english()));
    if let Some(form) = c.shared.lock().expect("ui state").bug_report.as_mut() {
        form.crashed = true;
        form.restarted = restarted;
        form.logs = Some(logs);
    }
}
