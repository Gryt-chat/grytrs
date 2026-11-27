//! "Programs you add" on the Profile page, and the poll behind it, as `createProcessWatcher` runs
//! it in Gryt's main process: every ten seconds while the list has something on it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use gryt_core::watched_programs::{self as wp, Watched};

use crate::theme::rgb;
use crate::{global_store, icons, theme as t, ui, Client};

static WATCHED: Mutex<Vec<Watched>> = Mutex::new(Vec::new());
static PLAYING: Mutex<Vec<String>> = Mutex::new(Vec::new());
// Starts set, so the saved activity goes out once at start.
static CHANGED: AtomicBool = AtomicBool::new(true);
static POKE: Mutex<Option<Sender<()>>> = Mutex::new(None);

/// What the picker offers, fetched on demand and never kept past the page.
static OPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PICKED: Mutex<String> = Mutex::new(String::new());
static LOADING: AtomicBool = AtomicBool::new(false);
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static HOW_OPEN: AtomicBool = AtomicBool::new(false);
/// Fetched once each time the section is first drawn after being allowed.
static FETCHED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
mod win {
    #[repr(C)]
    pub struct ProcessEntry {
        pub size: u32,
        pub usage: u32,
        pub pid: u32,
        pub heap: usize,
        pub module: u32,
        pub threads: u32,
        pub parent: u32,
        pub priority: i32,
        pub flags: u32,
        pub exe: [u16; 260],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
        pub fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
        pub fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry) -> i32;
        pub fn CloseHandle(handle: isize) -> i32;
    }
}

/// `listRunningExecutables`: every running executable. On Windows a snapshot rather than
/// `tasklist`, so there's no process to spawn and no console to flash.
pub fn list_running() -> Vec<String> {
    let mut out = Vec::new();
    #[cfg(windows)]
    // SAFETY: a process snapshot read into an entry whose size field is set, then closed.
    unsafe {
        use win::*;
        let snapshot = CreateToolhelp32Snapshot(2, 0);
        if snapshot == -1 {
            return out;
        }
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = std::mem::size_of::<ProcessEntry>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry.exe.iter().position(|c| *c == 0).unwrap_or(entry.exe.len());
            let name = String::from_utf16_lossy(&entry.exe[..len]);
            // PID 0 is "[System Process]" here, where tasklist calls it System Idle Process.
            if entry.pid != 0 && !name.is_empty() {
                out.push(name);
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    // `comm` is cut to fifteen characters, as TS reads it, so a long name typed by hand never matches.
    #[cfg(target_os = "linux")]
    if let Ok(dir) = std::fs::read_dir("/proc") {
        for e in dir.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))) {
            // Gone between the listing and the read is the normal case.
            if let Some(comm) = std::fs::read_to_string(e.path().join("comm")).ok().filter(|c| !c.trim().is_empty()) {
                out.push(comm.trim().to_string());
            }
        }
    }
    // `comm=` is the executable path with no arguments, so nothing typed on a command line gets in.
    #[cfg(target_os = "macos")]
    if let Ok(o) = std::process::Command::new("ps").args(["-axo", "comm="]).output() {
        out.extend(String::from_utf8_lossy(&o.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from));
    }
    out
}

pub fn consent() -> Option<String> {
    global_store::get(wp::CONSENT_KEY).and_then(|v| v.as_str().map(String::from)).filter(|s| !s.is_empty())
}

pub fn watched() -> Vec<Watched> {
    WATCHED.lock().expect("watched").clone()
}

pub fn playing() -> Vec<String> {
    PLAYING.lock().expect("watched").clone()
}

fn poke() {
    if let Some(tx) = POKE.lock().expect("watched").as_ref() {
        let _ = tx.send(());
    }
}

/// The poller. It reads nothing while the list is empty, and looks again straight away when
/// the list changes, so a program already running shows without the ten-second wait.
pub fn start() {
    if consent().is_some() {
        *WATCHED.lock().expect("watched") = wp::read_watch_list(global_store::get(wp::LIST_KEY).as_ref());
    }
    let (tx, rx) = channel::<()>();
    *POKE.lock().expect("watched") = Some(tx);
    std::thread::spawn(move || loop {
        if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(Duration::from_millis(wp::INTERVAL_MS)) {
            return;
        }
        let list = watched();
        let next = if list.is_empty() { Vec::new() } else { wp::match_watched(&list_running(), &list) };
        let mut playing = PLAYING.lock().expect("watched");
        if *playing != next {
            println!("watched  running {next:?}");
            *playing = next;
            CHANGED.store(true, Ordering::Relaxed);
            crate::wake();
        }
    });
    poke();
}

fn set_watched(list: Vec<Watched>) {
    global_store::set(wp::LIST_KEY, wp::to_json(&list));
    *WATCHED.lock().expect("watched") = list;
    poke();
}

