use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Bounds, Context, Pixels, canvas, div, point, prelude::*, px};
use gryt_core::channel_browser::{ChannelBrowser, TRACK};
use gryt_core::lang::tr;
use gryt_core::session::Command;
use gryt_core::cursor_look::{self, CursorLook, SHAPES, SIZES, Shape};
use gryt_core::shared_input::{self as si, Action, Blob, Button, Head, Inbox, Joiner, Outbox};

use crate::Client;
use crate::ui::Release;

const GONE_AFTER: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(400);
const GLIDE: f32 = 0.010;
// A page may only reach a clipboard or open a file picker for someone who just acted on it.
const ASKED_FOR: Duration = Duration::from_secs(5);
const MAX_FILE: u64 = 100 * 1024 * 1024;

struct Cursor {
    look: CursorLook,
    to: u32,
    at: (f32, f32),
    shown: (f32, f32),
    heard: Instant,
    stamp: u32,
}

#[derive(Clone, Default)]
struct Site {
    url: String,
    tabs: Vec<(u32, String)>,
    at: u32,
}

#[derive(Clone, Copy)]
pub struct Page {
    pub host: u32,
    pub track: u8,
    pub underlay: u64,
}

enum Todo {
    Paste(Vec<std::path::PathBuf>),
    Note(String),
    Copy(String),
    Choose { host: u32, id: u32, multiple: bool },
}

enum Picked {
    Path(std::path::PathBuf),
    Bytes(String, Vec<u8>),
}

#[derive(Default)]
struct Room {
    cursors: HashMap<u32, Cursor>,
    pages: HashMap<u32, Site>,
    out: HashMap<u32, Outbox>,
    moved: Option<(u32, u8, (u16, u16))>,
    sent_at: Option<Instant>,
    painted: Option<Instant>,
    ages: Vec<i64>,
    gaps: Vec<u64>,
    moves_out: u64,
    resent: u64,
    asked: Option<(u32, Instant)>,
    todo: Vec<Todo>,
    owed: std::collections::HashSet<(u32, u8)>,
}

static ROOM: Mutex<Option<Room>> = Mutex::new(None);
static AREA: Mutex<Option<Bounds<Pixels>>> = Mutex::new(None);

fn room<T>(f: impl FnOnce(&mut Room) -> T) -> T {
    f(ROOM.lock().unwrap().get_or_insert_with(Default::default))
}

// A test client answers copies and file pickers here, so a run never touches the clipboard or screen of the person at this computer.
#[derive(Default)]
struct Desk {
    files: Vec<std::path::PathBuf>,
    copied: Option<String>,
}

static DESK: Mutex<Option<Desk>> = Mutex::new(None);
static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static JOINER: Mutex<Option<Joiner>> = Mutex::new(None);
static INBOXES: Mutex<Option<HashMap<u32, Inbox>>> = Mutex::new(None);

pub fn incoming(sender: u32, bytes: &[u8]) {
    let Some((head, body)) = si::parse(bytes) else { return };
    let now = Instant::now();
    match head.kind {
        si::MOVE => {
            let at = (f32::from(head.x) / 65535.0, f32::from(head.y) / 65535.0);
            let fresh = room(|r| {
                let age = crate::video_receive::server_now_us().wrapping_sub(head.seq) as i32 as i64;
                let c = r.cursors.entry(sender).or_insert(Cursor { look: CursorLook::default(), to: head.to, at, shown: at, heard: now, stamp: head.seq.wrapping_sub(1) });
                if (head.seq.wrapping_sub(c.stamp) as i32) <= 0 && c.heard.elapsed() < GONE_AFTER {
                    return false;
                }
                let gap = now.duration_since(c.heard).as_micros() as u64;
                if now.duration_since(c.heard) > GONE_AFTER {
                    c.shown = at;
                }
                (c.to, c.at, c.heard, c.stamp) = (head.to, at, now, head.seq);
                c.look = CursorLook::from_bytes(body);
                if r.ages.len() < 20_000 {
                    r.ages.push(age);
                    r.gaps.push(gap);
                }
                true
            });
            if !fresh {
                return;
            }
            crate::wake();
        }
        si::EVENT => {
            if !room(|r| r.pages.contains_key(&sender)) {
                return;
            }
            {
                let mut all = INBOXES.lock().unwrap();
                let inbox = all.get_or_insert_with(Default::default).entry(sender).or_default();
                for (_, action) in inbox.take(&head, body) {
                    from_page(sender, action);
                }
            }
            room(|r| r.owed.insert((sender, head.track)));
        }
        si::ACK => room(|r| {
            if let Some(o) = r.out.get_mut(&sender) {
                o.acked(head.seq);
            }
        }),
        si::STATE => {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else { return };
            let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            room(|r| r.pages.insert(sender, Site {
                url: text("url"),
                tabs: v["tabs"].as_array().into_iter().flatten().filter_map(|t| Some((t[0].as_u64()? as u32, t[1].as_str()?.to_string()))).take(40).collect(),
                at: v["at"].as_u64().unwrap_or(0) as u32,
            }));
            crate::wake();
        }
        _ => {}
    }
}

fn from_page(host: u32, action: Action) {
    let todo = match action {
        Action::Choose { id, multiple } => Some(Todo::Choose { host, id, multiple }),
        Action::Part { what: what @ (Blob::Copied | Blob::Note), last, bytes } => {
            let whole = JOINER.lock().unwrap().get_or_insert_with(Default::default).take(host, what, last, &bytes);
            whole.and_then(|w| String::from_utf8(w).ok()).map(|t| if what == Blob::Copied { Todo::Copy(t) } else { Todo::Note(t.chars().take(160).collect()) })
        }
        _ => None,
    };
    let Some(todo) = todo else { return };
    room(|r| {
        if r.asked.is_some_and(|(h, at)| h == host && at.elapsed() < ASKED_FOR) {
            r.todo.retain(|t| std::mem::discriminant(t) != std::mem::discriminant(&todo));
            r.todo.push(todo);
        }
    });
    crate::wake();
}

pub fn reset() {
    *ROOM.lock().unwrap() = None;
    *INBOXES.lock().unwrap() = None;
    *JOINER.lock().unwrap() = None;
}

pub fn forget(sender: u32) {
    room(|r| {
        r.cursors.remove(&sender);
        r.pages.remove(&sender);
        r.out.remove(&sender);
    });
    if let Some(all) = INBOXES.lock().unwrap().as_mut() {
        all.remove(&sender);
    }
    if let Some(j) = JOINER.lock().unwrap().as_mut() {
        j.forget(sender);
    }
}

pub fn poll() -> Vec<Vec<u8>> {
    let now = Instant::now();
    let owed = room(|r| std::mem::take(&mut r.owed));
    let acks: Vec<Vec<u8>> = {
        let all = INBOXES.lock().unwrap();
        let done = |who: u32| all.as_ref().and_then(|a| a.get(&who)).map(Inbox::done);
        owed.into_iter().filter_map(|(to, track)| Some(si::write(Head { kind: si::ACK, track, to, seq: done(to)?, x: 0, y: 0 }, &[]))).collect()
    };
    room(|r| {
        let mut out: Vec<Vec<u8>> = r.out.values_mut().flat_map(|o| o.due(now)).collect();
        r.resent += out.len() as u64;
        out.extend(take_move(r, now));
        out.extend(acks);
        out
    })
}

fn take_move(r: &mut Room, now: Instant) -> Option<Vec<u8>> {
    if r.sent_at.is_some_and(|t| now.duration_since(t) < si::MOVE_EVERY) {
        return None;
    }
    let (to, track, (x, y)) = r.moved.take()?;
    r.sent_at = Some(now);
    r.moves_out += 1;
    Some(si::write(Head { kind: si::MOVE, track, to, seq: crate::video_receive::server_now_us(), x, y }, &my_look().to_bytes()))
}

