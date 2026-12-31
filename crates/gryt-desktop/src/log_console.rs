use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use gpui::{div, prelude::*, px, size, AnyElement, ClipboardItem, Context, Entity};
use crate::ui::Release;

use crate::theme::rgb;
use crate::{float_window as fw, icons, theme as t, ui, Client};

static OPEN: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicU32 = AtomicU32::new(0);
static FRESH: AtomicBool = AtomicBool::new(false);
thread_local! {
    static SCROLL: gpui::ScrollHandle = gpui::ScrollHandle::new();
    static FOLLOW: std::cell::Cell<Follow> = const { std::cell::Cell::new(Follow { on: true, at: 0.0 }) };
}
// Stays at the latest line until somebody scrolls up, and again once they're back down.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Follow {
    on: bool,
    at: f32,
}

impl Follow {
    fn step(self, at: f32, most: f32) -> Follow {
        let left = most - at;
        Follow { on: left < 2.0 || self.on && at > self.at - 1.0, at }
    }
}

// What was typed when the arrows last moved, and the row they moved to.
static AT: Mutex<(String, usize)> = Mutex::new((String::new(), usize::MAX));

const COMMANDS: [(&str, &str); 5] = [
    ("connection", "Show the addresses this call uses and how fast they answer"),
    ("mobile", "Make the window phone-sized"),
    ("desktop", "Make the window its normal size"),
    ("copy", "Copy the log"),
    ("help", "List the commands"),
];

// Sent before, the latest last.
static SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
const KEPT: usize = 20;

fn sent(line: &str) {
    let mut sent = SENT.lock().expect("console");
    sent.retain(|l| l != line);
    sent.push(line.into());
    if sent.len() > KEPT {
        sent.remove(0);
    }
}

fn earlier() -> Vec<(String, &'static str)> {
    let what = |line: &str| COMMANDS.iter().find(|(name, _)| *name == line).map_or("", |(_, what)| *what);
    SENT.lock().expect("console").iter().map(|line| (line.clone(), what(line))).collect()
}

// What fits the text so far. With nothing typed, an arrow up has opened the commands sent before.
fn matching(typed: &str) -> Vec<(String, &'static str)> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return if AT.lock().expect("console").1 == usize::MAX { vec![] } else { earlier() };
    }
    COMMANDS.into_iter().filter(|(name, _)| name.starts_with(&typed)).map(|(name, what)| (name.into(), what)).collect()
}

fn picked(typed: &str, rows: usize) -> Option<usize> {
    let at = AT.lock().expect("console");
    match at.0 == typed {
        true => Some(at.1).filter(|i| *i < rows),
        false => (rows > 0 && !typed.trim().is_empty()).then_some(0),
    }
}