/// `processes-set-consent`: withdrawing takes the list with it, which is what stops the poll.
fn set_consent(allow: bool) {
    if allow {
        global_store::set(wp::CONSENT_KEY, serde_json::json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
        FETCHED.store(false, Ordering::Relaxed);
    } else {
        global_store::set(wp::CONSENT_KEY, serde_json::Value::Null);
        set_watched(Vec::new());
        OPEN.lock().expect("watched").clear();
    }
}

fn refresh() {
    if consent().is_none() || LOADING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let names = wp::programs_for_picking(&list_running());
        *OPEN.lock().expect("watched") = names;
        LOADING.store(false, Ordering::Relaxed);
        crate::wake();
    });
}

fn pick(c: &Client, name: &str, cx: &mut Context<Client>) {
    *PICKED.lock().expect("watched") = name.to_string();
    MENU_OPEN.store(false, Ordering::Relaxed);
    let hint = if name.is_empty() { wp::CALL_IT_PLACEHOLDER.to_string() } else { wp::default_name(name) };
    c.watch_label.update(cx, |f, _| f.set_placeholder(hint));
}

/// `add`: the typed label, or the program's own name less `.exe`.
fn add(c: &Client, window: &mut Window, cx: &mut Context<Client>) {
    let picked = PICKED.lock().expect("watched").trim().to_string();
    if picked.is_empty() {
        return;
    }
    let typed = c.watch_label.read(cx).text().trim().to_string();
    let name = if typed.is_empty() { wp::default_name(&picked) } else { typed };
    let mut list = watched();
    list.push(Watched { r#match: picked, name });
    set_watched(wp::read_watch_list(Some(&wp::to_json(&list))));
    pick(c, "", cx);
    c.watch_label.update(cx, |f, cx| f.set_text(String::new(), window, cx));
}

fn remove(entry: &str) {
    set_watched(watched().into_iter().filter(|w| w.r#match != entry).collect());
}

/// The line servers hear changed: a program started or stopped.
pub fn sync(c: &mut Client) {
    if CHANGED.swap(false, Ordering::Relaxed) {
        crate::profile::push_activity(c);
    }
}

fn small_text(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ui::lift(text))
}

/// `HowItWorks`: a `<details>` whose summary opens the explanation under it.
fn how_it_works(cx: &mut Context<Client>) -> AnyElement {
    let open = HOW_OPEN.load(Ordering::Relaxed);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .id("watched-how")
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .text_color(rgb(t::MUTED))
                .child(icons::icon(if open { icons::CARET_DOWN_FILL } else { icons::CARET_RIGHT_FILL }, 10.0, t::MUTED))
                .child(wp::HOW_IT_WORKS)
                .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    HOW_OPEN.fetch_xor(true, Ordering::Relaxed);
                    cx.notify();
                })),
        )
        .children(open.then(|| div().flex().flex_col().gap_1().mt_1().child(small_text(wp::HOW_1)).child(small_text(wp::HOW_2))))
        .into_any_element()
}

fn title() -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(ui::lift(wp::TITLE))
}

fn picker(options: Vec<String>, cx: &mut Context<Client>) -> AnyElement {
    let picked = PICKED.lock().expect("watched").clone();
    let open = MENU_OPEN.load(Ordering::Relaxed);
    let label = if !picked.is_empty() {
        picked.clone()
    } else if LOADING.load(Ordering::Relaxed) {
        wp::LOOKING.into()
    } else {
        wp::PICK_PLACEHOLDER.into()
    };
    let trigger = div()
        .id("watched-pick")
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(div().min_w_0().truncate().text_color(rgb(if picked.is_empty() { t::MUTED } else { t::TEXT })).child(label))
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            MENU_OPEN.fetch_xor(true, Ordering::Relaxed);
            cx.notify();
        }));
    let menu = (open && !options.is_empty()).then(|| {
        div()
            .id("watched-pick-menu")
            .absolute()
            .top(px(48.0))
            .left_0()
            .right_0()
            .max_h(px(240.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            .children(options.into_iter().enumerate().map(|(i, name)| {
                let on = name == picked;
                div()
                    .id(("watched-pick-option", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .child(name.clone())
                    .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        pick(this, &name, cx);
                        cx.notify();
                    }))
            }))
    });
    div().relative().child(trigger).children(menu.map(|m| gpui::deferred(m).with_priority(1))).into_any_element()
}

fn field(label: &'static str, body: impl IntoElement) -> gpui::Div {
    div().flex().flex_col().gap_1().flex_1().min_w_0().child(small_text(label)).child(body)
}