pub fn moved(host: u32, track: u8, at: (u16, u16)) {
    let send = room(|r| {
        r.moved = Some((host, track, at));
        take_move(r, Instant::now())
    });
    if let Some(b) = send {
        crate::video_receive::request(b);
    }
}

// What to say to someone who acts on a browser that isn't theirs to use.
static NOT_YOURS: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn held_back() -> bool {
    let mut held = NOT_YOURS.lock().unwrap();
    let Some((why, said)) = held.as_mut() else { return false };
    if said.elapsed() > ASKED_FOR {
        *said = Instant::now();
        let why = why.clone();
        room(|r| r.todo.push(Todo::Note(why)));
        crate::wake();
    }
    true
}

pub fn act(host: u32, track: u8, at: (u16, u16), action: &Action) {
    if NOT_YOURS.lock().unwrap().is_some() {
        if !matches!(action, Action::Up { .. } | Action::KeyUp { .. } | Action::Wheel { .. }) {
            held_back();
        }
        return;
    }
    let send = room(|r| {
        if matches!(action, Action::Down { .. } | Action::KeyDown { .. } | Action::Copy { .. }) {
            r.asked = Some((host, Instant::now()));
        }
        r.out.entry(host).or_default().push(host, track, at, action, Instant::now())
    });
    if let Some(b) = send {
        crate::video_receive::request(b);
    }
}

pub fn give(to: u32, track: u8, what: Blob, bytes: &[u8]) -> bool {
    room(|r| r.out.entry(to).or_default().push_blob(to, track, what, bytes, Instant::now()))
}

fn page_of(host: u32) -> Site {
    room(|r| r.pages.get(&host).cloned().unwrap_or_default())
}

fn percentile(v: &mut [i64], p: f64) -> i64 {
    v.sort_unstable();
    v.get(((v.len().max(1) - 1) as f64 * p) as usize).copied().unwrap_or(0)
}

pub fn verb(line: &str) -> serde_json::Value {
    use serde_json::json;
    let words: Vec<&str> = line.split_whitespace().collect();
    let host = room(|r| r.pages.keys().next().copied()).unwrap_or(0);
    let number = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok()).unwrap_or(0.0);
    let at = ((number(1) * 65535.0) as u16, (number(2) * 65535.0) as u16);
    match words.first().copied() {
        Some("move") => moved(host, 1, at),
        Some("click") => {
            moved(host, 1, at);
            act(host, 1, at, &Action::Down { button: Button::Left, clicks: 1, mods: 0 });
            act(host, 1, at, &Action::Up { button: Button::Left, clicks: 1, mods: 0 });
        }
        Some("down") => act(host, 1, at, &Action::Down { button: Button::Left, clicks: 1, mods: 0 }),
        Some("up") => act(host, 1, at, &Action::Up { button: Button::Left, clicks: 1, mods: 0 }),
        Some("wheel") => act(host, 1, at, &Action::Wheel { dx: 0, dy: number(3) as i16, mods: 0 }),
        Some("type") => {
            for c in line.trim_start().trim_start_matches("type ").chars() {
                act(host, 1, (0, 0), &Action::KeyDown { key: c.to_string(), text: c.to_string(), mods: 0 });
                act(host, 1, (0, 0), &Action::KeyUp { key: c.to_string(), mods: 0 });
            }
        }
        Some("copy") => act(host, 1, (0, 0), &Action::Copy { cut: false }),
        Some("paste") => drop(give(host, 1, Blob::Pasted, line.trim_start().trim_start_matches("paste ").as_bytes())),
        Some("desk") => *DESK.lock().unwrap() = Some(Desk { files: words[1..].iter().map(Into::into).collect(), copied: None }),
        Some("pastefiles") => {
            room(|r| r.todo.push(Todo::Paste(words[1..].iter().map(Into::into).collect())));
            crate::wake();
        }
        Some("share") => {
            if let Some((_, commands)) = SERVER.lock().unwrap().as_ref() {
                let _ = commands.send(Command::ShareBrowser(words.get(1) == Some(&"on")));
            }
        }
        Some("let") => {
            if let (Some((_, commands)), Some(user)) = (SERVER.lock().unwrap().as_ref(), words.get(1)) {
                let _ = commands.send(Command::LetIntoBrowser { user: user.to_string(), on: words.get(2) != Some(&"out") });
            }
        }
        Some(word @ ("choose" | "open" | "join" | "agree" | "leave" | "close")) => {
            let Some((b, commands)) = SERVER.lock().unwrap().clone() else { return json!({ "error": "no browser on this server" }) };
            match word {
                "choose" => CHOOSING.store(true, std::sync::atomic::Ordering::Relaxed),
                "open" => start(words.get(1) == Some(&"private")),
                "agree" => go_on(&commands),
                "join" => join(&b),
                "leave" => watch(&b, false),
                _ => drop(commands.send(Command::CloseBrowser)),
            }
            crate::wake();
        }
        Some("newtab") => act(host, 1, (0, 0), &Action::NewTab),
        Some("closetab") => act(host, 1, (0, 0), &Action::CloseTab(number(1) as u32)),
        Some("tab") => act(host, 1, (0, 0), &Action::ShowTab(number(1) as u32)),
        Some("cleardata") => act(host, 1, (0, 0), &Action::ClearData),
        Some("look") => set_look(|l| *l = CursorLook::from_json(&serde_json::from_str(line.trim_start().trim_start_matches("look ")).unwrap_or_default())),
        Some("panel") => {
            *PANEL.lock().unwrap() = words.get(1).map(|w| match *w { "clear" => Panel::Clear, "people" => Panel::People, "close" => Panel::Close, _ => Panel::Cursor });
            crate::wake();
        }
        Some("goto") => {
            if let Some(url) = si::address(line.trim_start().trim_start_matches("goto ")) {
                act(host, 1, (0, 0), &Action::Goto(url));
            }
        }
        Some("circle") => {
            let secs = number(1).clamp(1.0, 60.0);
            std::thread::spawn(move || {
                let start = Instant::now();
                while start.elapsed().as_secs_f64() < secs {
                    let t = start.elapsed().as_secs_f64() * 3.0;
                    moved(host, 1, (((0.5 + 0.3 * t.cos()) * 65535.0) as u16, ((0.5 + 0.3 * t.sin()) * 65535.0) as u16));
                    std::thread::sleep(Duration::from_millis(2));
                }
            });
        }
        Some("reset") => room(|r| {
            r.ages.clear();
            r.gaps.clear();
            (r.moves_out, r.resent) = (0, 0);
        }),
        _ => {}
    }
    let copied = DESK.lock().unwrap().as_ref().and_then(|d| d.copied.clone());
    room(|r| {
        let mut ages = r.ages.clone();
        let mut gaps: Vec<i64> = r.gaps.iter().map(|g| *g as i64).collect();
        json!({
            "host": host,
            "copied": copied,
            "url": r.pages.get(&host).map(|p| p.url.clone()),
            "server": SERVER.lock().unwrap().as_ref().map(|(b, _)| json!({ "available": b.available, "channel": b.channel, "live": b.live, "here": b.here, "users": b.users, "keptOut": b.kept_out })),
            "tabs": r.pages.get(&host).map(|p| p.tabs.clone()),
            "at": r.pages.get(&host).map(|p| p.at),
            "cursors": r.cursors.iter().map(|(id, c)| json!({ "sender": id, "who": crate::video_receive::user_of(*id), "x": c.at.0, "y": c.at.1, "agoMs": c.heard.elapsed().as_millis() as u64 })).collect::<Vec<_>>(),
            "movesOut": r.moves_out, "resent": r.resent, "waiting": r.out.values().map(Outbox::waiting).sum::<usize>(),
            "movesIn": ages.len(),
            "ageUs": [percentile(&mut ages, 0.5), percentile(&mut ages, 0.95), percentile(&mut ages, 1.0)],
            "gapUs": [percentile(&mut gaps, 0.5), percentile(&mut gaps, 0.95), percentile(&mut gaps, 0.99)],
        })
    })
}

