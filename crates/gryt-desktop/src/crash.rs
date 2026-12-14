use std::sync::Mutex;

static MESSAGE: Mutex<Option<String>> = Mutex::new(None);

fn message_of(info: &std::panic::PanicHookInfo) -> String {
    let text = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
    let text: String = text.chars().take(300).collect();
    if text.trim().is_empty() { "An unexpected error occurred.".into() } else { text }
}

pub fn crashed(message: String) {
    *MESSAGE.lock().expect("crash") = Some(message);
}

pub fn install() {
    if MESSAGE.lock().expect("crash").is_some() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        if std::thread::current().name() != Some("main") {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let mut args = launch_args();
        args.push("--crashed".into());
        args.push(message_of(info));
        if std::process::Command::new(exe).args(args).env(RESTARTED, "1").spawn().is_ok() {
            std::process::exit(101);
        }
    }));
}

// Set on every restart: the copy that starts it is still running, so the new one mustn't hand itself over to it.
pub const RESTARTED: &str = "GRYT_RS_RESTARTED";

pub fn launch_args() -> Vec<String> {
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

pub fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        if std::process::Command::new(exe).args(launch_args()).env(RESTARTED, "1").spawn().is_ok() {
            std::process::exit(0);
        }
    }
}

pub fn ask(window: &mut gpui::Window, cx: &mut gpui::Context<crate::Client>) {
    let Some(message) = MESSAGE.lock().expect("crash").take() else { return };
    eprintln!("crash    reopened after: {message}");
    let answer = window.prompt(
        gpui::PromptLevel::Critical,
        "Gryt restarted after an unexpected error.",
        Some("If this happens again, note what you were doing and report the issue. For display problems, see Settings → Desktop → Graphics."),
        &["Continue", "Quit"],
        cx,
    );
    cx.spawn(async move |_, cx| {
        match answer.await {
            Ok(1) => cx.update(|cx| cx.quit()),
            _ => install(),
        }
    })
    .detach();
}