fn step(typed: &str, by: isize) {
    if typed.trim().is_empty() {
        let last = earlier().len();
        let mut at = AT.lock().expect("console");
        let from = if at.0.trim().is_empty() && at.1 < last { at.1 } else { last };
        let to = if by < 0 { from.saturating_sub(1) } else { from + 1 };
        *at = (typed.into(), if to < last { to } else { usize::MAX });
        return;
    }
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

pub const PLACEHOLDER: &str = "Type a command, like help";

// The launch size, and a phone's, which gives the phone layout.
const DESKTOP: (f32, f32) = (1600.0, 900.0);
const MOBILE: (f32, f32) = (gryt_core::narrow_layout::PHONE_WIDTH as f32, 812.0);

pub fn run(line: &str, window: &mut gpui::Window, cx: &mut gpui::App) {
    let to = |(w, h): (f32, f32), window: &mut gpui::Window| window.resize(size(px(w), px(h)));
    let rows = matching(line);
    let line = picked(line, rows.len()).map_or(line.trim(), |at| rows[at].0.as_str());
    *AT.lock().expect("console") = (String::new(), usize::MAX);
    if !line.is_empty() {
        eprintln!("console  > {line}");
        sent(line);
    }
    match line {
        "" => {}
        "mobile" => to(MOBILE, window),
        "desktop" => to(DESKTOP, window),
        "connection" => connection(),
        "copy" => cx.write_to_clipboard(ClipboardItem::new_string(crate::log_capture::recent().join("\n"))),
        "help" => COMMANDS.iter().for_each(|(name, what)| eprintln!("console  {name}: {what}")),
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
        return eprintln!("console  You're not in a call.");
    }
    let (addrs, route) = VOICES.lock().expect("console").clone();
    voice_lines(&addrs, route, crate::call_stats::rtt()).iter().for_each(|l| eprintln!("console  {l}"));
}

fn choose(field: &Entity<crate::composer::Composer>, name: &str, window: &mut gpui::Window, cx: &mut gpui::App) {
    run(name, window, cx);
    field.update(cx, |f, cx| f.clear(window, cx));
}

fn complete(field: &Entity<crate::composer::Composer>, window: &mut gpui::Window, cx: &mut gpui::App) {
    let typed = field.read(cx).text().to_string();
    let rows = matching(&typed);
    if let Some((name, _)) = rows.get(picked(&typed, rows.len()).unwrap_or(0)) {
        field.update(cx, |f, cx| f.set_text(name.clone(), window, cx));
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
            .child(div().flex_none().w(px(110.0)).truncate().font_family(t::font_mono()).text_color(rgb(t::TEXT)).child(name.clone()))
            .child(div().text_color(rgb(t::MUTED)).child(what))
            .on_pick(cx.listener(move |_, _, window, cx| {
                choose(&field, &name, window, cx);
                cx.notify();
            }))
    }));
    Some(crate::chat::suggest_frame("console-commands-bar", &scroll, list))
}

// One moment in the log: when, what wrote it, and its lines.
#[derive(Default, PartialEq, Debug)]
struct Entry {
    at: String,
    from: String,
    lines: Vec<String>,
    asked: bool,
    bad: bool,
}

fn read(line: &str) -> (String, &str, &str) {
    let (stamp, rest) = line.split_once(' ').unwrap_or(("", line));
    let ms = gryt_core::js::date_parse(stamp);
    let at = chrono::DateTime::from_timestamp_millis(ms as i64).filter(|_| !ms.is_nan()).map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string());
    // The writer's name is padded to eight, and longer ones have two spaces after them.
    let (from, text) = rest.split_once(' ').filter(|(from, text)| (from.len() >= 8 || text.starts_with(' ')) && from.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')).unwrap_or(("", rest));
    (at.unwrap_or_default(), from, text.trim_start())
}

// What belongs together is one entry: a command with its answer, and what one writer says in the same second.
fn entries(log: &[String]) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    for line in log {
        let (at, from, text) = read(line);
        let asked = (from == "console").then(|| text.strip_prefix("> ")).flatten();
        let bad = from == "refused" || text.starts_with("error:") || text.contains("panicked at");
        match all.last_mut() {
            Some(e) if asked.is_none() && e.bad == bad && e.from == from && (e.asked || e.at == at) => e.lines.push(text.into()),
            _ => all.push(Entry { at, from: from.into(), lines: vec![asked.unwrap_or(text).into()], asked: asked.is_some(), bad }),
        }
    }
    all
}

const KEY: &str = "log-console";
const CORNER: f32 = 8.0;
const LEAST: (f32, f32) = (360.0, 220.0);