fn picture_in(area: Bounds<Pixels>, picture: (u32, u32)) -> Bounds<Pixels> {
    let (w, h) = (f32::from(area.size.width), f32::from(area.size.height));
    let (pw, ph) = (picture.0.max(1) as f32, picture.1.max(1) as f32);
    let k = (w / pw).min(h / ph);
    let size = gpui::size(px(pw * k), px(ph * k));
    Bounds { origin: area.origin + point((area.size.width - size.width) / 2.0, (area.size.height - size.height) / 2.0), size }
}

fn on_page(position: gpui::Point<Pixels>, picture: (u32, u32), clamp: bool) -> Option<(u16, u16)> {
    let area = picture_in((*AREA.lock().unwrap())?, picture);
    let x = f32::from(position.x - area.origin.x) / f32::from(area.size.width).max(1.0);
    let y = f32::from(position.y - area.origin.y) / f32::from(area.size.height).max(1.0);
    let inside = (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y);
    (inside || clamp).then(|| ((x.clamp(0.0, 1.0) * 65535.0) as u16, (y.clamp(0.0, 1.0) * 65535.0) as u16))
}

fn button_of(b: gpui::MouseButton) -> Option<Button> {
    match b {
        gpui::MouseButton::Left => Some(Button::Left),
        gpui::MouseButton::Middle => Some(Button::Middle),
        gpui::MouseButton::Right => Some(Button::Right),
        _ => None,
    }
}

// CDP's bits: alt 1, ctrl 2, meta 4, shift 8. The browser is never on a Mac, so Cmd is its Ctrl.
fn mods_of(m: &gpui::Modifiers) -> u8 {
    let mac = cfg!(target_os = "macos");
    u8::from(m.alt) | u8::from(m.control || mac && m.platform) << 1 | u8::from(m.platform && !mac) << 2 | u8::from(m.shift) << 3
}

fn picture_of(underlay: u64) -> (u32, u32) {
    crate::video_receive::stats_of(underlay).filter(|s| s.width > 0).map_or((16, 9), |s| (s.width, s.height))
}

thread_local! {
    static FOCUS: std::cell::RefCell<Option<gpui::FocusHandle>> = const { std::cell::RefCell::new(None) };
}

fn toast(this: &gpui::WeakEntity<Client>, cx: &mut gpui::AsyncApp, why: String) {
    let _ = this.update(cx, |c, cx| {
        let mut st = c.shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("browser", why, crate::toasts::Tone::Bad, crate::now_ms()));
        cx.notify();
    });
}

fn hand_over(page: Page, choose: u32, files: Vec<Picked>, (base, token): (String, String)) -> Result<(), String> {
    let to = crate::video_receive::user_of(page.host).ok_or("The shared browser has left.")?;
    let mut sent = vec![];
    for f in files {
        let (name, bytes) = match f {
            Picked::Bytes(name, bytes) => (name, bytes),
            Picked::Path(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_FILE) {
                    return Err(format!("{name} is over 100 MB."));
                }
                let bytes = std::fs::read(&path).map_err(|_| format!("{name} couldn't be read."))?;
                (name, bytes)
            }
        };
        let id = crate::attach_upload::to_browser(&base, &token, &to, &name, &bytes)?;
        sent.push(serde_json::json!({ "id": id, "name": name }));
    }
    let list = serde_json::json!({ "choose": choose, "files": sent }).to_string();
    give(page.host, page.track, Blob::Files, list.as_bytes()).then_some(()).ok_or_else(|| "The shared browser isn't answering.".into())
}

fn send_files(this: gpui::WeakEntity<Client>, page: Page, choose: u32, files: Vec<Picked>, site: (String, String), cx: &mut gpui::App) {
    cx.spawn(async move |cx| {
        let sent = cx.background_executor().spawn(async move { hand_over(page, choose, files, site) }).await;
        if let Err(why) = sent {
            toast(&this, cx, why);
        }
    })
    .detach();
}

fn paste(this: gpui::WeakEntity<Client>, page: Page, site: (String, String), cx: &mut gpui::App) {
    if held_back() {
        return;
    }
    let Some(item) = cx.read_from_clipboard() else { return };
    let files: Vec<Picked> = item
        .entries()
        .iter()
        .flat_map(|e| match e {
            gpui::ClipboardEntry::ExternalPaths(p) => p.paths().iter().cloned().map(Picked::Path).collect(),
            gpui::ClipboardEntry::Image(i) => vec![Picked::Bytes(format!("image.{}", format!("{:?}", i.format).to_lowercase()), i.bytes.clone())],
            gpui::ClipboardEntry::String(_) => vec![],
        })
        .collect();
    if !files.is_empty() {
        return send_files(this, page, 0, files, site, cx);
    }
    let Some(text) = item.text().filter(|t| !t.is_empty()) else { return };
    if !give(page.host, page.track, Blob::Pasted, text.as_bytes()) {
        cx.spawn(async move |cx| toast(&this, cx, "That's too much text to paste at once.".into())).detach();
    }
}

fn run_todo(page: Page, site: &(String, String), cx: &mut Context<Client>) {
    for todo in room(|r| std::mem::take(&mut r.todo)) {
        let todo = match (todo, DESK.lock().unwrap().as_mut()) {
            (Todo::Copy(text), Some(desk)) => {
                desk.copied = Some(text);
                continue;
            }
            (Todo::Choose { host, id, .. }, Some(desk)) if host == page.host => {
                send_files(cx.weak_entity(), page, id, desk.files.iter().cloned().map(Picked::Path).collect(), site.clone(), cx);
                continue;
            }
            (todo, _) => todo,
        };
        match todo {
            Todo::Paste(paths) => send_files(cx.weak_entity(), page, 0, paths.into_iter().map(Picked::Path).collect(), site.clone(), cx),
            Todo::Copy(text) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)),
            Todo::Note(text) => {
                cx.spawn(async move |this, cx| toast(&this, cx, text)).detach();
            }
            Todo::Choose { host, id, multiple } if host == page.host && !PICKING.swap(true, std::sync::atomic::Ordering::Relaxed) => {
                let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple, prompt: None });
                let site = site.clone();
                cx.spawn(async move |this, cx| {
                    let got = picked.await;
                    PICKING.store(false, std::sync::atomic::Ordering::Relaxed);
                    let Ok(Ok(Some(paths))) = got else { return };
                    cx.update(|cx| send_files(this, page, id, paths.into_iter().map(Picked::Path).collect(), site, cx));
                })
                .detach();
            }
            Todo::Choose { .. } => {}
        }
    }
}

enum Clip {
    Copy,
    Cut,
    Paste,
}

fn clip_of(k: &gpui::Keystroke) -> Option<Clip> {
    let (main, shift) = (k.modifiers.control || k.modifiers.platform, k.modifiers.shift);
    match k.key.as_str() {
        "c" if main && !shift => Some(Clip::Copy),
        "x" if main && !shift => Some(Clip::Cut),
        "v" if main => Some(Clip::Paste),
        "insert" if main => Some(Clip::Copy),
        "insert" if shift => Some(Clip::Paste),
        "delete" if shift => Some(Clip::Cut),
        _ => None,
    }
}

