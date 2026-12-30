use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use gpui::{div, prelude::*, px, size, AnyElement, ClipboardItem, Context, Entity};
use crate::ui::Release;

use crate::theme::rgb;
use crate::{theme as t, ui, Client};

static OPEN: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicU32 = AtomicU32::new(0);
static FRESH: AtomicBool = AtomicBool::new(false);
// What was typed when the arrows last moved, and the row they moved to.
static AT: Mutex<(String, usize)> = Mutex::new((String::new(), usize::MAX));

const COMMANDS: [(&str, &str); 5] = [
    ("connection", "Show the addresses this call uses and how fast they answer"),
    ("mobile", "Make the window phone-sized"),
    ("desktop", "Make the window its normal size"),
    ("copy", "Copy the log"),
    ("help", "List the commands"),
];

fn matching(typed: &str) -> Vec<(&'static str, &'static str)> {
    let typed = typed.trim().to_lowercase();
    COMMANDS.into_iter().filter(|(name, _)| !typed.is_empty() && name.starts_with(&typed)).collect()
}

fn picked(typed: &str, rows: usize) -> Option<usize> {
    let at = AT.lock().expect("console");
    match at.0 == typed {
        true => Some(at.1).filter(|i| *i < rows),
        false => (rows > 0 && !typed.trim().is_empty()).then_some(0),
    }
}

fn step(typed: &str, by: isize) {
    let rows = matching(typed).len();
    if rows > 0 {
        let to = picked(typed, rows).map_or(if by > 0 { 0 } else { rows - 1 }, |at| (at as isize + by).rem_euclid(rows as isize) as usize);
        *AT.lock().expect("console") = (typed.into(), to);
    }
}