pub fn panel(field: &Entity<crate::composer::Composer>, window: &mut gpui::Window, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = OPEN.load(Ordering::Relaxed);
    let seen = crate::transition::css(KEY, if open { 1.0 } else { 0.0 }, 160.0, crate::transition::EASE_OUT);
    if !open && seen <= 0.0 {
        return None;
    }
    let focus = field.read(cx).focus_handle.clone();
    let focused = focus.is_focused(window);
    if focused {
        crate::confirm_dialog::escape_closes(cx, |this, window, cx| {
            // The earlier commands close before the console does.
            let history = this.console_field.read(cx).text().trim().is_empty() && !matching("").is_empty();
            *AT.lock().expect("console") = (String::new(), usize::MAX);
            if !history {
                toggle(this, window, cx);
            }
        });
    }
    let scroll = SCROLL.with(Clone::clone);
    let fresh = FRESH.swap(false, Ordering::Relaxed);
    let log = crate::log_capture::recent();
    let follow = if fresh { Follow { on: true, at: 0.0 } } else { FOLLOW.get().step(-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y)) };
    FOLLOW.set(follow);
    if follow.on {
        scroll.scroll_to_bottom();
    }
    // Only a field that has been drawn keeps the focus.
    if fresh {
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }
    let (keys, tab, latest) = (field.clone(), field.clone(), scroll.clone());
    let at = fw::rect(KEY, |(w, h)| {
        let (wide, high) = (860.0_f32.min(w - 24.0), 440.0_f32.min(h - 24.0));
        ((w - wide) / 2.0, (h - high) / 2.0, wide, high)
    });
    let button = |id: &'static str, icon: &'static str, label: &'static str| {
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label)
            .tooltip(ui::tip(label))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(t::NEUTRAL_6)))
            .stop_press()
            .child(icons::icon(icon, 14.0, t::MUTED))
    };
    let bar = div()
        .id("log-console-bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .h(px(36.0))
        .pl(px(12.0))
        .pr(px(5.0))
        .rounded_t(px(CORNER - 1.0))
        .bg(rgb(t::NEUTRAL_1))
        .border_b_1()
        .border_color(rgb(t::NEUTRAL_6))
        .cursor_grab()
        .on_mouse_down(gpui::MouseButton::Left, fw::grab(KEY, at, (0, 0), LEAST))
        .child(div().flex_1().truncate().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child("Gryt Console"))
        .child(button("log-console-copy", icons::COPY_FILL, "Copy the log").on_release(|_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(crate::log_capture::recent().join("\n")))))
        .child(button("log-console-close", icons::X_BOLD, "Close").on_release(cx.listener(|this, _, window, cx| toggle(this, window, cx))));
    let (mut before, narrow) = (String::new(), at.2 < 560.0);
    let rows: Vec<_> = entries(&log)
        .into_iter()
        .enumerate()
        .map(|(i, e)| {
            // The same time twice in a row says nothing new.
            let time = if e.at == before && !e.asked { String::new() } else { e.at.clone() };
            before = e.at;
            let quiet = |w: f32, text: String| div().flex_none().w(px(w)).truncate().text_color(rgb(t::MUTED)).child(text);
            let text = div().flex_1().min_w(px(0.0)).text_color(rgb(if e.bad { t::DANGER_11 } else { t::TEXT })).children(e.lines.into_iter().enumerate().map(|(i, line)| match e.asked && i == 0 {
                true => div().text_color(rgb(t::ACCENT_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).child(format!("> {line}")),
                false => div().child(line),
            }));
            div().id(("log-entry", i)).flex().gap(px(16.0)).px(px(8.0)).py(px(5.0)).rounded(px(8.0)).hover(|s| s.bg(rgb(t::NEUTRAL_4))).when(e.asked, |d| d.mt(px(8.0))).child(quiet(66.0, time)).when(!narrow, |d| d.child(quiet(76.0, if e.asked { String::new() } else { e.from }))).child(text)
        })
        .collect();
    let lines = div().id("log-console-lines").size_full().overflow_y_scroll().track_scroll(&scroll).px(px(8.0)).pt(px(12.0)).pb(px(14.0)).font_family(t::font_mono()).text_size(px(13.0)).line_height(px(20.0)).children(rows);
    let jump = (!follow.on).then(|| {
        div().absolute().bottom(px(10.0)).left_0().right_0().flex().justify_center().child(
            ui::button("log-console-latest", ui::Tone::Neutral, ui::Size::Small).shadow_md().child("Jump to latest").on_release(cx.listener(move |_, _, _, cx| {
                FOLLOW.set(Follow { on: true, at: 0.0 });
                latest.scroll_to_bottom();
                cx.notify();
            })),
        )
    });
    let ask = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .h(px(42.0))
        .px(px(14.0))
        .border_t_1()
        .border_color(rgb(t::NEUTRAL_6))
        .font_family(t::font_mono())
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
        .child(div().flex_none().text_color(rgb(t::ACCENT_11)).font_family(t::font_mono_semibold()).font_weight(gpui::FontWeight::BOLD).child(">"))
        .child(div().flex_1().min_w(px(0.0)).child(field.clone()))
        .children(focused.then(|| menu(field, cx)).flatten());
    let frame = div()
        .id(KEY)
        .occlude()
        .absolute()
        .left(px(at.0))
        .top(px(at.1))
        .w(px(at.2))
        .h(px(at.3))
        .opacity(seen)
        .flex()
        .flex_col()
        .rounded(px(CORNER))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_7))
        .shadow_lg()
        .text_color(rgb(t::TEXT))
        .child(bar)
        .child(div().relative().flex_1().min_h(px(0.0)).child(lines).children(ui::scrollbar("log-console-scroll", &scroll)).children(jump))
        .child(ask)
        .children(fw::edges(KEY, at, LEAST));
    let dim = div().id("log-console-behind").absolute().inset_0().occlude().bg(gpui::black().opacity(t::backdrop_opacity() * seen)).when(open, |d| {
        d.on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| toggle(this, window, cx)))
    });
    Some(div().absolute().inset_0().child(dim).child(fw::tracker(KEY)).child(frame).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_picks_the_first_match_and_the_arrows_go_round() {
        *AT.lock().unwrap() = (String::new(), usize::MAX);
        assert!(matching("").is_empty() && matching("  ").is_empty(), "nothing is offered until you type");
        assert_eq!((matching(" De")[0].0.as_str(), picked(" De", 1)), ("desktop", Some(0)));
        assert_eq!((matching("nope").len(), picked("nope", 0)), (0, None));
        let rows = matching("d").len();
        step("d", -1);
        assert_eq!(picked("d", rows), Some(rows - 1));
        step("d", 1);
        assert_eq!(picked("d", rows), Some(0));
        assert_eq!(picked("c", 1), Some(0));
        *AT.lock().unwrap() = (String::new(), usize::MAX);
        for line in ["help", "copy", "help"] {
            sent(line);
        }
        let shown = || matching("").get(picked("", 2).unwrap_or(9)).map(|r| r.0.clone());
        assert_eq!(shown(), None);
        let seen: Vec<_> = [-1, -1, -1, 1, 1].map(|by| { step("", by); shown() }).into();
        assert_eq!(seen, [Some("help".into()), Some("copy".into()), Some("copy".into()), Some("help".into()), None], "up goes back, and down past the latest closes it");
    }

    #[test]
    fn it_follows_new_lines_until_somebody_scrolls_up() {
        let follow = Follow { on: true, at: 0.0 };
        let follow = follow.step(100.0, 100.0).step(100.0, 180.0);
        assert!(follow.on, "new lines came in below");
        let up = follow.step(120.0, 180.0).step(80.0, 180.0);
        assert!(!up.on && !up.step(80.0, 260.0).on && !up.step(150.0, 260.0).on);
        assert!(up.step(259.0, 260.0).on, "back at the bottom");
    }

    #[test]
    fn lines_that_belong_together_are_one_entry() {
        let log = [("43.1", "connect  one"), ("43.9", "connect  two"), ("44.0", "connect  three"), ("45.0", "console  > help"), ("45.0", "console  help: a"), ("46.0", "console  late: b"), ("46.0", "identity [Auth] Pinned"), ("47.0", "refused  no"), ("47.0", "odd line here")];
        let log: Vec<String> = log.iter().map(|(at, l)| format!("2026-12-30T22:11:{at}00Z {l}")).collect();
        let all = entries(&log);
        let shape: Vec<_> = all.iter().map(|e| (e.from.as_str(), e.lines.len(), e.asked, e.bad)).collect();
        assert_eq!(shape, [("connect", 2, false, false), ("connect", 1, false, false), ("console", 3, true, false), ("identity", 1, false, false), ("refused", 1, false, true), ("", 1, false, false)]);
        assert_eq!((all[2].lines[0].as_str(), all[0].at.len()), ("help", 8));
    }

    #[test]
    fn the_address_for_voices_is_marked() {
        let addrs = ["a:1".to_string(), "b:1".to_string()];
        assert_eq!(voice_lines(&addrs, 1, None), ["voices: a:1", "voices: b:1  in use"]);
        assert!(voice_lines(&addrs, 2, None)[2].contains("web server") && voice_lines(&addrs, -1, None)[2].contains("yet"));
    }
}