fn tab_key(k: &gpui::Keystroke, site: &Site) -> Option<Action> {
    if !(k.modifiers.control || k.modifiers.platform) || k.modifiers.alt {
        return (k.key == "f5").then_some(Action::Reload);
    }
    match k.key.as_str() {
        "t" => Some(Action::NewTab),
        "w" => Some(Action::CloseTab(site.at)),
        "r" => Some(Action::Reload),
        "tab" => {
            let (n, at) = (site.tabs.len(), site.tabs.iter().position(|t| t.0 == site.at)?);
            Some(Action::ShowTab(site.tabs[(at + if k.modifiers.shift { n - 1 } else { 1 }) % n].0))
        }
        _ => None,
    }
}

fn focus(cx: &mut gpui::App) -> gpui::FocusHandle {
    FOCUS.with(|f| f.borrow_mut().get_or_insert_with(|| cx.focus_handle()).clone())
}

pub fn surface(page: Page, people: HashMap<u32, Person>, site: (String, String), cx: &mut Context<Client>) -> AnyElement {
    let Page { host, track, underlay } = page;
    run_todo(page, &site, cx);
    let this = cx.weak_entity();
    let handle = focus(cx);
    let on_click = handle.clone();
    let press = move |e: &gpui::MouseDownEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
        cx.stop_propagation();
        window.focus(&on_click, cx);
        if let (Some(button), Some(at)) = (button_of(e.button), on_page(e.position, picture_of(underlay), false)) {
            act(host, track, at, &Action::Down { button, clicks: e.click_count.clamp(1, 3) as u8, mods: mods_of(&e.modifiers) });
        }
    };
    let lift = move |e: &gpui::MouseUpEvent, _: &mut gpui::Window, _: &mut gpui::App| {
        if let (Some(button), Some(at)) = (button_of(e.button), on_page(e.position, picture_of(underlay), true)) {
            act(host, track, at, &Action::Up { button, clicks: e.click_count.clamp(1, 3) as u8, mods: mods_of(&e.modifiers) });
        }
    };
    let mut d = div()
        .id("shared-browser")
        .absolute()
        .inset_0()
        .track_focus(&handle)
        .cursor_default()
        .child(canvas(|b, _, _| *AREA.lock().unwrap() = Some(b), |_, _, _, _| {}).absolute().size_full())
        .on_mouse_move(move |e, _, _| {
            if let Some(at) = on_page(e.position, picture_of(underlay), e.pressed_button.is_some()) {
                moved(host, track, at);
            }
        })
        .on_scroll(move |e, _, cx| {
            cx.stop_propagation();
            let Some(at) = on_page(e.position, picture_of(underlay), false) else { return };
            let delta = e.delta.pixel_delta(px(40.0));
            let steps = |v: Pixels| (-f32::from(v)).clamp(-32_000.0, 32_000.0) as i16;
            act(host, track, at, &Action::Wheel { dx: steps(delta.x), dy: steps(delta.y), mods: mods_of(&e.modifiers) });
        })
        .on_key_down(move |e, _, cx| {
            cx.stop_propagation();
            let k = &e.keystroke;
            if let Some(action) = tab_key(k, &page_of(host)) {
                return act(host, track, (0, 0), &action);
            }
            match clip_of(k) {
                Some(Clip::Paste) => return paste(this.clone(), page, site.clone(), cx),
                Some(clip) => return act(host, track, (0, 0), &Action::Copy { cut: matches!(clip, Clip::Cut) }),
                None => {}
            }
            let text = k.key_char.clone().filter(|_| !k.modifiers.control && !k.modifiers.platform).unwrap_or_default();
            act(host, track, (0, 0), &Action::KeyDown { key: k.key.clone(), text, mods: mods_of(&k.modifiers) });
        })
        .on_key_up(move |e, _, cx| {
            cx.stop_propagation();
            act(host, track, (0, 0), &Action::KeyUp { key: e.keystroke.key.clone(), mods: mods_of(&e.keystroke.modifiers) });
        });
    for b in [gpui::MouseButton::Left, gpui::MouseButton::Middle, gpui::MouseButton::Right] {
        d = d.on_mouse_down(b, press.clone()).on_mouse_up(b, lift).on_mouse_up_out(b, lift);
    }
    d.child(cursors(host, underlay, people)).into_any_element()
}

#[derive(Clone)]
pub struct Person {
    pub name: String,
    pub worn: Option<String>,
    pub picture: Option<std::sync::Arc<gpui::Image>>,
}

impl Person {
    fn color(&self, look: &CursorLook) -> [u8; 3] {
        look.color.unwrap_or_else(|| {
            let hue = gryt_core::tile_tint::tile_tint(&self.name, None, Some((Some(&self.name), self.worn.as_deref()))).hue / 360.0;
            let c = gpui::Rgba::from(gpui::hsla(hue as f32, 0.68, 0.56, 1.0));
            [c.r, c.g, c.b].map(|v| (v * 255.0) as u8)
        })
    }
}

fn paint_of([r, g, b]: [u8; 3]) -> gpui::Rgba {
    gpui::rgb(u32::from_be_bytes([0, r, g, b]))
}

const SIDES: [f32; 3] = [22.0, 28.0, 36.0];

fn art(shape: Shape) -> (&'static str, &'static str) {
    match shape {
        Shape::Arrow => ("icons/cursor-arrow.svg", "icons/cursor-arrow-rim.svg"),
        Shape::Kite => ("icons/cursor-kite.svg", "icons/cursor-kite-rim.svg"),
        Shape::Dot => ("icons/cursor-dot.svg", "icons/cursor-dot-rim.svg"),
        Shape::Star => ("icons/cursor-star.svg", "icons/cursor-star-rim.svg"),
    }
}

// Where in its picture a cursor points: the tip of the arrows, the middle of the others.
fn tip_of(shape: Shape, side: f32) -> (f32, f32) {
    match shape {
        Shape::Arrow | Shape::Kite => (side * 4.0 / 24.0, side * 3.0 / 24.0),
        Shape::Dot | Shape::Star => (side / 2.0, side / 2.0),
    }
}

fn shape_art(shape: Shape, side: f32, color: gpui::Rgba) -> gpui::Div {
    let (fill, rim) = art(shape);
    let layer = |path: &'static str, down: f32, color: gpui::Hsla| gpui::svg().path(path).absolute().top(px(down)).left_0().size(px(side)).text_color(color);
    div()
        .relative()
        .flex_none()
        .size(px(side))
        .child(layer(rim, side / 16.0, gpui::black().opacity(0.28)))
        .child(layer(rim, 0.0, gpui::white()))
        .child(layer(fill, 0.0, color.into()))
}

fn pointer(who: &Person, look: &CursorLook) -> gpui::Div {
    use crate::theme as t;
    let side = SIDES[usize::from(look.size.min(2))];
    let k = side / 28.0;
    let color = who.color(look);
    let ink = if cursor_look::dark_ink(color) { gpui::rgb(0x16171c) } else { gpui::rgb(0xffffff) };
    let name: String = who.name.chars().take(24).collect();
    let tag = div()
        .absolute()
        .left(px(side * 0.68))
        .top(px(side * 0.74))
        .flex()
        .items_center()
        .gap(px(5.0 * k))
        .p(px(2.0 * k))
        .rounded_full()
        .border(px(1.5))
        .border_color(gpui::white())
        .bg(paint_of(color))
        .shadow(vec![gpui::BoxShadow { color: gpui::black().opacity(0.3), offset: point(px(0.0), px(2.0)), blur_radius: px(6.0), spread_radius: px(0.0), inset: false }])
        .child(crate::ui::avatar_for(&who.name, who.worn.as_deref(), who.picture.clone(), 22.0 * k).text_size(px(10.0 * k)))
        .when(look.named, |d| {
            d.pr(px(9.0 * k)).child(div().whitespace_nowrap().font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_size(px(12.5 * k)).line_height(px(16.0 * k)).text_color(ink).child(name))
        });
    div().relative().size(px(side)).child(shape_art(look.shape, side, paint_of(color))).child(tag)
}

