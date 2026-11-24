//! `ErrorBoundary` and `CrashScreen`. A panic ends a GPUI app, so the hook opens it again once,
//! with `--crashed <message>`, and that launch shows the crash screen before the app.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use std::sync::Mutex;

use crate::theme::rgb;
use crate::{theme as t, ui, Client};

static MESSAGE: Mutex<Option<String>> = Mutex::new(None);

/// `error.message || "An unexpected error occurred."`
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
        let mut args = Vec::new();
        let mut it = std::env::args().skip(1);
        while let Some(a) = it.next() {
            // An invite or a link was used by the launch that crashed.
            if a == "--invite" {
                it.next();
            } else if gryt_core::deep_link::in_args([a.as_str()]).is_none() {
                args.push(a);
            }
        }
        args.push("--crashed".into());
        args.push(message_of(info));
        if std::process::Command::new(exe).args(args).spawn().is_ok() {
            std::process::exit(101);
        }
    }));
}

pub fn message() -> Option<String> {
    MESSAGE.lock().expect("crash").clone()
}

pub fn screen(message: String, bug: Option<AnyElement>, window: &gpui::Window, cx: &mut Context<Client>) -> AnyElement {
    let draft = format!("Gryt crashed: {message}\n\nWhat I was doing: ");
    let report = ui::button("crash-report", ui::Tone::Primary, ui::Size::Small)
        .child("Report a bug")
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
            this.open_bug_report(gryt_core::bug_report::Kind::Bug, &draft, window, cx);
            cx.notify();
        }));
    // A page reload starts the app again, and this launch is already a fresh start.
    let reload = ui::button("crash-reload", ui::Tone::Secondary, ui::Size::Small).child("Reload").on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
        *MESSAGE.lock().expect("crash") = None;
        cx.notify();
    }));
    let body = div()
        .flex()
        .flex_col()
        .items_center()
        .max_w(px(420.0))
        .p(px(32.0))
        .child(div().mb_3().text_size(px(t::TEXT_XL)).font_weight(gpui::FontWeight::BOLD).child("Something went wrong"))
        .child(div().mt_2().mb_4().text_center().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(message))
        .child(div().mt_4().w_full().flex().flex_col().gap_2().child(report).child(reload));
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(t::NEUTRAL_1))
        .text_color(rgb(t::TEXT))
        .child(crate::titlebar::bar(window))
        .child(div().flex_1().flex().items_center().justify_center().child(body))
        .children(bug)
        .into_any_element()
}