pub fn toggle(this: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    let open = !OPEN.fetch_xor(true, Ordering::Relaxed);
    let field = this.console_field.read(cx).focus_handle.clone();
    if open {
        this.focus_before_console = window.focused(cx);
        FRESH.store(true, Ordering::Relaxed);
    } else if let Some(before) = this.focus_before_console.take().filter(|_| field.is_focused(window)) {
        window.focus(&before, cx);
    }
    let run = OPENED.fetch_add(1, Ordering::Relaxed) + 1;
    cx.notify();
    if open {
        cx.spawn(async move |this, cx| {
            while OPENED.load(Ordering::Relaxed) == run && this.update(cx, |_, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
    }
}

pub const PLACEHOLDER: &str = "Type a command, like mobile or desktop";

// The launch size, and a phone's, which gives the phone layout.
const DESKTOP: (f32, f32) = (1600.0, 900.0);
const MOBILE: (f32, f32) = (gryt_core::narrow_layout::PHONE_WIDTH as f32, 812.0);

pub fn run(line: &str, window: &mut gpui::Window, cx: &mut gpui::App) {
    let to = |(w, h): (f32, f32), window: &mut gpui::Window| window.resize(size(px(w), px(h)));
    let rows = matching(line);
    let line = picked(line, rows.len()).map_or(line.trim(), |at| rows[at].0);
    *AT.lock().expect("console") = (String::new(), usize::MAX);
    if !line.is_empty() {
        eprintln!("console  > {line}");
    }
    match line {
        "" => {}
        "mobile" => to(MOBILE, window),
        "desktop" => to(DESKTOP, window),
        "connection" => connection(),
        "copy" => cx.write_to_clipboard(ClipboardItem::new_string(newest_first().join("\n"))),
        "help" => COMMANDS.iter().rev().for_each(|(name, what)| eprintln!("console  {name}: {what}")),
        other => eprintln!("console  unknown command: {other}. Try help."),
    }
}

// The addresses offered for voices, and the one that answered. Past the end is the web route, below zero is none yet.
static VOICES: Mutex<(Vec<String>, i32)> = Mutex::new((Vec::new(), -1));

pub fn voices_offered(addrs: &[String]) {
    *VOICES.lock().expect("console") = (addrs.to_vec(), -1);
}

pub fn voices_on(route: i32) {
    VOICES.lock().expect("console").1 = route;
}

fn voice_lines(addrs: &[String], route: i32, ping: Option<f64>) -> Vec<String> {
    let mut lines: Vec<String> = addrs.iter().enumerate().map(|(i, a)| format!("voices: {a}{}", if i as i32 == route { "  in use" } else { "" })).collect();
    match route {
        r if r < 0 => lines.push("voices: nothing has answered yet".into()),
        r if r as usize >= addrs.len() => lines.push("voices: through the web server, because none of these answered".into()),
        _ => {}
    }
    lines.extend(ping.map(|p| format!("voices: {p:.1} ms to the others in the call and back")));
    lines
}

fn connection() {
    if !crate::video_receive::log_ways() {
        return eprintln!("connection  You're not in a call.");
    }
    let (addrs, route) = VOICES.lock().expect("console").clone();
    voice_lines(&addrs, route, crate::call_stats::rtt()).iter().for_each(|l| eprintln!("connection  {l}"));
}

fn newest_first() -> Vec<String> {
    let mut lines = crate::log_capture::recent();
    lines.reverse();
    lines
}

fn choose(field: &Entity<crate::composer::Composer>, name: &str, window: &mut gpui::Window, cx: &mut gpui::App) {
    run(name, window, cx);
    field.update(cx, |f, cx| f.clear(window, cx));
}

fn complete(field: &Entity<crate::composer::Composer>, window: &mut gpui::Window, cx: &mut gpui::App) {
    let typed = field.read(cx).text().to_string();
    let rows = matching(&typed);
    if let Some((name, _)) = rows.get(picked(&typed, rows.len()).unwrap_or(0)) {
        field.update(cx, |f, cx| f.set_text(*name, window, cx));
    }
}

fn menu(field: &Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> Option<AnyElement> {
    let typed = field.read(cx).text().to_string();
    let rows = matching(&typed);
    if rows.is_empty() {
        return None;
    }
    let at = picked(&typed, rows.len());
    let scroll = crate::chat::suggest_scroll("console-commands", at);
    let list = div().id("console-commands").p(px(4.0)).children(rows.into_iter().enumerate().map(|(i, (name, what))| {
        let field = field.clone();
        div()
            .id(("console-command", i))
            .flex()
            .items_center()
            .gap_3()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(t::radius_lg() - 4.0))
            .cursor_pointer()
            .bg(crate::chat::picked_bg(&format!("console-command-{i}"), Some(i) == at))
            .text_size(px(t::TEXT_SM))
            .child(div().w(px(80.0)).font_family(t::font_mono()).text_color(rgb(t::TEXT)).child(name))
            .child(div().text_color(rgb(t::MUTED)).child(what))
            .on_pick(cx.listener(move |_, _, window, cx| {
                choose(&field, name, window, cx);
                cx.notify();
            }))
    }));
    Some(crate::chat::suggest_frame("console-commands-bar", &scroll, list))
}

pub fn panel(field: &Entity<crate::composer::Composer>, window: &mut gpui::Window, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !OPEN.load(Ordering::Relaxed) {
        return None;
    }
    let focus = field.read(cx).focus_handle.clone();
    let focused = focus.is_focused(window);
    if focused {
        crate::confirm_dialog::escape_closes(cx, toggle);
    }
    // Only a field that has been drawn keeps the focus.
    if FRESH.swap(false, Ordering::Relaxed) {
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }
    let (keys, tab) = (field.clone(), field.clone());
    let lines = newest_first();
    let all = lines.join("\n");
    let button = |id: &'static str, label: &'static str| ui::button(id, ui::Tone::Neutral, ui::Size::XSmall).flex_none().child(label);
    let header = div()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().flex_1().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).child("Log"))
        .child(button("log-console-copy", "Copy").on_release(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(all.clone()))))
        .child(button("log-console-close", "Close").on_release(cx.listener(|this, _, window, cx| toggle(this, window, cx))));
    let body = div()
        .id("log-console-lines")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px_3()
        .py_2()
        .font_family(t::font_mono())
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::TEXT))
        .children(lines.into_iter().map(|l| div().line_height(px(16.0)).child(l)));
    Some(
        div()
            .id("log-console")
            .occlude()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(320.0))
            .flex()
            .flex_col()
            .bg(rgb(t::SURFACE))
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .child(header)
            .child(body)
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(t::BORDER))
                    .capture_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, _, cx| {
                        let by = match e.keystroke.key.as_str() {
                            "down" => 1,
                            "up" => -1,
                            _ => return,
                        };
                        step(keys.read(cx).text(), by);
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .capture_action(cx.listener(move |_, _: &crate::composer::Complete, window, cx| {
                        complete(&tab, window, cx);
                        cx.stop_propagation();
                    }))
                    .child(div().relative().child(field.clone()).children(focused.then(|| menu(field, cx)).flatten())),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_picks_the_first_match_and_the_arrows_go_round() {
        *AT.lock().unwrap() = (String::new(), usize::MAX);
        assert!(matching("").is_empty() && matching("  ").is_empty(), "nothing is offered until you type");
        assert_eq!((matching(" De")[0].0, picked(" De", 1)), ("desktop", Some(0)));
        assert_eq!((matching("nope").len(), picked("nope", 0)), (0, None));
        let rows = matching("d").len();
        step("d", -1);
        assert_eq!(picked("d", rows), Some(rows - 1));
        step("d", 1);
        assert_eq!(picked("d", rows), Some(0));
        assert_eq!(picked("c", 1), Some(0));
    }

    #[test]
    fn the_address_for_voices_is_marked() {
        let addrs = ["a:1".to_string(), "b:1".to_string()];
        assert_eq!(voice_lines(&addrs, 1, None), ["voices: a:1", "voices: b:1  in use"]);
        assert!(voice_lines(&addrs, 2, None)[2].contains("web server") && voice_lines(&addrs, -1, None)[2].contains("yet"));
    }
}