fn cursors(host: u32, underlay: u64, people: HashMap<u32, Person>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let now = Instant::now();
            let area = picture_in(bounds, picture_of(underlay));
            let (drawn, moving) = room(|r| {
                let dt = r.painted.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
                let k = 1.0 - (-dt / GLIDE).exp();
                let mut moving = false;
                let mut drawn = vec![];
                for (id, c) in r.cursors.iter_mut().filter(|(id, c)| **id != host && c.to == host && people.contains_key(id)) {
                    let quiet = now.duration_since(c.heard);
                    if quiet >= GONE_AFTER {
                        continue;
                    }
                    let far = (c.at.0 - c.shown.0).abs().max((c.at.1 - c.shown.1).abs());
                    c.shown = if far < 0.0002 { c.at } else { (c.shown.0 + (c.at.0 - c.shown.0) * k, c.shown.1 + (c.at.1 - c.shown.1) * k) };
                    let left = GONE_AFTER - quiet;
                    moving |= far >= 0.0002 || left < FADE;
                    drawn.push((*id, c.shown, c.look, (left.as_secs_f32() / FADE.as_secs_f32()).min(1.0)));
                }
                drawn.sort_by_key(|d| d.0);
                (drawn, moving)
            });
            if moving {
                window.request_animation_frame();
            }
            drawn
                .into_iter()
                .filter_map(|(id, (x, y), look, alpha)| {
                    let (dx, dy) = tip_of(look.shape, SIDES[usize::from(look.size.min(2))]);
                    let at = area.origin + point(area.size.width * x - px(dx), area.size.height * y - px(dy));
                    let mut drawing = pointer(people.get(&id)?, &look).opacity(alpha).into_any_element();
                    drawing.prepaint_as_root(at, gpui::size(gpui::AvailableSpace::MinContent, gpui::AvailableSpace::MinContent), window, cx);
                    Some(drawing)
                })
                .collect::<Vec<_>>()
        },
        |_, drawings, window, cx| {
            for mut d in drawings {
                d.paint(window, cx);
            }
        },
    )
    .absolute()
    .size_full()
}

type Commands = tokio::sync::mpsc::UnboundedSender<Command>;

static SERVER: Mutex<Option<(ChannelBrowser, Commands)>> = Mutex::new(None);
// Whoever opens the browser is in it as soon as it has a picture.
static JOIN_WHEN_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn changed(st: &mut crate::Shared, b: ChannelBrowser, commands: &Commands) {
    use std::sync::atomic::Ordering;
    let was = std::mem::replace(&mut st.state.browser, b.clone());
    if !was.host.is_empty() && (was.host != b.host || b.channel != was.channel) {
        crate::share_ui::set_watched(&was.host, TRACK, false);
        *PANEL.lock().unwrap() = None;
    }
    *SERVER.lock().unwrap() = Some((b.clone(), commands.clone()));
    let owner = b.owner.as_ref().and_then(|o| st.state.members.iter().find(|m| &m.id == o)).map_or("the person who opened it", |m| m.name.as_str());
    let why = (!b.host.is_empty() && !b.may_use(&st.me)).then(|| format!("Only people {owner} lets in can use this browser."));
    let mut held = NOT_YOURS.lock().unwrap();
    if held.as_ref().map(|(w, _)| w) != why.as_ref() {
        *held = why.and_then(|w| Some((w, Instant::now().checked_sub(ASKED_FOR * 2)?)));
    }
    drop(held);
    let mine = st.in_voice.as_deref().is_some_and(|v| b.is_open_in(v));
    if mine && b.here.contains(&st.me) && AGREED_TO_OPEN.swap(false, Ordering::Relaxed) {
        *AGREED.lock().unwrap() = b.opened;
    }
    if mine && b.live && JOIN_WHEN_LIVE.swap(false, Ordering::Relaxed) && *AGREED.lock().unwrap() == b.opened {
        watch(&b, true);
    }
    crate::voice_view::make_room(st, mine && b.here.contains(&st.me));
    let mut watching = b.live && crate::share_ui::is_watched(&b.host, TRACK);
    if watching && !b.may_join(&st.me) {
        watch(&b, false);
        watching = false;
    }
    if mine && b.live && watching != b.here.contains(&st.me) {
        let _ = commands.send(Command::BrowserHere(watching));
    }
}

// What someone is about to do when they're warned, and the opening they last said yes to.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Open { private: bool },
    Join { opened: i64 },
}

static ASKING: Mutex<Option<Ask>> = Mutex::new(None);
static AGREED: Mutex<i64> = Mutex::new(0);
static AGREED_TO_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn go_on(commands: &Commands) {
    use std::sync::atomic::Ordering;
    let Some(ask) = ASKING.lock().unwrap().take() else { return };
    match ask {
        Ask::Open { private } => {
            AGREED_TO_OPEN.store(true, Ordering::Relaxed);
            JOIN_WHEN_LIVE.store(true, Ordering::Relaxed);
            let _ = commands.send(Command::OpenBrowser { private });
        }
        Ask::Join { opened } => {
            *AGREED.lock().unwrap() = opened;
            let b = SERVER.lock().unwrap().as_ref().map(|(b, _)| b.clone());
            if let Some(b) = b {
                join(&b);
            }
        }
    }
}

