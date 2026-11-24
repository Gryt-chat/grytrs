//! Electron's `render-process-gone`. A panic ends a GPUI app, so the hook opens it again once,
//! with `--crashed <message>`, and that launch asks Restart or Quit, as Electron's dialog does.

use std::sync::Mutex;

static MESSAGE: Mutex<Option<String>> = Mutex::new(None);

/// The panic's own words, for the log of the launch it opens.
fn message_of(info: &std::panic::PanicHookInfo) -> String {
    let text = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
    let text: String = text.chars().take(300).collect();
    if text.trim().is_empty() { "An unexpected error occurred.".into() } else { text }
}

/// From `parse`: this launch is the one a crash opened.
pub fn crashed(message: String) {
    *MESSAGE.lock().expect("crash") = Some(message);
}

/// Called once at startup. A launch that is already showing a crash doesn't reopen itself,
/// so a crash at startup can't loop.
pub fn install() {
    if MESSAGE.lock().expect("crash").is_some() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        // A background thread's panic leaves the app running, so only the main thread's reopens it.
        if std::thread::current().name() != Some("main") {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut args = launch_args();
        args.push("--crashed".into());
        args.push(message_of(info));
        if std::process::Command::new(exe).args(args).spawn().is_ok() {
            std::process::exit(101);
        }
    }));
}

/// This launch's arguments, less an invite or a link it has already used.
fn launch_args() -> Vec<String> {
    let mut args = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--invite" {
            it.next();
        } else if gryt_core::deep_link::in_args([a.as_str()]).is_none() {
            args.push(a);
        }
    }
    args
}

/// Gryt's reload: the app starts again as it was launched, and this one quits.
pub fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        if std::process::Command::new(exe).args(launch_args()).spawn().is_ok() {
            std::process::exit(0);
        }
    }
}

/// Electron's `render-process-gone` dialog, once, over the window the crash reopened.
/// Restart carries on, since this launch is already the fresh start. Quit quits.
pub fn ask(window: &mut gpui::Window, cx: &mut gpui::Context<crate::Client>) {
    let Some(message) = MESSAGE.lock().expect("crash").take() else { return };
    eprintln!("crash    reopened after: {message}");
    let answer = window.prompt(
        gpui::PromptLevel::Critical,
        "The app encountered an error and needs to restart.",
        Some("If this keeps happening, try disabling hardware acceleration in Settings."),
        &["Restart", "Quit"],
        cx,
    );
    cx.spawn(async move |_, cx| {
        match answer.await {
            Ok(1) => cx.update(|cx| cx.quit()),
            // Pressed, so a later crash asks again. Only one at startup could loop.
            _ => install(),
        }
    })
    .detach();
}