/// `WatchedPrograms`.
pub fn section(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    if consent().is_none() {
        return div()
            .flex()
            .flex_col()
            .gap_2()
            .child(title())
            .child(small_text(wp::ASK))
            .child(how_it_works(cx))
            .child(div().flex().items_center().gap_2().mt_1().child(
                ui::button("watched-allow", ui::Tone::Primary, ui::Size::Small).child(wp::ALLOW).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        set_consent(true);
                        cx.notify();
                    }),
                ),
            ))
            .into_any_element();
    }
    if !FETCHED.swap(true, Ordering::Relaxed) {
        refresh();
    }
    let list = watched();
    let running = playing();
    let options: Vec<String> = OPEN.lock().expect("watched").iter().filter(|n| !list.iter().any(|w| &w.r#match == *n)).cloned().collect();
    let loading = LOADING.load(Ordering::Relaxed);
    let nothing = OPEN.lock().expect("watched").is_empty() && !loading;
    let picked = !PICKED.lock().expect("watched").is_empty();
    let add_button = ui::button("watched-add", ui::Tone::Primary, ui::Size::Small).child(wp::ADD);
    let add_button = if picked {
        add_button.on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
            add(this, window, cx);
            cx.notify();
        }))
    } else {
        add_button.opacity(0.5)
    };
    let refresh_button = ui::button("watched-refresh", ui::Tone::Neutral, ui::Size::Small).child(wp::REFRESH);
    let refresh_button = if loading {
        refresh_button.opacity(0.5)
    } else {
        refresh_button.on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            refresh();
            cx.notify();
        }))
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(title())
        .child(small_text(wp::ON_TEXT))
        .children((!list.is_empty()).then(|| {
            div().flex().flex_col().gap_1().children(list.into_iter().enumerate().map(|(i, entry)| {
                let is_running = running.contains(&entry.name);
                let m = entry.r#match.clone();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(px(t::radius_md()))
                    .bg(rgb(t::NEUTRAL_3))
                    .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(entry.name.clone()))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(entry.r#match.clone()))
                    .children(is_running.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::SUCCESS_9)).child(wp::RUNNING)))
                    .child(ui::button(("watched-remove", i), ui::Tone::Neutral, ui::Size::XSmall).child(wp::REMOVE).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            remove(&m);
                            cx.notify();
                        }),
                    ))
            }))
        }))
        .child(
            div()
                .flex()
                .items_end()
                .gap_2()
                .child(field(wp::PICK_LABEL, picker(options, cx)))
                .child(field(wp::CALL_IT, c.watch_label.clone()))
                .child(add_button)
                .child(refresh_button),
        )
        .children(nothing.then(|| small_text(wp::NOTHING)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .mt_2()
                .child(ui::button("watched-forget", ui::Tone::Neutral, ui::Size::XSmall).child(wp::STOP).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        set_consent(false);
                        cx.notify();
                    }),
                ))
                .child(small_text(wp::STOP_TEXT)),
        )
        .into_any_element()
}

/// `profile watch allow|forget|refresh|pick <name>|label <text>|add|remove <match>|how|state`.
pub fn verb(c: &mut Client, rest: &str, window: &mut Window, cx: &mut Context<Client>) {
    match rest.split_once(' ').unwrap_or((rest, "")) {
        ("allow", _) => set_consent(true),
        ("forget", _) => set_consent(false),
        ("refresh", _) => refresh(),
        ("pick", name) => pick(c, name.trim(), cx),
        ("label", text) => {
            let text = text.to_string();
            c.watch_label.update(cx, |f, cx| f.set_text(text, window, cx));
        }
        ("add", _) => add(c, window, cx),
        ("remove", m) => remove(m.trim()),
        ("how", _) => {
            HOW_OPEN.fetch_xor(true, Ordering::Relaxed);
        }
        ("menu", _) => {
            MENU_OPEN.fetch_xor(true, Ordering::Relaxed);
        }
        _ => println!(
            "watched  consent {:?} list {:?} playing {:?} open {} picked {:?}",
            consent(),
            watched().iter().map(|w| format!("{}={}", w.r#match, w.name)).collect::<Vec<_>>(),
            playing(),
            OPEN.lock().expect("watched").len(),
            PICKED.lock().expect("watched")
        ),
    }
    cx.notify();
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_entry_matches_windows_layout() {
        assert_eq!(std::mem::size_of::<super::win::ProcessEntry>(), 568);
    }

    #[test]
    fn the_snapshot_finds_this_test() {
        let names = super::list_running();
        assert!(names.iter().any(|n| n.to_lowercase().ends_with(".exe")), "{names:?}");
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod unix_tests {
    #[test]
    fn the_list_finds_this_test() {
        let me = std::env::current_exe().unwrap();
        let me = gryt_core::watched_programs::normalise_executable(me.to_str().unwrap());
        let names = super::list_running();
        // Linux cuts `comm` to fifteen characters.
        let found = names.iter().map(|n| gryt_core::watched_programs::normalise_executable(n)).any(|k| !k.is_empty() && me.starts_with(&k));
        assert!(found, "{names:?}");
    }
}