pub fn warning(view: &crate::Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::theme as t;
    use gryt_core::channel_browser as cb;
    let ask = (*ASKING.lock().unwrap())?;
    let b = &view.browser;
    let stands = match ask {
        Ask::Open { .. } => view.in_voice.is_some(),
        Ask::Join { opened } => b.opened == opened && b.may_join(&view.me) && view.in_voice.as_deref().is_some_and(|v| b.is_open_in(v)),
    };
    if !stands {
        *ASKING.lock().unwrap() = None;
        return None;
    }
    let yes = cx.listener(|this, _, _, cx| {
        go_on(&this.call_server().1);
        cx.notify();
    });
    let no = cx.listener(|_, _, _, cx| {
        *ASKING.lock().unwrap() = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("browser-warning", tr(cb::WARNING_TITLE), tr(cb::WARNING_GO_ON), Box::new(yes), Box::new(no));
    c.tone = crate::ui::Tone::Primary;
    c.cancel_label = tr(cb::WARNING_LEAVE).into();
    c.width = 440.0;
    c.description = Some(div().flex().flex_col().gap_3().text_color(t::rgb(t::TEXT)).children(cb::WARNING.map(|w| div().child(tr(w)))).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

fn watch(b: &ChannelBrowser, on: bool) {
    crate::share_ui::set_watched(&b.host, TRACK, on);
    crate::voice_view::focus_browser(on);
}

fn join(b: &ChannelBrowser) {
    if *AGREED.lock().unwrap() != b.opened {
        *ASKING.lock().unwrap() = Some(Ask::Join { opened: b.opened });
        return;
    }
    if b.live {
        watch(b, true);
    } else {
        JOIN_WHEN_LIVE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

static CHOOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn start(private: bool) {
    CHOOSING.store(false, std::sync::atomic::Ordering::Relaxed);
    *ASKING.lock().unwrap() = Some(Ask::Open { private });
}

pub fn dialog(view: &crate::Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::{icons, theme as t, ui};
    use std::sync::atomic::Ordering;
    if !CHOOSING.load(Ordering::Relaxed) {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |_, _, _| CHOOSING.store(false, Ordering::Relaxed));
    let kind = |id: &'static str, icon: &'static str, title: &'static str, facts: [&'static str; 3], private: bool, cx: &mut Context<Client>| {
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(title)
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap_2()
            .p_4()
            .rounded(px(t::radius_md()))
            .bg(t::rgb(t::NEUTRAL_3))
            .hover(|s| s.bg(t::rgb(t::NEUTRAL_4)))
            .cursor_pointer()
            .child(icons::icon(icon, 24.0, t::TEXT))
            .child(div().text_size(px(16.0)).font_weight(gpui::FontWeight::BOLD).child(title))
            .children(facts.map(|f| div().text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(f)))
            .on_click(cx.listener(move |_, _, _, cx| {
                start(private);
                cx.notify();
            }))
    };
    let card = div()
        .relative()
        .flex()
        .flex_col()
        .w(px(560.0))
        .max_w_full()
        .gap_4()
        .p_4()
        .rounded(px(t::radius_popup()))
        .map(ui::dialog)
        .text_color(t::rgb(t::TEXT))
        .child(div().text_size(px(18.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::BOLD).child("Open a browser"))
        .child(
            div()
                .flex()
                .gap_3()
                .children(view.may_in_call("open_private_browser").then(|| kind("browser-private", icons::EYE_SLASH_FILL, "Private", PRIVATE, true, cx)))
                .children(view.may_in_call("open_public_browser").then(|| kind("browser-public", icons::USERS_THREE_FILL, "Public", PUBLIC, false, cx))),
        )
        .child(
            ui::icon_button("browser-choose-close", ui::Tone::Ghost, ui::Size::XSmall)
                .aria_label("Close")
                .absolute()
                .top(px(12.0))
                .right(px(12.0))
                .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                .on_release(cx.listener(|_, _, _, cx| {
                    CHOOSING.store(false, Ordering::Relaxed);
                    cx.notify();
                })),
        );
    Some(ui::scrim("browser-choose-backdrop").child(card).into_any_element())
}

const PRIVATE: [&str; 3] = [
    "Your own tabs and sign-ins, saved on this server and locked with your key. Whoever runs the server can still get to them while it's open.",
    "Only you can use it until you let someone in.",
    "People in the channel can join and watch.",
];
const PUBLIC: [&str; 3] = [
    "Starts empty. Everyone who joins can use it.",
    "If someone signs in to a site, everyone in the browser can use that account until it closes.",
    "Everything in it is deleted when everyone leaves.",
];

pub fn watch_changed(user: &str, on: bool) {
    if let Some((_, commands)) = SERVER.lock().unwrap().as_ref().filter(|(b, _)| b.host == user) {
        let _ = commands.send(Command::BrowserHere(on));
    }
}

pub fn call_button(view: &crate::Shared, small: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::call_controls::State;
    let b = view.browser.clone();
    let open = view.in_voice.as_deref().is_some_and(|v| b.is_open_in(v));
    if !open && !(b.available && ["open_private_browser", "open_public_browser"].iter().any(|p| view.may_in_call(p))) {
        return None;
    }
    if open && !b.may_join(&view.me) {
        return None;
    }
    let inside = open && b.live && crate::share_ui::is_watched(&b.host, TRACK);
    let label = match (open, inside) {
        (false, _) => "Open a browser",
        (true, false) => "Join the browser",
        (true, true) => "Leave the browser",
    };
    let click = cx.listener(move |_: &mut Client, _, _, cx| {
        match (open, inside) {
            (_, true) => watch(&b, false),
            (true, _) => join(&b),
            _ => CHOOSING.store(true, std::sync::atomic::Ordering::Relaxed),
        }
        cx.notify();
    });
    if small {
        let glyph = crate::icons::icon(crate::icons::GLOBE_BOLD, 16.0, crate::theme::TEXT);
        return Some(crate::ui::icon_button("call-browser", crate::ui::Tone::Neutral, crate::ui::Size::XSmall).aria_label(label).tooltip(crate::ui::tip(label)).child(glyph).on_release(click).into_any_element());
    }
    let button = crate::voice_view::bar_button_pub("call-browser", crate::icons::GLOBE_BOLD, if inside { State::Live } else { State::Idle }, click);
    Some(div().id("call-browser-tip").aria_label(label).tooltip(crate::ui::tip(label)).child(button).into_any_element())
}

fn faces(people: &[Person], side: f32, rim: u32) -> gpui::Div {
    use crate::theme as t;
    let more = people.len().saturating_sub(5);
    div().flex().items_center().children(people.iter().take(5).enumerate().map(|(i, p)| {
        div().flex_none().when(i > 0, |d| d.ml(px(-side * 0.28))).rounded_full().border_2().border_color(t::rgb(rim)).child(crate::ui::avatar_for(&p.name, p.worn.as_deref(), p.picture.clone(), side))
    })).children((more > 0).then(|| div().ml_1().text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(format!("+{more}"))))
}

// Gryt's own surface with the faces of everyone inside, where a member's share wears that member's colour.
pub fn door(b: &ChannelBrowser, owner: Option<&str>, people: Vec<Person>, kept_out: bool, can_join: bool, small: bool, cx: &mut Context<Client>) -> gpui::Div {
    use crate::{icons, theme as t, ui};
    let who = match people.as_slice() {
        _ if kept_out => tr("You can't join browsers here.").to_string(),
        [] if owner.is_some() => "Nobody is watching".to_string(),
        [] => "Open to everyone here".to_string(),
        [a] => format!("{} is here", a.name),
        [a, b] => format!("{} and {} are here", a.name, b.name),
        [a, rest @ ..] => format!("{} and {} others are here", a.name, rest.len()),
    };
    let base = div().size_full().bg(t::rgb(t::SURFACE_RAISED)).flex().flex_col().items_center().justify_center().gap_2();
    if small {
        return base.child(icons::icon(icons::GLOBE_BOLD, 24.0, t::TEXT));
    }
    let b = b.clone();
    base.child(icons::icon(icons::GLOBE_BOLD, 32.0, t::TEXT))
        .child(div().text_size(px(t::TEXT_SM)).font_weight(gpui::FontWeight::BOLD).text_color(t::rgb(t::TEXT)).child(owner.map_or("Public browser".to_string(), |o| format!("{o}\u{2019}s browser"))))
        .when(!people.is_empty(), |d| d.child(faces(&people, 24.0, t::SURFACE_RAISED)))
        .child(div().max_w_full().px_2().text_center().when(!kept_out, |d| d.truncate()).text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(if b.live { who } else { "Starting\u{2026}".into() }))
        .when(can_join && !kept_out && b.live, |d| {
            d.child(ui::button("browser-join", ui::Tone::Primary, ui::Size::Small).child("Join").on_release(cx.listener(move |_, _, _, cx| {
                join(&b);
                cx.notify();
            })))
        })
}

const LOOK: &str = "browserCursor";
pub const COLOR_KEY: &str = "browser-cursor";
static MY_LOOK: Mutex<Option<CursorLook>> = Mutex::new(None);

fn my_look() -> CursorLook {
    *MY_LOOK.lock().unwrap().get_or_insert_with(|| CursorLook::from_json(&crate::user_store_file::read().get(LOOK, serde_json::Value::Null)))
}

fn set_look(change: impl FnOnce(&mut CursorLook)) {
    let mut look = my_look();
    change(&mut look);
    *MY_LOOK.lock().unwrap() = Some(look);
    crate::user_store_file::set(LOOK, look.to_json());
}

pub fn set_color(hex: Option<String>) {
    set_look(|l| l.color = hex.as_deref().and_then(cursor_look::rgb));
}

#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Cursor,
    Clear,
    Close,
    People,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);


pub fn keep_field(field: gpui::Entity<crate::composer::Composer>) {
    FIELD.with(|f| *f.borrow_mut() = Some(field));
}

fn round_button(id: impl Into<gpui::ElementId>, icon: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    use crate::{icons, theme as t};
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .tooltip(crate::ui::tip(label))
        .flex()
        .flex_none()
        .p(px(8.0))
        .rounded(px(t::radius_sm()))
        .cursor_pointer()
        .hover(|s| s.bg(t::rgb(t::NEUTRAL_4)))
        .child(icons::icon(icon, 16.0, t::TEXT))
}

fn strip(host: u32, track: u8, site: &Site, address: gpui::FocusHandle) -> AnyElement {
    use crate::{icons, theme as t};
    let tab = |(id, title): &(u32, String)| {
        let (id, on) = (*id, *id == site.at);
        let title = if title.is_empty() { "New tab".to_string() } else { title.clone() };
        div()
            .id(("browser-tab", u64::from(id)))
            .role(gpui::Role::Tab)
            .aria_label(title.clone())
            .flex()
            .flex_1()
            .min_w(px(36.0))
            .max_w(px(220.0))
            .items_center()
            .gap_1()
            .h(px(32.0))
            .pl(px(12.0))
            .pr(px(4.0))
            .rounded(px(t::radius_sm()))
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .text_color(t::rgb(if on { t::TEXT } else { t::MUTED }))
            .map(|d| if on { d.bg(t::rgb(t::SURFACE_RAISED)) } else { d.hover(|s| s.bg(t::rgb(t::NEUTRAL_4))) })
            .on_click(move |_, _, _| act(host, track, (0, 0), &Action::ShowTab(id)))
            .on_mouse_down(gpui::MouseButton::Middle, move |_, _, _| act(host, track, (0, 0), &Action::CloseTab(id)))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(title))
            .child(
                div()
                    .id(("browser-tab-close", u64::from(id)))
                    .role(gpui::Role::Button)
                    .aria_label("Close tab")
                    .flex()
                    .flex_none()
                    .p(px(6.0))
                    .rounded_full()
                    .hover(|s| s.bg(t::rgb(t::NEUTRAL_6)))
                    .child(icons::icon(icons::X_BOLD, 10.0, t::MUTED))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        act(host, track, (0, 0), &Action::CloseTab(id));
                    }),
            )
    };
    div()
        .flex()
        .items_center()
        .gap_1()
        .overflow_hidden()
        .children(site.tabs.iter().map(tab))
        .child(round_button("browser-new-tab", icons::PLUS_BOLD, "New tab").on_click(move |_, window, cx| {
            act(host, track, (0, 0), &Action::NewTab);
            window.focus(&address, cx);
        }))
        .into_any_element()
}

fn choice(id: (&'static str, u64), label: &'static str, on: bool, inside: AnyElement) -> gpui::Stateful<gpui::Div> {
    use crate::theme as t;
    div()
        .id(id)
        .role(gpui::Role::RadioButton)
        .aria_label(label)
        .flex()
        .flex_1()
        .h(px(40.0))
        .items_center()
        .justify_center()
        .rounded(px(t::radius_sm()))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .map(|d| if on { d.bg(t::rgb(t::SURFACE_HOVER)) } else { d.text_color(t::rgb(t::MUTED)).hover(|s| s.bg(t::rgb(t::NEUTRAL_4))) })
        .child(inside)
}

fn cursor_panel(me: &Person, cx: &mut Context<Client>) -> AnyElement {
    use crate::{theme as t, ui};
    let look = my_look();
    let color = paint_of(me.color(&look));
    let label = |text: &'static str| div().mt_4().mb_2().text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(text);
    let side = SIDES[usize::from(look.size.min(2))];
    let half = |shade: u32| div().flex_1().h_full().bg(gpui::rgb(shade));
    let preview = div()
        .relative()
        .mt_3()
        .h(px(112.0))
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .flex()
        .child(half(0xf4f4f7))
        .child(half(0x1b1c22))
        .child(div().absolute().inset_0().flex().items_center().justify_center().child(div().pr(px(if look.named { side * 1.6 } else { side * 0.6 })).pb(px(side * 0.8)).child(pointer(me, &look))));
    ui::popover("browser-cursor")
        .w(px(320.0))
        .occlude()
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            if !crate::colour_picker::is_open(COLOR_KEY) {
                *PANEL.lock().unwrap() = None;
                cx.notify();
            }
        }))
        .child(ui::popover_title("Your cursor"))
        .child(preview)
        .child(label("Color"))
        .child(crate::channel_look::swatches(COLOR_KEY, look.color.map(cursor_look::hex).as_deref(), true, |_, hex| set_color(hex), cx))
        .child(label("Shape"))
        .child(div().flex().gap_1().children(SHAPES.iter().enumerate().map(|(i, (shape, name))| {
            choice(("browser-cursor-shape", i as u64), name, look.shape == *shape, shape_art(*shape, 24.0, color).into_any_element()).on_click(cx.listener(move |_, _, _, cx| {
                set_look(|l| l.shape = SHAPES[i].0);
                cx.notify();
            }))
        })))
        .child(label("Size"))
        .child(div().flex().gap_1().children(SIZES.iter().enumerate().map(|(i, name)| {
            choice(("browser-cursor-size", i as u64), name, usize::from(look.size) == i, div().child(*name).into_any_element()).on_click(cx.listener(move |_, _, _, cx| {
                set_look(|l| l.size = i as u8);
                cx.notify();
            }))
        })))
        .child(
            div().mt_4().flex().items_center().justify_between().text_size(px(t::TEXT_SM)).child("Show your name").child(ui::switch("browser-cursor-name", look.named).cursor_pointer().on_click(cx.listener(|_, _, _, cx| {
                set_look(|l| l.named = !l.named);
                cx.notify();
            }))),
        )
        .into_any_element()
}

fn close_panel(private: bool, cx: &mut Context<Client>) -> AnyElement {
    use crate::ui;
    let close = |_: &mut Client, cx: &mut Context<Client>| {
        *PANEL.lock().unwrap() = None;
        cx.notify();
    };
    ui::popover("browser-close")
        .w(px(300.0))
        .occlude()
        .on_mouse_down_out(cx.listener(move |this, _, _, cx| close(this, cx)))
        .child(ui::popover_title("Close the browser"))
        .child(ui::popover_description(if private { "Your tabs and sign-ins are saved for next time." } else { "Closes it for everyone in the channel and deletes everything in it." }))
        .child(
            div()
                .mt_4()
                .flex()
                .justify_end()
                .gap_2()
                .child(ui::button("browser-close-no", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_release(cx.listener(move |this, _, _, cx| close(this, cx))))
                .child(ui::button("browser-close-yes", ui::Tone::Danger, ui::Size::Small).child("Close").on_release(cx.listener(move |this, _, _, cx| {
                    let _ = this.call_server().1.send(Command::CloseBrowser);
                    close(this, cx);
                }))),
        )
        .into_any_element()
}

fn clear_panel(host: u32, track: u8, cx: &mut Context<Client>) -> AnyElement {
    use crate::ui;
    let close = |_: &mut Client, cx: &mut Context<Client>| {
        *PANEL.lock().unwrap() = None;
        cx.notify();
    };
    ui::popover("browser-clear")
        .w(px(300.0))
        .occlude()
        .on_mouse_down_out(cx.listener(move |this, _, _, cx| close(this, cx)))
        .child(ui::popover_title("Clear browsing data"))
        .child(ui::popover_description("Cookies, cache and site data. Signs the browser out of every site."))
        .child(
            div()
                .mt_4()
                .flex()
                .justify_end()
                .gap_2()
                .child(ui::button("browser-clear-no", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_release(cx.listener(move |this, _, _, cx| close(this, cx))))
                .child(ui::button("browser-clear-yes", ui::Tone::Danger, ui::Size::Small).child("Clear").on_release(cx.listener(move |this, _, _, cx| {
                    act(host, track, (0, 0), &Action::ClearData);
                    close(this, cx);
                }))),
        )
        .into_any_element()
}

fn people_panel(role: &Role, cx: &mut Context<Client>) -> AnyElement {
    use crate::{theme as t, ui};
    let row = |face: Option<AnyElement>, name: String, end: AnyElement| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_h(px(36.0))
            .text_size(px(t::TEXT_SM))
            .children(face)
            .child(div().flex_1().min_w(px(0.0)).truncate().child(name))
            .child(div().flex_none().child(end))
    };
    let switch = |id: gpui::ElementId, on: bool, command: Command, cx: &mut Context<Client>| {
        ui::switch(id, on)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                let _ = this.call_server().1.send(command.clone());
                cx.notify();
            }))
            .into_any_element()
    };
    let everyone = switch("browser-everyone".into(), role.everyone, Command::ShareBrowser(!role.everyone), cx);
    let people: Vec<AnyElement> = role
        .others
        .iter()
        .map(|o| {
            let face = ui::avatar_for(&o.who.name, o.who.worn.as_deref(), o.who.picture.clone(), 24.0).into_any_element();
            let end = if o.kept_out {
                div().text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(tr("Can't join browsers")).into_any_element()
            } else {
                switch(gpui::ElementId::Name(format!("browser-let-{}", o.id).into()), o.uses, Command::LetIntoBrowser { user: o.id.clone(), on: !o.uses }, cx)
            };
            row(Some(face), o.who.name.clone(), end).into_any_element()
        })
        .collect();
    ui::popover("browser-people")
        .w(px(300.0))
        .occlude()
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            *PANEL.lock().unwrap() = None;
            cx.notify();
        }))
        .child(ui::popover_title(tr("Who can use it")))
        .child(div().mt_2().child(row(None, tr("Everyone here").into(), everyone)))
        .when(people.is_empty(), |d| d.child(ui::popover_description(tr("You're the only one in the call."))))
        .child(div().id("browser-people-list").max_h(px(260.0)).overflow_y_scroll().children(people))
        .into_any_element()
}

// Someone else in the call, for the owner of a private browser to let in or take out.
pub struct Other {
    pub id: String,
    pub who: Person,
    pub uses: bool,
    pub kept_out: bool,
}

// What the one looking at it may do with the browser itself.
pub struct Role {
    pub private: bool,
    pub mine: bool,
    pub everyone: bool,
    pub may_close: bool,
    pub others: Vec<Other>,
}

pub fn bar(host: u32, track: u8, me: Person, here: Vec<Person>, role: Role, cx: &mut Context<Client>) -> AnyElement {
    use crate::icons;
    let Some(field) = &FIELD.with(|f| f.borrow().clone()) else { return div().into_any_element() };
    let page = page_of(host);
    let button = |id: &'static str, icon: &'static str, label: &'static str, action: Action| round_button(id, icon, label).on_click(move |_, _, _| act(host, track, (0, 0), &action));
    let handle = field.read(cx).focus_handle.clone();
    let typing = FIELD_FOCUSED.with(|f| f.get());
    if !typing {
        crate::composer::Composer::sync(field, &page.url, cx);
    }
    field.update(cx, |f, _| {
        f.on_enter = Some(std::rc::Rc::new(move |typed: &str| {
            if let Some(url) = si::address(typed) {
                act(host, track, (0, 0), &Action::Goto(url));
            }
        }));
    });
    let open = |id: &'static str, icon: &'static str, label: &'static str, panel: Panel, cx: &mut Context<Client>| {
        round_button(id, icon, label).on_click(cx.listener(move |_, _, _, cx| {
            let mut held = PANEL.lock().unwrap();
            *held = (*held != Some(panel)).then_some(panel);
            cx.notify();
        }))
    };
    let shown = *PANEL.lock().unwrap();
    let panel = shown.map(|p| match p {
        Panel::Cursor => cursor_panel(&me, cx),
        Panel::Clear => clear_panel(host, track, cx),
        Panel::Close => close_panel(role.private, cx),
        Panel::People => people_panel(&role, cx),
    });
    let tabs = strip(host, track, &page, handle.clone());
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .pb(px(8.0))
        .child(canvas(|_, _, _| {}, move |_, _, window, _| FIELD_FOCUSED.with(|f| f.set(handle.is_focused(window)))).size_0())
        .child(div().flex().items_center().gap_2().child(div().flex_1().min_w(px(0.0)).child(tabs)).child(faces(&here, 22.0, crate::theme::SURFACE)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(button("browser-back", icons::CARET_LEFT_BOLD, "Back", Action::Back))
                .child(button("browser-forward", icons::CARET_RIGHT_BOLD, "Forward", Action::Forward))
                .child(button("browser-reload", icons::ARROWS_CLOCKWISE_BOLD, "Reload", Action::Reload))
                .child(div().flex_1().min_w(px(120.0)).child(field.clone()))
                .child(open("browser-look", icons::PALETTE_FILL, "Your cursor", Panel::Cursor, cx))
                .children((role.mine || !role.private).then(|| open("browser-clear-data", icons::TRASH_SIMPLE_BOLD, "Clear browsing data", Panel::Clear, cx)))
                .children(role.mine.then(|| open("browser-people-open", icons::USERS_THREE_FILL, tr("Who can use it"), Panel::People, cx)))
                .children((role.mine || !role.private && role.may_close).then(|| open("browser-close-all", icons::X_BOLD, "Close the browser", Panel::Close, cx))),
        )
        .children(panel.map(|p| gpui::deferred(div().absolute().right_0().top_full().child(p)).with_priority(2)))
        .into_any_element()
}

thread_local! {
    static FIELD: std::cell::RefCell<Option<gpui::Entity<crate::composer::Composer>>> = const { std::cell::RefCell::new(None) };
    static FIELD_FOCUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_shortcuts_work_on_the_shared_tabs() {
        let site = Site { url: String::new(), tabs: vec![(4, String::new()), (9, String::new())], at: 9 };
        let key = |k: &'static str| tab_key(&gpui::Keystroke::parse(k).unwrap(), &site);
        assert_eq!((key("ctrl-t"), key("ctrl-w")), (Some(Action::NewTab), Some(Action::CloseTab(9))));
        assert_eq!((key("ctrl-tab"), key("ctrl-shift-tab")), (Some(Action::ShowTab(4)), Some(Action::ShowTab(4))));
        assert_eq!((key("t"), key("ctrl-alt-t")), (None, None));
    }

    #[test]
    fn a_pointer_maps_into_the_letterboxed_picture() {
        *AREA.lock().unwrap() = Some(Bounds { origin: point(px(100.0), px(50.0)), size: gpui::size(px(800.0), px(600.0)) });
        let hd = (1600, 900);
        assert_eq!(on_page(point(px(100.0), px(125.0)), hd, false), Some((0, 0)));
        assert_eq!(on_page(point(px(900.0), px(575.0)), hd, false), Some((65535, 65535)));
        assert_eq!(on_page(point(px(500.0), px(60.0)), hd, false), None);
        assert_eq!(on_page(point(px(500.0), px(60.0)), hd, true), Some((32767, 0)));
    }
}
