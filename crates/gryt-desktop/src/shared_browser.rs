use gryt_core::lang::{Msg, msg, tr};
use gryt_core::{trf, trn};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Bounds, Context, Pixels, canvas, div, point, prelude::*, px};
use gryt_core::browser_icons::Icons;
use gryt_core::channel_browser::{Access, Can, ChannelBrowser, TRACK, sound_track};
use gryt_core::page_list::Point;
use gryt_core::session::Command;
use gryt_core::cursor_look::{self, CursorLook, Doing, SHAPES, SIZES};
use gryt_core::shared_input::{self as si, Action, Blob, Button, Head, Inbox, Joiner, Outbox};

use crate::Client;
use crate::cursors::{self, Drawn, Ground, Person, Touched, paint_of, pointer, shape_art};
use crate::ui::Release;

// The new tab is laid out from the top of its middle, so places there are counted from that. Pixels each way before it's enlarged.
const NEW_TAB_SPAN: f32 = 3000.0;
// A page may only reach a clipboard or open a file picker for someone who just acted on it.
const ASKED_FOR: Duration = Duration::from_secs(5);
const MAX_FILE: u64 = 100 * 1024 * 1024;

#[derive(Clone, Default)]
struct Site {
    url: String,
    tabs: Vec<Tab>,
    at: u32,
    // The tab the picture is of, and who looks at another one on their own.
    streamed: u32,
    looks: HashMap<u32, u32>,
    // Whose pointer is on the page, what it looks like there, and the link under it.
    over: (u32, u8, String),
    // What the server measured in the last second, and what a page couldn't fetch.
    stats: Vec<u32>,
    trouble: (u32, String),
}

#[derive(Clone, Default)]
pub struct Tab {
    pub id: u32,
    pub title: String,
    pub icon: u16,
    pub playing: bool,
    // None from a server too old to mute or move one.
    pub muted: Option<bool>,
    pub loading: bool,
}

impl Tab {
    fn read(v: &serde_json::Value) -> Option<Tab> {
        let number = |i: usize| v[i].as_u64().unwrap_or(0) as u32;
        Some(Tab { id: v[0].as_u64()? as u32, title: v[1].as_str()?.into(), icon: number(2) as u16, playing: number(3) != 0, muted: v[5].as_u64().map(|m| m != 0), loading: false })
    }

    fn of(t: &gryt_core::tab_book::Leaf) -> Tab {
        Tab { id: t.id, title: t.title.clone(), icon: t.icon, playing: t.playing, muted: Some(t.muted), loading: t.loading }
    }

    fn name(&self) -> String {
        if self.title.is_empty() { tr("New tab").into() } else { self.title.clone() }
    }
}

impl Site {
    fn is_empty_tab(&self) -> bool {
        !self.tabs.is_empty() && self.url.is_empty() && self.shown().is_none_or(|t| t.title.is_empty())
    }

    fn shown(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == self.at)
    }
}

// Somewhere this browser has been since the app started, to go back to from an empty tab.
#[derive(Clone)]
struct Visited {
    url: String,
    title: String,
    icon: u16,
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
    Menu(String),
    Choose { host: u32, id: u32, multiple: bool },
}

enum Picked {
    Path(std::path::PathBuf),
    Bytes(String, Vec<u8>),
}

#[derive(Default)]
struct Room {
    pages: HashMap<u32, Site>,
    icons: Icons,
    pictures: HashMap<u16, std::sync::Arc<gpui::Image>>,
    visited: Vec<Visited>,
    out: HashMap<u32, Outbox>,
    moved: Option<(u32, u8, (u16, u16))>,
    doing: Doing,
    sent_at: Option<Instant>,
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
    match head.kind {
        si::MOVE => {
            let at = (f32::from(head.x) / 65535.0, f32::from(head.y) / 65535.0);
            let age = crate::video_receive::server_now_us().wrapping_sub(head.seq) as i32 as i64;
            let Some(gap) = cursors::heard(sender, head.to, at, head.seq, body) else { return };
            room(|r| {
                if r.ages.len() < 20_000 {
                    r.ages.push(age);
                    r.gaps.push(gap.as_micros() as u64);
                }
            });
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
        si::STATE if head.x > 0 => {
            let png = room(|r| (r.pages.contains_key(&sender) && r.icons.take(&head, body)).then(|| r.icons.get(head.seq as u16).map(<[u8]>::to_vec)).flatten());
            if let Some(png) = png {
                std::thread::spawn(move || {
                    let picture = crate::images::local(&png);
                    room(|r| r.pictures.insert(head.seq as u16, picture));
                    crate::wake();
                });
            }
        }
        si::STATE => {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else { return };
            let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            let page = Site { url: text("url"), tabs: v["tabs"].as_array().into_iter().flatten().filter_map(Tab::read).take(40).collect(), at: v["at"].as_u64().unwrap_or(0) as u32, streamed: v["at"].as_u64().unwrap_or(0) as u32, looks: v["looks"].as_array().into_iter().flatten().filter_map(|l| Some((l[0].as_u64()? as u32, l[1].as_u64()? as u32))).collect(), stats: v["stats"].as_array().into_iter().flatten().filter_map(|n| n.as_u64().map(|n| n as u32)).collect(), trouble: (v["trouble"][0].as_u64().unwrap_or(0) as u32, v["trouble"][1].as_str().unwrap_or_default().into()), over: (v["over"][0].as_u64().unwrap_or(0) as u32, v["over"][1].as_u64().unwrap_or(0) as u8, v["over"][2].as_str().unwrap_or_default().into()) };
            room(|r| {
                visit(&mut r.visited, &page);
                r.pages.insert(sender, page);
            });

            crate::wake();
        }
        _ => {}
    }
}

fn visit(all: &mut Vec<Visited>, page: &Site) {
    let Some(tab) = page.shown().filter(|t| !t.title.is_empty() && page.url.starts_with("http")) else { return };
    let site = |url: &str| url.split('/').nth(2).unwrap_or_default().to_string();
    all.retain(|v| site(&v.url) != site(&page.url));
    all.insert(0, Visited { url: page.url.clone(), title: tab.title.clone(), icon: tab.icon });
    all.truncate(6);
}

fn from_page(host: u32, action: Action) {
    let todo = match action {
        Action::Choose { id, multiple } => Some(Todo::Choose { host, id, multiple }),
        Action::Part { what: what @ (Blob::Copied | Blob::Note | Blob::Menu), last, bytes } => {
            let whole = JOINER.lock().unwrap().get_or_insert_with(Default::default).take(host, what, last, &bytes);
            whole.and_then(|w| String::from_utf8(w).ok()).map(|t| match what {
                Blob::Copied => Todo::Copy(t),
                Blob::Menu => Todo::Menu(t),
                _ => Todo::Note(t.chars().take(160).collect()),
            })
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

// A new connection to the call. What the browser shows is still the same, and so is what's waiting to be done in it.
pub fn reset() {
    cursors::clear();
    room(|r| {
        let old = std::mem::take(r);
        (r.pages, r.icons, r.pictures, r.visited) = (old.pages, old.icons, old.pictures, old.visited);
        r.out = old.out.into_iter().map(|(host, o)| (host, o.again())).collect();
    });
    *INBOXES.lock().unwrap() = None;
    *JOINER.lock().unwrap() = None;
}

pub fn forget(sender: u32) {
    cursors::forget(sender);
    room(|r| {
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
    Some(si::write(Head { kind: si::MOVE, track, to, seq: crate::video_receive::server_now_us(), x, y }, &r.doing.write(my_look())))
}

pub fn moved(host: u32, track: u8, at: (u16, u16)) {
    let send = room(|r| {
        r.doing.new_tab = r.pages.get(&host).is_some_and(Site::is_empty_tab);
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

// Whether this person may do this in the browser that's open.
pub fn may(what: Can) -> bool {
    SERVER.lock().unwrap().as_ref().is_none_or(|(b, _)| b.may(&me_there(), what))
}

pub fn say(text: &str) {
    room(|r| r.todo.push(Todo::Note(text.into())));
    crate::wake();
}

fn refused() {
    static SAID: Mutex<Option<Instant>> = Mutex::new(None);
    let mut said = SAID.lock().unwrap();
    if said.is_none_or(|t| t.elapsed() > ASKED_FOR) {
        *said = Some(Instant::now());
        room(|r| r.todo.push(Todo::Note(tr("You don't have permission to do that in this browser.").into())));
        crate::wake();
    }
}

// Told right away, and not when the next place is due.
fn press(host: u32, track: u8, at: (u16, u16), down: bool) {
    if NOT_YOURS.lock().unwrap().is_some() {
        return;
    }
    room(|r| {
        if down { r.doing.press() } else { r.doing.held = false }
        r.sent_at = None;
    });
    moved(host, track, at);
}

pub fn act(host: u32, track: u8, at: (u16, u16), action: &Action) {
    told(host, track, at, action);
}

// The number it went to the server with. None when it wasn't sent.
fn told(host: u32, track: u8, at: (u16, u16), action: &Action) -> Option<u32> {
    if NOT_YOURS.lock().unwrap().is_some() {
        if !matches!(action, Action::Up { .. } | Action::KeyUp { .. } | Action::Wheel { .. }) {
            held_back();
        }
        return None;
    }
    if !may(action.needs()) {
        if !matches!(action, Action::Up { .. } | Action::KeyUp { .. } | Action::Wheel { .. }) {
            refused();
        }
        return None;
    }
    if let Action::Down { .. } | Action::Up { .. } = action {
        press(host, track, at, matches!(action, Action::Down { .. }));
    }
    let own = match action {
        Action::ShowTab(id) if drawing() => {
            *CHOSEN.lock().unwrap() = Some((*id, Instant::now()));
            Some(Action::Look(*id))
        }
        _ => None,
    };
    let action = own.as_ref().unwrap_or(action);
    let send = room(|r| {
        if matches!(action, Action::Down { .. } | Action::KeyDown { .. } | Action::Copy { .. } | Action::Tab { .. }) {
            r.asked = Some((host, Instant::now()));
        }
        let out = r.out.entry(host).or_default();
        out.push(host, track, at, action, Instant::now()).map(|b| (out.last(), b))
    });
    send.map(|(seq, b)| {
        crate::video_receive::request(b);
        seq
    })
}

pub fn give(to: u32, track: u8, what: Blob, bytes: &[u8]) -> bool {
    room(|r| r.out.entry(to).or_default().push_blob(to, track, what, bytes, Instant::now()))
}

// The server's figures for the debug panel: none before it has sent any, or from an older one.
pub fn figures(host: u32) -> Option<([u32; 11], u32, String)> {
    let page = page_of(host);
    Some((page.stats.try_into().ok()?, page.trouble.0, page.trouble.1))
}

fn page_of(host: u32) -> Site {
    let mut site = room(|r| r.pages.get(&host).cloned().unwrap_or_default());
    if let Some(tab) = own_tab(&site).filter(|_| drawing()) {
        site.at = tab;
        if tab != site.streamed {
            site.url = crate::drawn_page::url(host, tab);
        }
        if let Some(b) = crate::tab_book::of(host) {
            let me = ME.lock().unwrap().clone();
            if let Some(group) = crate::tab_book::group_at(host, &b, tab) {
                let new = site.tabs.iter().find(|t| t.id == tab).filter(|_| b.group_of(tab).is_none()).cloned();
                if new.is_none() {
                    crate::tab_book::seen(host, group, tab);
                }
                site.tabs = b.mine(&me, group).into_iter().map(Tab::of).chain(new).collect();
            }
            if site.url.is_empty() {
                site.url = b.tabs.iter().find(|t| t.id == tab).map(|t| t.url.clone()).unwrap_or_default();
            }
        }
        let silenced = SILENCED.lock().unwrap();
        for t in site.tabs.iter_mut().filter(|t| silenced.contains(&(host, t.id))) {
            t.muted = Some(true);
        }
    }
    site
}

fn drawing() -> bool {
    crate::drawn_page::ON.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn me() -> u32 {
    crate::video_receive::sender_of(&ME.lock().unwrap()).unwrap_or(0)
}

// This person, as the server names them.
pub fn me_there() -> String {
    ME.lock().unwrap().clone()
}

// Who looks at which tab, this person at the one they just chose.
pub fn looks_in(host: u32) -> HashMap<u32, u32> {
    let site = room(|r| r.pages.get(&host).cloned().unwrap_or_default());
    let mut looks = site.looks.clone();
    looks.extend(own_tab(&site).map(|t| (me(), t)));
    looks
}

pub fn show_tab(host: u32, track: u8, id: u32) {
    act(host, track, (0, 0), &Action::ShowTab(id));
}

// The tab this person just chose, until the server says so too.
static CHOSEN: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
const ANSWERS: Duration = Duration::from_secs(1);
const SAY_AGAIN: Duration = Duration::from_secs(3);

fn own_tab(site: &Site) -> Option<u32> {
    let chosen = CHOSEN.lock().unwrap().filter(|(_, at)| at.elapsed() < ANSWERS).map(|(id, _)| id);
    chosen.or(site.looks.get(&me()).copied()).filter(|id| site.tabs.iter().any(|t| t.id == *id))
}

// The tabs this person doesn't want to hear, each with the browser it's in.
static SILENCED: Mutex<BTreeSet<(u32, u32)>> = Mutex::new(BTreeSet::new());

// The tracks this person hears: each tab's own, or the one with every tab in it.
pub fn sounds_of(host: u32) -> Vec<u8> {
    let site = page_of(host);
    if !drawing() || !site.looks.contains_key(&me()) {
        return vec![TRACK];
    }
    // Those in other groups are heard too, but not the ones this person closed.
    let open: Vec<Tab> = match crate::tab_book::of(host) {
        Some(b) => b.groups.iter().flat_map(|g| b.mine(&me_there(), g.id)).map(Tab::of).collect(),
        None => site.tabs,
    };
    let silenced = SILENCED.lock().unwrap();
    // A film with its own sound is heard already.
    let own = crate::film::heard();
    open.iter().filter(|t| !silenced.contains(&(host, t.id)) && !own.iter().any(|(tab, ..)| *tab == t.id)).map(|t| sound_track(t.id)).collect()
}

// The tab whose films may play their own sound: the one that's drawn, unless it's muted.
pub fn loud_tab(host: u32) -> u32 {
    let site = page_of(host);
    site.tabs.iter().find(|t| t.id == site.at && t.muted != Some(true) && t.id == crate::drawn_page::tab()).map_or(0, |t| t.id)
}

// The same, for a packet that came from somebody. None when that isn't the shared browser.
pub fn sounds_from(user: &str) -> Option<Vec<u8>> {
    let host = crate::video_receive::sender_of(user)?;
    room(|r| r.pages.contains_key(&host)).then(|| sounds_of(host))
}

// Whoever has tabs of their own mutes one for themselves. The picture has one sound, so there it's for everyone.
pub fn mute_tab(host: u32, track: u8, id: u32, on: bool) {
    if page_of(host).tabs.iter().any(|t| t.id == id && t.muted == Some(true)) || sounds_of(host) == [TRACK] {
        act(host, track, (0, 0), &Action::MuteTab { id, on });
    }
    let mut silenced = SILENCED.lock().unwrap();
    if on && drawing() { silenced.insert((host, id)) } else { silenced.remove(&(host, id)) };
}

// Everybody is sent every sound until they say what they don't want. It's said again now and then, as it can get lost.
pub fn pick_sound(host: u32, inside: bool) {
    static SAID: Mutex<Option<(Vec<(u8, bool)>, Instant)>> = Mutex::new(None);
    let (heard, tabs) = (sounds_of(host), room(|r| r.pages.get(&host).map(|p| p.tabs.clone())).unwrap_or_default());
    let want: Vec<(u8, bool)> = std::iter::once(TRACK).chain(tabs.iter().map(|t| sound_track(t.id))).map(|t| (t, inside && heard.contains(&t))).collect();
    let mut said = SAID.lock().unwrap();
    if said.as_ref().is_some_and(|(w, at)| *w == want && at.elapsed() < SAY_AGAIN) {
        return;
    }
    want.iter().for_each(|(track, on)| crate::video_receive::hear(host, *track, *on));
    *said = Some((want, Instant::now()));
}

// Which tab each of the others is in.
fn tab_of(site: &Site, who: u32) -> u32 {
    site.looks.get(&who).copied().unwrap_or(site.streamed)
}

// Whoever draws the page has a tab of their own, and whoever watches the picture has the one it's of.
fn take_seat(host: u32, track: u8, site: &Site) {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    // A new connection is somebody new to the server, so the tab from before is asked for again.
    static LAST: Mutex<(u32, u32)> = Mutex::new((0, 0));
    if let Some(tab) = site.looks.get(&me()) {
        *LAST.lock().unwrap() = (host, *tab);
    }
    let want = match (drawing(), site.looks.contains_key(&me())) {
        (true, false) if site.streamed != 0 => {
            let (at, tab) = *LAST.lock().unwrap();
            if at == host && site.tabs.iter().any(|t| t.id == tab) { tab } else { site.streamed }
        }
        (false, true) => 0,
        _ => return,
    };
    let mut asked = ASKED.lock().unwrap();
    if asked.is_none_or(|at| at.elapsed() > ANSWERS) {
        *asked = Some(Instant::now());
        act(host, track, (0, 0), &Action::Look(want));
        crate::drawn_page::tell_again();
    }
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
    // Where it's seen here, as with a real mouse.
    let at = crate::page_engine::spot_there(((number(1) * 65535.0) as u16, (number(2) * 65535.0) as u16));
    match words.first().copied() {
        Some("move") => moved(host, 1, at),
        Some("scroll") => crate::drawn_page::jump(number(1) as f32),
        Some("click") => {
            moved(host, 1, at);
            act(host, 1, at, &Action::Down { button: Button::Left, clicks: 1, mods: 0 });
            act(host, 1, at, &Action::Up { button: Button::Left, clicks: 1, mods: 0 });
        }
        Some("right") => {
            if let Some(a) = *AREA.lock().unwrap() {
                crate::browser_page_menu::pressed(a.origin + point(a.size.width * number(1) as f32, a.size.height * number(2) as f32));
            }
            moved(host, 1, at);
            act(host, 1, at, &Action::Down { button: Button::Right, clicks: 1, mods: 0 });
            act(host, 1, at, &Action::Up { button: Button::Right, clicks: 1, mods: 0 });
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
            if let Some((_, commands)) = SERVER.lock().unwrap().clone() {
                let access = Access::ALL[words.get(1).and_then(|w| w.parse::<usize>().ok()).unwrap_or(0).min(2)];
                let _ = commands.send(Command::ShowBrowser { host: host_id(), user: words.get(2).map(|u| u.to_string()), access });
            }
        }
        Some(word @ ("choose" | "open" | "join" | "agree" | "leave" | "close")) => {
            let Some((b, commands)) = SERVER.lock().unwrap().clone() else { return json!({ "error": "no browser on this server" }) };
            match word {
                "choose" => choose(),
                "open" => start(words.get(1) == Some(&"private")),
                "agree" => go_on(&commands),
                "join" => join(&b),
                "leave" => leave(&b),
                _ => drop(commands.send(Command::CloseBrowser { host: b.host.clone() })),
            }
            crate::wake();
        }
        Some("newtab") => act(host, 1, (0, 0), &Action::NewTab),
        Some("closetab") => act(host, 1, (0, 0), &Action::CloseTab(number(1) as u32)),
        Some("tab") => act(host, 1, (0, 0), &Action::ShowTab(number(1) as u32)),
        Some("wish") => {
            if let Ok(w) = serde_json::from_str(line.trim_start().trim_start_matches("wish ")) {
                act(host, 1, (0, 0), &Action::Wish(w));
            }
        }
        Some("cleardata") => act(host, 1, (0, 0), &Action::ClearData),
        Some("look") => set_look(|l| *l = CursorLook::from_json(&serde_json::from_str(line.trim_start().trim_start_matches("look ")).unwrap_or_default())),
        Some("panel") => {
            *PANEL.lock().unwrap() = words.get(1).map(|w| match *w { "history" => Panel::History, "clear" => Panel::Clear, "menu" => Panel::Menu, "people" => Panel::People, "close" => Panel::Close, _ => Panel::Cursor });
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
    let book = crate::tab_book::of(host);
    room(|r| {
        let mut ages = r.ages.clone();
        let mut gaps: Vec<i64> = r.gaps.iter().map(|g| *g as i64).collect();
        json!({
            "host": host,
            "copied": copied,
            "url": r.pages.get(&host).map(|p| p.url.clone()),
            "server": SERVER.lock().unwrap().as_ref().map(|(b, _)| json!({ "available": b.available, "channel": b.channel, "live": b.live, "here": b.here, "users": b.users, "keptOut": b.kept_out, "hiddenFrom": b.hidden_from, "asking": b.asking, "host": b.host })),
            "tabs": r.pages.get(&host).map(|p| p.tabs.iter().map(|t| json!([t.id, t.title, t.icon, t.playing])).collect::<Vec<_>>()),
            "book": book,
            "icons": r.pictures.len(),
            "heardOnly": SERVER.lock().unwrap().as_ref().map(|(b, _)| crate::video_receive::heard_only(&b.host, TRACK)),
            "at": r.pages.get(&host).map(|p| p.at), "looks": r.pages.get(&host).map(|p| p.looks.clone()), "me": crate::video_receive::sender_of(&ME.lock().unwrap()),
            "cursors": cursors::known().into_iter().map(|(id, at, ago)| json!({ "sender": id, "who": crate::video_receive::user_of(id), "x": at.0, "y": at.1, "agoMs": ago.as_millis() as u64 })).collect::<Vec<_>>(),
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

// The window a drawn page was laid out in, which every place on it is counted from.
static VIEW: Mutex<Option<(u32, u32)>> = Mutex::new(None);

fn picture_of(underlay: u64) -> (u32, u32) {
    if let Some(view) = *VIEW.lock().unwrap() {
        return view;
    }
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
    let to = crate::video_receive::user_of(page.host).ok_or(tr("The shared browser has left."))?;
    let mut sent = vec![];
    for f in files {
        let (name, bytes) = match f {
            Picked::Bytes(name, bytes) => (name, bytes),
            Picked::Path(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_FILE) {
                    return Err(trf!("{name} is over 100 MB.", name));
                }
                let bytes = std::fs::read(&path).map_err(|_| trf!("{name} couldn't be read.", name))?;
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

pub fn paste(this: gpui::WeakEntity<Client>, page: Page, site: (String, String), cx: &mut gpui::App) {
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
        cx.spawn(async move |cx| toast(&this, cx, tr("That's too much text to paste at once.").into())).detach();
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
            Todo::Menu(text) => crate::browser_page_menu::open(&text),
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
            let (n, at) = (site.tabs.len(), site.tabs.iter().position(|t| t.id == site.at)?);
            Some(Action::ShowTab(site.tabs[(at + if k.modifiers.shift { n - 1 } else { 1 }) % n].id))
        }
        _ => None,
    }
}

// Since when the page has been fine without the video. Scrolling past one shouldn't turn it off and on.
static FINE: Mutex<Option<Instant>> = Mutex::new(None);
const FINE_FOR: Duration = Duration::from_secs(3);

// The video is of one tab, and no use in another.
fn video_for(page: Option<&gryt_core::page_list::Page>, streamed: bool) {
    let mut fine = FINE.lock().unwrap();
    if page.is_none_or(|p| streamed && p.needs_video(crate::drawn_page::scrolled())) {
        *fine = None;
        return crate::video_receive::set_drawn(&host_id(), false);
    }
    if fine.is_none() {
        // A page that stands still isn't drawn again by itself.
        std::thread::spawn(|| {
            std::thread::sleep(FINE_FOR);
            crate::wake();
        });
    }
    if fine.get_or_insert_with(Instant::now).elapsed() >= FINE_FOR {
        crate::video_receive::set_drawn(&host_id(), true);
    }
}

// The page isn't on screen any more. Whatever shows the browser now shows the video.
pub fn no_longer_drawn() {
    video_for(None, true);
}

fn focus(cx: &mut gpui::App) -> gpui::FocusHandle {
    FOCUS.with(|f| f.borrow_mut().get_or_insert_with(|| cx.focus_handle()).clone())
}

pub fn surface(page: Page, people: HashMap<u32, Person>, site: (String, String), cx: &mut Context<Client>) -> AnyElement {
    let Page { host, track, underlay } = page;
    run_todo(page, &site, cx);
    let (this, pasting, drawn_from) = (cx.weak_entity(), site.clone(), site.clone());
    let shared = page_of(host);
    take_seat(host, track, &shared);
    let page_drawn = crate::drawn_page::live(host, shared.at, &site).map(|p| crate::page_engine::dress(p, (host, shared.at), &site, cx.text_system()));
    video_for(page_drawn.as_deref(), shared.at == shared.streamed);
    *VIEW.lock().unwrap() = page_drawn.as_ref().map(|p| (p.view[0] as u32, p.view[1] as u32)).filter(|v| v.0 > 0 && v.1 > 0);
    let over = page_drawn.as_ref().map_or(shared.over.clone(), |p| p.over.clone());
    let over = (me() == over.0).then_some((over.1, over.2));
    if let Some([x, y]) = page_drawn.as_ref().and_then(|_| crate::drawn_page::news(Instant::now())).map(crate::page_engine::place_there) {
        act(host, track, (0, 0), &Action::Place { x: x as u32, y: y as u32 });
    }
    while let Some((id, [x, y])) = page_drawn.as_ref().and_then(|_| crate::drawn_page::box_news(Instant::now())) {
        let [x, y] = crate::page_engine::box_there(id, [x, y]);
        act(host, track, (0, 0), &Action::Box { id, x: x as u32, y: y as u32 });
    }
    if let Some(area) = page_drawn.as_ref().and_then(|_| *AREA.lock().unwrap()) {
        let (tall, soon) = crate::drawn_page::tall_news((f32::from(area.size.width), f32::from(area.size.height)), Instant::now());
        if let Some(h) = tall {
            act(host, track, (0, 0), &Action::Tall(h));
        }
        if soon {
            crate::redraw_at(Some((crate::now_ms() + 260) as f64));
        }
    }
    let on_wheel = page_drawn.clone();
    let on_key = page_drawn.clone();
    let handle = focus(cx);
    let on_click = handle.clone();
    // Shown before the server has heard of it.
    let here = page_drawn.clone();
    let point_at = move |at: Option<(u16, u16)>, down: bool, window: &mut gpui::Window| {
        let spot = at.map(|at| ((f32::from(at.0) / 65535.0, f32::from(at.1) / 65535.0), down));
        if here.as_ref().is_some_and(|p| crate::drawn_page::point_at(p, spot)) {
            window.refresh();
        }
    };
    let (on_move, on_press, on_lift, on_leave) = (point_at.clone(), point_at.clone(), point_at.clone(), point_at);
    let pressing = page_drawn.clone();
    let press = move |e: &gpui::MouseDownEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
        on_press(on_page(e.position, picture_of(underlay), false), true, window);
        cx.stop_propagation();
        window.focus(&on_click, cx);
        crate::browser_page_menu::pressed(e.position);
        if let (Some(button), Some(at)) = (button_of(e.button), on_page(e.position, picture_of(underlay), false)) {
            let sent = told(host, track, crate::page_engine::spot_there(at), &Action::Down { button, clicks: e.click_count.clamp(1, 3) as u8, mods: mods_of(&e.modifiers) });
            if let Some((page, seq)) = pressing.as_ref().zip(sent) {
                crate::typed::pressed(host, page, seq, Instant::now());
            }
        }
    };
    let lift = move |e: &gpui::MouseUpEvent, window: &mut gpui::Window, _: &mut gpui::App| {
        on_lift(on_page(e.position, picture_of(underlay), false), false, window);
        if let (Some(button), Some(at)) = (button_of(e.button), on_page(e.position, picture_of(underlay), true)) {
            act(host, track, crate::page_engine::spot_there(at), &Action::Up { button, clicks: e.click_count.clamp(1, 3) as u8, mods: mods_of(&e.modifiers) });
        }
    };
    let mut d = div()
        .id("shared-browser")
        .absolute()
        .inset_0()
        .track_focus(&handle)
        .cursor(crate::browser_page_menu::pointer_at(page_drawn.as_ref().and_then(|p| crate::drawn_page::my_point(p)), over.as_ref().map_or(0, |o| o.0)))
        .child(
            canvas(
                |b, _, _| {
                    *AREA.lock().unwrap() = Some(b);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_hover(move |on, window, _| {
            if !on {
                on_leave(None, false, window);
            }
        })
        .on_mouse_move(move |e, window, _| {
            on_move(on_page(e.position, picture_of(underlay), false), e.pressed_button.is_some(), window);
            if let Some(at) = on_page(e.position, picture_of(underlay), e.pressed_button.is_some()) {
                moved(host, track, crate::page_engine::spot_there(at));
            }
        })
        .on_scroll(move |e, window, cx| {
            cx.stop_propagation();
            let Some(at) = on_page(e.position, picture_of(underlay), false) else { return };
            let delta = e.delta.pixel_delta(px(40.0));
            if let Some(p) = on_wheel.as_ref().filter(|_| !e.modifiers.control && !e.modifiers.platform) {
                let zoom = f32::from(picture_in(AREA.lock().unwrap().unwrap_or_default(), picture_of(underlay)).size.width) / p.view[0].max(1.0);
                let by = [-f32::from(delta.x) / zoom, -f32::from(delta.y) / zoom];
                if crate::drawn_page::wheel(p, (f32::from(at.0) / 65535.0, f32::from(at.1) / 65535.0), by, matches!(e.delta, gpui::ScrollDelta::Lines(_))) {
                    window.refresh();
                    return;
                }
            }
            let steps = |v: Pixels| (-f32::from(v)).clamp(-32_000.0, 32_000.0) as i16;
            act(host, track, crate::page_engine::spot_there(at), &Action::Wheel { dx: steps(delta.x), dy: steps(delta.y), mods: mods_of(&e.modifiers) });
        })
        .on_key_down(move |e, window, cx| {
            cx.stop_propagation();
            let k = &e.keystroke;
            if crate::page_tools::key(host, track, page_of(host).at, k) {
                window.refresh();
                return;
            }
            if let Some(action) = tab_key(k, &page_of(host)) {
                if matches!(action, Action::CloseTab(id) if is_last(host, id)) {
                    let _ = this.update(cx, |c, cx| exit(c, window, cx));
                    return;
                }
                return match action {
                    Action::CloseTab(id) => crate::tab_book::close(host, track, id),
                    _ => act(host, track, (0, 0), &action),
                };
            }
            match clip_of(k) {
                Some(Clip::Paste) => return paste(this.clone(), page, pasting.clone(), cx),
                Some(clip) => return act(host, track, (0, 0), &Action::Copy { cut: matches!(clip, Clip::Cut) }),
                None => {}
            }
            let text = k.key_char.clone().filter(|_| !k.modifiers.control && !k.modifiers.platform).unwrap_or_default();
            let mac = cfg!(target_os = "macos");
            let (word, control, odd) = if mac { (k.modifiers.alt, k.modifiers.platform, k.modifiers.control) } else { (k.modifiers.control, k.modifiers.control, k.modifiers.platform || k.modifiers.alt && text.is_empty()) };
            let mods = crate::typed::Mods { shift: k.modifiers.shift, word: word && text.is_empty(), control, other: odd };
            let sent = told(host, track, (0, 0), &Action::KeyDown { key: k.key.clone(), text: text.clone(), mods: mods_of(&k.modifiers) });
            if let Some((page, seq)) = on_key.as_ref().zip(sent) {
                crate::typed::key(host, page, seq, &k.key, &text, mods, Instant::now());
                window.refresh();
            }
        })
        .on_key_up(move |e, _, cx| {
            cx.stop_propagation();
            act(host, track, (0, 0), &Action::KeyUp { key: e.keystroke.key.clone(), mods: mods_of(&e.keystroke.modifiers) });
        });
    for b in [gpui::MouseButton::Left, gpui::MouseButton::Middle, gpui::MouseButton::Right] {
        d = d.on_mouse_down(b, press.clone()).on_mouse_up(b, lift.clone()).on_mouse_up_out(b, lift.clone());
    }
    let link = over.filter(|o| !o.1.is_empty()).map(|o| crate::browser_page_menu::link(o.1));
    let bar = page_drawn.as_ref().and_then(|p| page_bar(p, underlay));
    let drawn = page_drawn.clone().map(|p| crate::drawn_page::view(p, drawn_from, me(), (shared.at == shared.streamed).then_some(underlay), move |b| picture_in(b, picture_of(underlay))));
    // An empty page looks broken, so it says that more is coming.
    let coming = shared.tabs.iter().any(|t| t.id == shared.at && t.loading) && page_drawn.as_ref().is_none_or(|p| p.empty());
    let coming = coming.then(|| div().absolute().inset_0().flex().items_center().justify_center().child(div().p(px(12.0)).rounded_full().bg(crate::theme::rgb(crate::theme::NEUTRAL_2)).child(crate::ui::spinner("browser-page-loading", 28.0))));
    d.children(drawn).children(coming).child(cursors::layer(OnPage { host, underlay, page: page_drawn }, beside(people, &shared))).children(bar).children(link).children(crate::browser_page_menu::menu(page, site, cx)).into_any_element()
}

struct OnPage {
    host: u32,
    underlay: u64,
    page: Option<std::sync::Arc<gryt_core::page_list::Page>>,
}

impl Ground for OnPage {
    fn holds(&self, who: u32, to: u32, doing: Doing) -> bool {
        to == self.host && who != self.host && !doing.new_tab
    }

    fn area(&self, tile: Bounds<Pixels>) -> Bounds<Pixels> {
        picture_in(tile, picture_of(self.underlay))
    }

    // Someone further down the page points at what's there, not at what's in this window.
    fn on_screen(&self, who: u32, at: (f32, f32), size: (f32, f32)) -> (f32, f32) {
        let (x, y) = crate::page_engine::spot_here(who, at);
        let off = self.page.as_ref().map_or([0.0; 2], |p| {
            let (theirs, mine) = (p.place_of(who), crate::drawn_page::scrolled());
            [0, 1].map(|i| (theirs[i] - mine[i]) / p.view[i].max(1.0))
        });
        ((x + off[0]) * size.0, (y + off[1]) * size.1)
    }

    fn under(&self, who: u32, at: (f32, f32), _: gpui::Point<Pixels>) -> Point {
        self.page.as_ref().map_or(Point::Nothing, |p| p.pointed(who, crate::page_engine::spot_here(who, at), crate::drawn_page::gone(p)))
    }

    fn rests(&self, who: u32, at: (f32, f32), down: bool) {
        crate::drawn_page::they_point_at(who, (crate::page_engine::spot_here(who, at), down));
    }

    fn way_to(&self, who: u32) -> Option<Box<dyn Fn()>> {
        let page = self.page.clone()?;
        Some(Box::new(move || crate::drawn_page::go(&page, page.place_of(who))))
    }
}

struct OnNewTab {
    host: u32,
}

impl Ground for OnNewTab {
    fn holds(&self, _: u32, to: u32, doing: Doing) -> bool {
        to == self.host && doing.new_tab
    }

    fn on_screen(&self, _: u32, (x, y): (f32, f32), size: (f32, f32)) -> (f32, f32) {
        let (span, (left, top)) = new_tab_from(size);
        (left + (x - 0.5) * span, top + (y - 0.5) * span)
    }

    fn under(&self, _: u32, _: (f32, f32), spot: gpui::Point<Pixels>) -> Point {
        NEW_TAB_TOUCH.lock().unwrap().iter().rev().find(|(b, _)| b.contains(&spot)).map_or(Point::Nothing, |t| t.1)
    }
}

fn page_bar(page: &std::sync::Arc<gryt_core::page_list::Page>, underlay: u64) -> Option<gpui::Div> {
    let whole = (*AREA.lock().unwrap())?;
    let area = picture_in(whole, picture_of(underlay));
    let zoom = f32::from(area.size.width) / page.view[0].max(1.0);
    let to = page.clone();
    let bar = crate::ui::page_scrollbar("browser-page-bar", f32::from(area.origin.y), f32::from(area.size.height), (page.height - page.view[1]) * zoom, std::rc::Rc::new(move || crate::drawn_page::scrolled()[1] * zoom), std::rc::Rc::new(move |y| crate::drawn_page::put(&to, y / zoom)))?;
    let at = area.origin - whole.origin;
    Some(div().absolute().left(at.x).top(at.y).w(area.size.width - px(2.0)).h(area.size.height).child(bar))
}

// Those who look at the same tab.
fn beside(people: HashMap<u32, Person>, site: &Site) -> HashMap<u32, Person> {
    people.into_iter().filter(|(id, _)| tab_of(site, *id) == site.at).collect()
}

type Commands = tokio::sync::mpsc::UnboundedSender<Command>;

static SERVER: Mutex<Option<(ChannelBrowser, Commands)>> = Mutex::new(None);
// Whoever opens the browser is in it as soon as it has a picture.
static JOIN_WHEN_LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// The browser this person went to, when their channel has more than one.
static PICKED: Mutex<Option<String>> = Mutex::new(None);

// Who the browser that's shown is on this server.
fn host_id() -> String {
    SERVER.lock().unwrap().as_ref().map(|(b, _)| b.host.clone()).unwrap_or_default()
}

pub fn page_url(base: &str, rest: &str) -> String {
    format!("{base}/api/browser/page{rest}{}host={}", if rest.contains('?') { '&' } else { '?' }, host_id())
}

// Out of the one they're in and into this one.
pub fn go_to(st: &mut crate::Shared, host: &str) {
    let Some((b, commands)) = SERVER.lock().unwrap().clone() else { return };
    if b.host != host {
        watch(&b, false);
        *PICKED.lock().unwrap() = Some(host.into());
        changed(st, b, &commands);
    }
    let now = st.state.browser.clone();
    if now.host == host {
        join(&now);
    }
}

fn ask_to_see(b: &ChannelBrowser) {
    if let Some((_, commands)) = SERVER.lock().unwrap().as_ref() {
        let _ = commands.send(Command::AskForBrowser { host: b.host.clone() });
    }
}

pub fn choose() {
    INCOGNITO.store(false, std::sync::atomic::Ordering::Relaxed);
    CHOOSING.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn changed(st: &mut crate::Shared, b: ChannelBrowser, commands: &Commands) {
    use std::sync::atomic::Ordering;
    let b = b.pick(PICKED.lock().unwrap().as_deref(), &st.me, st.in_voice.as_deref());
    let was = std::mem::replace(&mut st.state.browser, b.clone());
    if (&was.host, was.opened) != (&b.host, b.opened) {
        room(|r| (r.pages.clear(), r.visited.clear(), r.out.clear()));
    }
    if !was.host.is_empty() && (was.host != b.host || b.channel != was.channel) {
        crate::share_ui::set_watched(&was.host, TRACK, false);
        *PANEL.lock().unwrap() = None;
    }
    *SERVER.lock().unwrap() = Some((b.clone(), commands.clone()));
    *ME.lock().unwrap() = st.me.clone();
    let owner = b.owner.as_ref().and_then(|o| st.state.members.iter().find(|m| &m.id == o)).map_or(tr("the person who opened it"), |m| m.name.as_str());
    let why = (!b.host.is_empty() && !b.may_use(&st.me)).then(|| if b.owner.is_some() { trf!("Only people {owner} lets in can use this browser.", owner) } else { tr("You don't have permission to use this browser.").into() });
    let mut held = NOT_YOURS.lock().unwrap();
    if held.as_ref().map(|(w, _)| w) != why.as_ref() {
        *held = why.and_then(|w| Some((w, Instant::now().checked_sub(ASKED_FOR * 2)?)));
    }
    drop(held);
    let mine = st.in_voice.as_deref().is_some_and(|v| b.is_open_in(v));
    if mine && b.here.contains(&st.me) && AGREED_TO_OPEN.swap(false, Ordering::Relaxed) {
        AGREED.lock().unwrap().insert(b.opened);
    }
    if mine && b.live && JOIN_WHEN_LIVE.swap(false, Ordering::Relaxed) && AGREED.lock().unwrap().contains(&b.opened) {
        watch(&b, true);
    }
    let mut watching = b.live && crate::share_ui::is_watched(&b.host, TRACK);
    if watching && !b.may_join(&st.me) {
        watch(&b, false);
        watching = false;
    }
    let listening = watching && crate::video_receive::heard_only(&b.host, TRACK);
    crate::voice_view::make_room(st, mine && watching && !listening);
    if mine && b.live && (watching, listening) != (b.here.contains(&st.me), b.listening.contains(&st.me)) {
        let _ = commands.send(Command::BrowserHere { host: b.host.clone(), on: watching, listening });
    }
}

// What someone is about to do when they're warned, and the opening they last said yes to.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Open { private: bool, incognito: bool },
    Join { opened: i64 },
}

static ASKING: Mutex<Option<Ask>> = Mutex::new(None);
static AGREED: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
static AGREED_TO_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn go_on(commands: &Commands) {
    use std::sync::atomic::Ordering;
    let Some(ask) = ASKING.lock().unwrap().take() else { return };
    match ask {
        Ask::Open { private, incognito } => {
            *PICKED.lock().unwrap() = None;
            AGREED_TO_OPEN.store(true, Ordering::Relaxed);
            JOIN_WHEN_LIVE.store(true, Ordering::Relaxed);
            let _ = commands.send(Command::OpenBrowser { private, incognito });
        }
        Ask::Join { opened } => {
            AGREED.lock().unwrap().insert(opened);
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

// Someone wants to see this person's private browser.
pub fn request(view: &crate::Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::{theme as t, ui};
    let b = view.browser.all.iter().chain([&view.browser]).find(|b| b.owner.as_deref() == Some(view.me.as_str()) && !b.asking.is_empty())?;
    let who = view.members.iter().find(|m| b.asking.contains(&m.id))?;
    let answer = |id: &'static str, tone: ui::Tone, label: &'static str, access: Access, cx: &mut Context<Client>| {
        let (host, user) = (b.host.clone(), who.id.clone());
        ui::button(id, tone, ui::Size::Small).child(label).on_release(cx.listener(move |this, _, _, cx| {
            let _ = this.call_server().1.send(Command::ShowBrowser { host: host.clone(), user: Some(user.clone()), access });
            cx.notify();
        }))
    };
    let card = ui::popover("browser-request")
        .w(px(420.0))
        .max_w(px(420.0))
        .occlude()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(ui::avatar_for(&who.name, who.worn.as_deref(), crate::voice_view::person(view, who).picture, 32.0))
                .child(div().flex_1().min_w(px(0.0)).text_color(t::rgb(t::TEXT)).child(trf!("{name} wants to see your browser.", name = &who.name))),
        )
        .child(
            div()
                .mt_4()
                .flex()
                .justify_end()
                .gap_2()
                .child(answer("browser-request-no", ui::Tone::Ghost, tr("Not now"), Access::No, cx))
                .child(answer("browser-request-use", ui::Tone::Neutral, tr("Let them use it"), Access::Use, cx))
                .child(answer("browser-request-watch", ui::Tone::Primary, tr("Let them watch"), Access::Watch, cx)),
        );
    Some(div().absolute().top(px(64.0)).left_0().right_0().flex().justify_center().child(card).into_any_element())
}

fn watch(b: &ChannelBrowser, on: bool) {
    crate::share_ui::set_watched(&b.host, TRACK, on);
    crate::voice_view::focus_browser(on);
}

pub fn leave(b: &ChannelBrowser) {
    watch(b, false);
}

static ME: Mutex<String> = Mutex::new(String::new());

// Whether it should close when this person goes: there's nobody else in it, and it's theirs to close.
fn closes_behind(b: &ChannelBrowser, me: &str) -> bool {
    b.here.iter().all(|p| p == me) && b.owner.as_ref().map_or(b.may_use(me), |o| o == me)
}

fn exit(this: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>) {
    let Some((b, commands)) = SERVER.lock().unwrap().clone() else { return };
    this.set_voice_fullscreen(false, window, cx);
    crate::browser_tile::minimise(&mut this.shared.lock().expect("ui state"));
    leave(&b);
    if closes_behind(&b, &ME.lock().unwrap()) {
        let _ = commands.send(Command::CloseBrowser { host: b.host.clone() });
    }
    cx.notify();
}

// Closing the last tab closes the browser, as anywhere else.
fn is_last(host: u32, id: u32) -> bool {
    let alone = match crate::tab_book::of(host) {
        Some(b) => b.groups.iter().flat_map(|g| b.mine(&me_there(), g.id)).all(|t| t.id == id),
        None => matches!(page_of(host).tabs.as_slice(), [only] if only.id == id),
    };
    alone && NOT_YOURS.lock().unwrap().is_none()
}

// Out of sight, the picture stops coming and the sound goes on.
pub fn listen_only(on: bool) {
    let Some((b, commands)) = SERVER.lock().unwrap().clone().filter(|(b, _)| crate::browser_tile::inside(b)) else { return };
    if crate::video_receive::set_heard_only(&b.host, TRACK, on) {
        crate::video_receive::watch(&b.host, TRACK, true);
        let _ = commands.send(Command::BrowserHere { host: b.host.clone(), on: true, listening: on });
    }
}

pub fn join(b: &ChannelBrowser) {
    if !AGREED.lock().unwrap().contains(&b.opened) {
        *ASKING.lock().unwrap() = Some(Ask::Join { opened: b.opened });
        return;
    }
    if b.live {
        watch(b, true);
    } else {
        JOIN_WHEN_LIVE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

static INCOGNITO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CHOOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn start(private: bool) {
    CHOOSING.store(false, std::sync::atomic::Ordering::Relaxed);
    *ASKING.lock().unwrap() = Some(Ask::Open { private, incognito: INCOGNITO.swap(false, std::sync::atomic::Ordering::Relaxed) });
}

pub fn dialog(view: &crate::Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::{icons, theme as t, ui};
    use std::sync::atomic::Ordering;
    if !CHOOSING.load(Ordering::Relaxed) {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |_, _, _| CHOOSING.store(false, Ordering::Relaxed));
    let incognito = INCOGNITO.load(Ordering::Relaxed);
    let kind = |id: &'static str, icon: &'static str, title: &'static str, facts: Vec<&'static str>, private: bool, cx: &mut Context<Client>| {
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
            .children(facts.into_iter().map(|f| div().text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(f)))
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
        .child(div().text_size(px(18.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::BOLD).child(tr("Open a browser")))
        .child(
            div()
                .flex()
                .gap_3()
                .children(view.may_in_call("open_private_browser").then(|| kind("browser-private", icons::EYE_SLASH_FILL, tr("Private"), if incognito { PRIVATE[1..].iter().map(|m| tr(*m)).collect() } else { PRIVATE.map(tr).to_vec() }, true, cx)))
                .children(view.may_in_call("open_public_browser").then(|| kind("browser-public", icons::USERS_THREE_FILL, tr("Public"), if incognito { vec![tr("Everyone who joins can use it."), tr(PUBLIC[1])] } else { PUBLIC.map(tr).to_vec() }, false, cx))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(div().font_weight(gpui::FontWeight::BOLD).child(tr("Incognito")))
                        .child(div().text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(tr("Starts empty. Tabs, history and sign-ins are deleted when it closes."))),
                )
                .child(ui::switch("browser-incognito", incognito).flex_none().aria_label(tr("Incognito")).on_release(cx.listener(|_, _, _, cx| {
                    INCOGNITO.fetch_xor(true, Ordering::Relaxed);
                    cx.notify();
                }))),
        )
        .child(
            ui::icon_button("browser-choose-close", ui::Tone::Ghost, ui::Size::XSmall)
                .aria_label(tr("Close"))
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

const PRIVATE: [Msg; 3] = [
    msg("Your own tabs and sign-ins, saved on this server and locked with your key. Whoever runs the server can still get to them while it's open."),
    msg("Nobody sees it until you show it to them."),
    msg("You choose who can watch and who can use it."),
];
const PUBLIC: [Msg; 3] = [
    msg("Everyone who joins can use it. Tabs, bookmarks and history stay for next time."),
    msg("If someone signs in to a site, everyone in the browser can use that account until it closes."),
    msg("Sign-ins are deleted when everyone leaves."),
];

pub fn watch_changed(user: &str, on: bool) {
    if let Some((_, commands)) = SERVER.lock().unwrap().as_ref().filter(|(b, _)| b.host == user) {
        crate::video_receive::set_heard_only(user, TRACK, false);
        let _ = commands.send(Command::BrowserHere { host: user.into(), on, listening: false });
    }
}

pub fn shows_call_button(view: &crate::Shared) -> bool {
    let b = &view.browser;
    let open = view.in_voice.as_deref().is_some_and(|v| b.is_open_in(v));
    if open { b.may_join(&view.me) || b.is_hidden_from(&view.me) } else { b.available && ["open_private_browser", "open_public_browser"].iter().any(|p| view.may_in_call(p)) }
}

pub fn call_button(view: &crate::Shared, small: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::call_controls::State;
    if !shows_call_button(view) {
        return None;
    }
    let b = view.browser.clone();
    let open = view.in_voice.as_deref().is_some_and(|v| b.is_open_in(v));
    let inside = open && b.live && crate::browser_tile::inside(&b);
    let hidden = b.is_hidden_from(&view.me);
    let label = match (open, inside) {
        (false, _) => tr("Open a browser"),
        (true, false) if hidden => tr("Ask to see the browser"),
        (true, false) => tr("Join the browser"),
        (true, true) => tr("The browser: hide it, stop watching or change its volume"),
    };
    let menu = view.in_voice.as_deref().filter(|_| inside).and_then(|c| crate::browser_tile::menu(crate::browser_tile::From::Button, view, &b, c, true, cx));
    let shut = menu.is_none();
    let click = cx.listener(move |_: &mut Client, e: &gpui::MouseDownEvent, _, cx| {
        match (open, inside) {
            (_, true) => crate::browser_tile::open_from_button(e.position),
            (true, _) if hidden => ask_to_see(&b),
            (true, _) => join(&b),
            _ => choose(),
        }
        cx.notify();
    });
    if small {
        let glyph = crate::icons::icon(crate::icons::GLOBE_BOLD, 16.0, crate::theme::TEXT);
        return Some(crate::ui::icon_button("call-browser", crate::ui::Tone::Neutral, crate::ui::Size::XSmall).aria_label(label).when(shut, |d| d.tooltip(crate::ui::tip(label))).child(glyph).children(menu).on_release(click).into_any_element());
    }
    let button = crate::voice_view::bar_button_pub("call-browser", crate::icons::GLOBE_BOLD, if inside { State::Live } else { State::Idle }, click);
    Some(div().id("call-browser-tip").aria_label(label).when(shut, |d| d.tooltip(crate::ui::tip(label))).child(button).children(menu).into_any_element())
}

fn faces(people: &[Person], side: f32, rim: u32) -> gpui::Div {
    use crate::theme as t;
    let more = people.len().saturating_sub(5);
    div().flex().items_center().children(people.iter().take(5).enumerate().map(|(i, p)| {
        div().flex_none().when(i > 0, |d| d.ml(px(-side * 0.28))).rounded_full().border_2().border_color(t::rgb(rim)).child(crate::ui::avatar_for(&p.name, p.worn.as_deref(), p.picture.clone(), side))
    })).children((more > 0).then(|| div().ml_1().text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(format!("+{more}"))))
}

// Gryt's own surface with the faces of everyone inside, where a member's share wears that member's colour.
pub fn door(b: &ChannelBrowser, me: &str, owner: Option<&str>, people: Vec<Person>, can_join: bool, small: bool, cx: &mut Context<Client>) -> gpui::Div {
    use crate::{icons, theme as t, ui};
    let (hidden, asked) = (b.is_hidden_from(me), b.asking.iter().any(|p| p == me));
    let kept_out = !b.may_join(me);
    let who = match people.as_slice() {
        _ if asked => trf!("{name} has been asked.", name = owner.unwrap_or_default()),
        _ if hidden => trf!("It's private, so {name} decides who sees it.", name = owner.unwrap_or_default()),
        _ if kept_out => tr("You can't join browsers here.").to_string(),
        [] if owner.is_some() => tr("Nobody is watching").to_string(),
        [] => tr("Open to everyone here").to_string(),
        [a] => trf!("{name} is here", name = a.name),
        [a, b] => trf!("{names} are here", names = gryt_core::lang::list(&[&a.name, &b.name])),
        [a, rest @ ..] => trn!(rest.len(), "{name} and {count} other are here", "{name} and {count} others are here", name = a.name),
    };
    let base = div().size_full().bg(t::rgb(t::SURFACE_RAISED)).flex().flex_col().items_center().justify_center().gap_2();
    if small {
        return base.child(icons::icon(icons::GLOBE_BOLD, 24.0, t::TEXT));
    }
    let (b, wanted) = (b.clone(), b.clone());
    base.child(icons::icon(icons::GLOBE_BOLD, 32.0, t::TEXT))
        .child(div().text_size(px(t::TEXT_SM)).font_weight(gpui::FontWeight::BOLD).text_color(t::rgb(t::TEXT)).child(owner.map_or(tr("Public browser").to_string(), |o| trf!("{name}\u{2019}s browser", name = o))))
        .when(b.incognito, |d| d.child(div().text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(tr("Incognito"))))
        .when(!people.is_empty() && !hidden, |d| d.child(faces(&people, 24.0, t::SURFACE_RAISED)))
        .child(div().max_w_full().px_2().text_center().when(!kept_out, |d| d.truncate()).text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(if b.live { who } else { tr("Starting\u{2026}").into() }))
        .when(can_join && !kept_out && b.live, |d| {
            d.child(ui::button("browser-join", ui::Tone::Primary, ui::Size::Small).child(tr("Join")).on_release(cx.listener(move |_, _, _, cx| {
                join(&b);
                cx.notify();
            })))
        })
        .when(hidden && !asked, |d| {
            d.child(ui::button("browser-ask", ui::Tone::Primary, ui::Size::Small).child(tr("Ask to watch")).on_release(cx.listener(move |_, _, _, cx| {
                ask_to_see(&wanted);
                cx.notify();
            })))
        })
}


pub const MINIMISE: Msg = msg("Minimise and keep listening");

// What the browser goes by in the call: the page it's on.
pub struct Now {
    pub icon: u16,
    pub title: String,
    pub playing: bool,
}

pub fn page_in(b: &ChannelBrowser) -> Now {
    let page = crate::video_receive::sender_of(&b.host).map(page_of).unwrap_or_default();
    let shown = page.shown().cloned();
    Now { icon: shown.as_ref().map_or(0, |t| t.icon), title: shown.map_or(tr("Shared browser").into(), |t| t.name()), playing: page.tabs.iter().any(|t| t.playing) }
}

pub fn site_icon(key: u16, side: f32) -> AnyElement {
    site_icon_in(key, side, crate::theme::MUTED)
}

// The globe is in this colour when the site has no icon of its own.
pub fn site_icon_in(key: u16, side: f32, ink: u32) -> AnyElement {
    match room(|r| r.pictures.get(&key).cloned()) {
        Some(picture) => gpui::img(picture).flex_none().size(px(side)).into_any_element(),
        None => crate::icons::icon(crate::icons::GLOBE_BOLD, side, ink),
    }
}

const LOOK: &str = "browserCursor";
pub const COLOR_KEY: &str = "browser-cursor";
static MY_LOOK: Mutex<Option<CursorLook>> = Mutex::new(None);

pub fn my_look() -> CursorLook {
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
    Menu,
    People,
    Motion,
    History,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);


pub fn keep_field(field: gpui::Entity<crate::composer::Composer>) {
    FIELD.with(|f| *f.borrow_mut() = Some(field));
}

pub fn round_button(id: impl Into<gpui::ElementId>, icon: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    use crate::{icons, theme as t};
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .tooltip(crate::ui::tip(label))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .hover(|s| s.bg(t::rgb(t::NEUTRAL_6)))
        .child(icons::icon(icon, 16.0, t::TEXT))
}

// Silences only this tab, for everyone in the browser.
fn speaker(host: u32, track: u8, tab: &Tab, on: bool) -> AnyElement {
    use crate::{icons, theme as t};
    let (id, muted) = (tab.id, tab.muted == Some(true));
    let icon = icons::icon(if muted { icons::SPEAKER_SLASH_FILL } else { icons::SPEAKER_HIGH_FILL }, 14.0, if on { t::TEXT } else { t::MUTED });
    if tab.muted.is_none() {
        return icon.into_any_element();
    }
    let label = if muted { tr("Unmute this tab") } else { tr("Mute this tab") };
    div()
        .id(("browser-tab-sound", u64::from(id)))
        .role(gpui::Role::Button)
        .aria_label(label)
        .tooltip(crate::ui::tip(label))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(24.0))
        .rounded(px(7.0))
        .hover(|s| s.bg(t::rgb(t::NEUTRAL_7)))
        .child(icon)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            mute_tab(host, track, id, !muted);
            cx.refresh_windows();
        })
        .into_any_element()
}

const STRIP: &str = "browser-tabs";

// Moves it here at once, before the server has answered.
fn move_tab(host: u32, track: u8, from: usize, to: usize) {
    let id = room(|r| {
        let tabs = &mut r.pages.get_mut(&host)?.tabs;
        (from < tabs.len() && to < tabs.len()).then(|| {
            let tab = tabs.remove(from);
            tabs.insert(to, tab.clone());
            tab.id
        })
    });
    if let Some(id) = id {
        act(host, track, (0, 0), &Action::MoveTab { id, to: to as u8 });
    }
}

fn strip(host: u32, track: u8, site: &Site, look: &Look, address: gpui::FocusHandle, cx: &mut Context<Client>) -> AnyElement {
    use crate::{icons, theme as t};
    let tab = |tab: &Tab, cx: &mut Context<Client>| {
        let (id, on, title) = (tab.id, tab.id == site.at, tab.name());
        let mut here: Vec<Person> = look.people.iter().filter(|(who, _)| site.looks.get(who) == Some(&id)).map(|(_, p)| p.clone()).collect();
        here.sort_by(|a, b| a.name.cmp(&b.name));
        if id == site.streamed {
            let placed: Vec<&str> = look.people.iter().filter(|(who, _)| site.looks.contains_key(who)).map(|(_, p)| p.name.as_str()).collect();
            here.extend(look.here.iter().filter(|p| !placed.contains(&p.name.as_str())).cloned());
        }
        div()
            .id(("browser-tab", u64::from(id)))
            .group("browser-tab")
            .role(gpui::Role::Tab)
            .aria_selected(on)
            .aria_label(title.clone())
            .flex()
            .w_full()
            .items_center()
            .gap(px(9.0))
            .h(px(38.0))
            .pl(px(13.0))
            .pr(px(6.0))
            .rounded_t(px(t::radius_md()))
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .text_color(t::rgb(if on { t::TEXT } else { t::MUTED }))
            .map(|d| if on { d.bg(t::rgb(t::NEUTRAL_4)) } else { d.hover(|s| s.bg(t::rgb(t::NEUTRAL_3))) })
            .on_click(move |_, _, _| act(host, track, (0, 0), &Action::ShowTab(id)))
            .on_mouse_down(gpui::MouseButton::Middle, cx.listener(move |this, _, window, cx| if is_last(host, id) { exit(this, window, cx) } else { crate::tab_book::close(host, track, id) }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
                crate::browser_tab_menu::open(e.position, id);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(if tab.loading { crate::ui::spinner_of(("browser-tab-loading", u64::from(id)), 16.0) } else { site_icon(tab.icon, 16.0) })
            .child(div().flex_1().min_w(px(0.0)).truncate().child(title))
            .children((tab.playing || tab.muted == Some(true)).then(|| speaker(host, track, tab, on)))
            .children((!here.is_empty()).then(|| div().id(("browser-tab-here", u64::from(id))).flex_none().tooltip(crate::ui::tip(gryt_core::lang::list(&here.iter().map(|p| p.name.clone()).collect::<Vec<_>>()))).child(faces(&here[..here.len().min(3)], 18.0, if on { t::NEUTRAL_4 } else { t::NEUTRAL_2 }))))
            .children(may(Can::TABS).then(||
                div()
                    .id(("browser-tab-close", u64::from(id)))
                    .role(gpui::Role::Button)
                    .aria_label(tr("Close tab"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .rounded(px(7.0))
                    .when(!on, |d| d.invisible().group_hover("browser-tab", |s| s.visible()))
                    .hover(|s| s.bg(t::rgb(t::NEUTRAL_7)))
                    .child(icons::icon(icons::X_BOLD, 10.0, t::TEXT))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        if is_last(host, id) { exit(this, window, cx) } else { crate::tab_book::close(host, track, id) }
                    })),
            ))
    };
    let group = crate::tab_book::of(host).and_then(|b| crate::tab_book::group_at(host, &b, site.at));
    let decides = may(Can::TABS);
    let tabs = div()
        .flex()
        .flex_none()
        .items_end()
        .h(px(46.0))
        .px(px(10.0))
        .overflow_hidden()
        .children(group.and_then(|g| crate::tab_book::chip(host, track, g, cx)))
        .children(crate::tab_motion::row(host, &site.tabs).into_iter().map(|(t, pose)| {
            let (drawn, n) = (tab(&t, cx).into_any_element(), site.tabs.len());
            let drawn = match site.tabs.iter().position(|x| x.id == t.id) {
                Some(ix) => crate::drag_list::row(STRIP, crate::drag_list::Axis::X, ix, n, &t.id.to_string(), n > 1 && t.muted.is_some(), drawn, |d| d.shadow_md(), cx),
                None => drawn,
            };
            crate::tab_motion::slot(pose, drawn)
        }).collect::<Vec<_>>())
        .children(decides.then(|| round_button("browser-new-tab", icons::PLUS_BOLD, tr("New tab")).mb(px(2.0)).ml(px(4.0)).on_click(move |_, window, cx| {
            act(host, track, (0, 0), &Action::NewTab);
            window.focus(&address, cx);
        })))
        .children(group.and_then(|g| crate::tab_book::others(host, g, cx)));
    let tabs = tabs.children(crate::browser_tab_menu::menu(host, track, &site.tabs, cx)).children(group.and_then(|g| crate::tab_book::menu(host, track, g, cx)));
    crate::drag_list::list(STRIP, tabs, move |_: &mut Client, from, to, _| move_tab(host, track, from, to), cx).into_any_element()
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

// Two ways: from the picture, or one of your own. The last one of your own is kept while you look at the other.
fn colors(me: &Person, look: &CursorLook, cx: &mut Context<Client>) -> gpui::Div {
    static OWN: Mutex<Option<[u8; 3]>> = Mutex::new(None);
    use crate::theme as t;
    let guess = me.color(&CursorLook { color: None, ..*look });
    if look.color.is_some() {
        *OWN.lock().unwrap() = look.color;
    }
    let own = OWN.lock().unwrap().unwrap_or(guess);
    let live = crate::colour_picker::live(COLOR_KEY).as_deref().and_then(cursor_look::rgb).unwrap_or(own);
    let dot = |c: [u8; 3]| div().flex_none().size(px(16.0)).rounded_full().bg(paint_of(c)).border_1().border_color(gpui::Rgba { a: 0.25, ..t::rgb(t::TEXT) });
    let side = |c: [u8; 3], text: &'static str| div().flex().items_center().gap_2().child(dot(c)).child(text).into_any_element();
    div()
        .flex()
        .gap_1()
        .child(choice((COLOR_KEY, 0), tr("Your picture"), look.color.is_none(), side(guess, tr("Your picture"))).on_click(cx.listener(|_, _, _, cx| {
            crate::colour_picker::close();
            set_look(|l| l.color = None);
            cx.notify();
        })))
        .child(
            choice((COLOR_KEY, 1), tr("Your own color"), look.color.is_some(), side(live, tr("Your own")))
                .relative()
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    set_look(|l| l.color = Some(own));
                    crate::colour_picker::toggle(COLOR_KEY, &cursor_look::hex(own), |_, _, hex, cx| {
                        set_color(Some(hex));
                        cx.notify();
                    });
                    window.refresh();
                })
                // Under the row and in line with its left side, so the cursor above it stays in sight.
                .child(div().absolute().top_full().left(gpui::relative(-1.0)).children(crate::colour_picker::is_open(COLOR_KEY).then(|| crate::colour_picker::popup(&cursor_look::hex(own), cx)).flatten())),
        )
}

fn cursor_panel(me: &Person, cx: &mut Context<Client>) -> AnyElement {
    use crate::{theme as t, ui};
    let look = my_look();
    let hidden = cursors::HIDDEN.load(std::sync::atomic::Ordering::Relaxed);
    let color = paint_of(me.color(&look));
    let label = |text: &'static str| div().mt_4().mb_2().text_size(px(t::TEXT_SM)).text_color(t::rgb(t::MUTED)).child(text);
    let side = cursors::side_of(&look);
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
        .child(div().absolute().inset_0().flex().items_center().justify_center().child(div().pr(px(if look.named { side * 1.6 } else { side * 0.6 })).pb(px(side * 0.8)).child(pointer(me, &look, Touched::still(look.shape), 0.0, (0.0, 0.0)))));
    ui::popover("browser-cursor")
        .w(px(320.0))
        .occlude()
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            if !crate::colour_picker::is_open(COLOR_KEY) {
                *PANEL.lock().unwrap() = None;
                cx.notify();
            }
        }))
        .child(ui::popover_title(tr("Your cursor")))
        .child(preview)
        .child(label(tr("Color")))
        .child(colors(me, &look, cx))
        .child(label(tr("Shape")))
        .child(div().flex().gap_1().children(SHAPES.iter().enumerate().map(|(i, (shape, name))| {
            choice(("browser-cursor-shape", i as u64), gryt_core::lang::tr(*name), look.shape == *shape, shape_art(Drawn::Own(*shape), 24.0, color, 0.0, 1.0).into_any_element()).on_click(cx.listener(move |_, _, _, cx| {
                set_look(|l| l.shape = SHAPES[i].0);
                cx.notify();
            }))
        })))
        .child(label(tr("Everyone\u{2019}s cursors")))
        .child(
            div().mb_3().flex().items_center().justify_between().text_size(px(t::TEXT_SM)).child(tr("Show cursors")).child(ui::switch("browser-cursors-shown", !hidden).cursor_pointer().on_click(cx.listener(move |_, _, _, cx| {
                crate::prefs::set(&cursors::HIDDEN, !hidden);
                cx.notify();
            }))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(t::TEXT_SM))
                .child(tr("Size"))
                .child(
                    div()
                        .w(px(170.0))
                        .child(crate::display::slider("browser-cursor-size", u32::from(look.size), 0, u32::from(SIZES - 1), 1, |_, v| set_look(|l| l.size = v as u8), cx))
                        .child(div().flex().justify_between().px(px(6.0)).children((0..SIZES).map(|_| div().size(px(4.0)).rounded_full().bg(t::rgb(t::NEUTRAL_9))))),
                ),
        )
        .child(
            div().mt_3().flex().items_center().justify_between().text_size(px(t::TEXT_SM)).child(tr("Show names")).child(ui::switch("browser-cursor-name", look.named).cursor_pointer().on_click(cx.listener(|_, _, _, cx| {
                set_look(|l| l.named = !l.named);
                cx.notify();
            }))),
        )
        .child(ui::button("browser-motion-open", ui::Tone::Ghost, ui::Size::Small).mt_3().child(tr("Animations")).on_click(cx.listener(|_, _, _, cx| {
            *PANEL.lock().unwrap() = Some(Panel::Motion);
            cx.notify();
        })))
        .into_any_element()
}

// Closes what's open over the page, if anything is. Escape does this before it leaves the browser.
pub fn shut_top() -> bool {
    PANEL.lock().unwrap().take().is_some() || crate::tab_book::shut() || crate::shortcuts::shut() || crate::page_tools::shut_find()
}

fn shut_panel() {
    *PANEL.lock().unwrap() = None;
}

// Asks before closing it for everyone, from its own menu and from the channel list.
pub fn close_panel(b: &ChannelBrowser, shut: fn(), cx: &mut Context<Client>) -> AnyElement {
    use crate::ui;
    let close = move |_: &mut Client, cx: &mut Context<Client>| {
        shut();
        cx.notify();
    };
    ui::popover("browser-close")
        .w(px(300.0))
        .occlude()
        .on_mouse_down_out(cx.listener(move |this, _, _, cx| close(this, cx)))
        .child(ui::popover_title(tr("Close the browser")))
        .child(ui::popover_description(match (b.owner.is_some(), b.incognito) {
            (true, false) => tr("Your tabs and sign-ins are saved for next time."),
            (false, false) => tr("Closes it for everyone in the channel. Tabs, bookmarks and history stay, and sign-ins are deleted."),
            _ => tr("Closes it for everyone in the channel and deletes everything in it."),
        }))
        .child(
            div()
                .mt_4()
                .flex()
                .justify_end()
                .gap_2()
                .child(ui::button("browser-close-no", ui::Tone::Ghost, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(move |this, _, _, cx| close(this, cx))))
                .child(ui::button("browser-close-yes", ui::Tone::Danger, ui::Size::Small).child(tr("Close")).on_release(cx.listener(move |this, _, _, cx| {
                    let _ = this.call_server().1.send(Command::CloseBrowser { host: host_id() });
                    close(this, cx);
                }))),
        )
        .into_any_element()
}

pub fn ask_to_clear() {
    *PANEL.lock().unwrap() = Some(Panel::Clear);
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
        .child(ui::popover_title(tr("Clear browsing data")))
        .child(ui::popover_description(tr("Cookies, cache and site data. Signs the browser out of every site.")))
        .child(
            div()
                .mt_4()
                .flex()
                .justify_end()
                .gap_2()
                .child(ui::button("browser-clear-no", ui::Tone::Ghost, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(move |this, _, _, cx| close(this, cx))))
                .child(ui::button("browser-clear-yes", ui::Tone::Danger, ui::Size::Small).child(tr("Clear")).on_release(cx.listener(move |this, _, _, cx| {
                    act(host, track, (0, 0), &Action::ClearData);
                    close(this, cx);
                }))),
        )
        .into_any_element()
}

const ACCESS: [Msg; 3] = [msg("No"), msg("Watch"), msg("Use")];

// A few choices side by side, one of them picked. None is when they aren't all alike.
fn segments(id: &str, labels: [Msg; 3], picked: Option<usize>, height: f32, pick: impl Fn(usize, &mut Client, &mut Context<Client>) + Clone + 'static, cx: &mut Context<Client>) -> gpui::Div {
    use crate::theme as t;
    div().flex().flex_none().gap(px(2.0)).p(px(4.0)).rounded(px(t::radius_md())).bg(t::rgb(t::NEUTRAL_1)).children(labels.into_iter().enumerate().map(|(i, label)| {
        let pick = pick.clone();
        div()
            .id(gpui::ElementId::Name(format!("{id}-{i}").into()))
            .role(gpui::Role::RadioButton)
            .aria_label(tr(label))
            .flex()
            .flex_1()
            .h(px(height))
            .px(px(8.0))
            .items_center()
            .justify_center()
            .rounded(px(9.0))
            .cursor_pointer()
            .font_family(t::font_body_semibold())
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .map(|d| if picked == Some(i) { d.bg(t::rgb(t::NEUTRAL_6)) } else { d.text_color(t::rgb(t::MUTED)).hover(|s| s.bg(t::rgb(t::NEUTRAL_4))) })
            .child(tr(label))
            .on_click(cx.listener(move |this, _, _, cx| {
                pick(i, this, cx);
                cx.notify();
            }))
    }))
}

fn shown_to(role: &Role, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use crate::{theme as t, ui};
    let row = |face: Option<AnyElement>, name: String, end: AnyElement| {
        div().flex().items_center().gap_2().min_h(px(42.0)).px(px(10.0)).children(face).child(div().flex_1().min_w(px(0.0)).truncate().child(name)).child(div().flex_none().child(end)).into_any_element()
    };
    let choice = |id: String, user: Option<String>, now: Option<Access>, cx: &mut Context<Client>| {
        let pick = move |i: usize, this: &mut Client, _: &mut Context<Client>| {
            let _ = this.call_server().1.send(Command::ShowBrowser { host: host_id(), user: user.clone(), access: Access::ALL[i] });
        };
        segments(&id, ACCESS, now.map(|a| a as usize), 26.0, pick, cx).text_size(px(t::TEXT_XS)).into_any_element()
    };
    if role.others.is_empty() {
        return vec![div().px(px(10.0)).py(px(6.0)).text_color(t::rgb(t::MUTED)).child(tr("You're the only one in the call.")).into_any_element()];
    }
    let first = role.others.iter().find(|o| !o.kept_out).map(|o| o.access);
    let alike = first.filter(|a| role.others.iter().all(|o| o.kept_out || o.access == *a));
    let mut rows = vec![row(None, tr("Everyone here").into(), choice("browser-everyone".into(), None, alike, cx))];
    rows.extend(role.others.iter().map(|o| {
        let face = ui::avatar_for(&o.who.name, o.who.worn.as_deref(), o.who.picture.clone(), 26.0).into_any_element();
        let end = if o.kept_out {
            div().text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(tr("Can't join browsers")).into_any_element()
        } else {
            choice(format!("browser-access-{}", o.id), Some(o.id.clone()), Some(o.access), cx)
        };
        row(Some(face), o.who.name.clone(), end)
    }));
    rows.push(div().px(px(10.0)).pt(px(8.0)).pb(px(4.0)).text_size(px(13.0)).text_color(t::rgb(t::MUTED)).child(tr("What people who use it can do")).into_any_element());
    rows.extend(GUESTS.iter().map(|(can, label)| {
        let (now, can) = (role.guests, *can);
        let switch = ui::switch(("browser-guests", u64::from(can.0)), now.has(can)).cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
            let _ = this.call_server().1.send(Command::BrowserGuests { host: host_id(), can: Can(now.0 ^ can.0) });
            cx.notify();
        }));
        row(None, tr(*label).into(), switch.into_any_element())
    }));
    rows
}

const GUESTS: [(Can, Msg); 5] = [(Can::USE, msg("Click and type")), (Can::GO, msg("Go to addresses")), (Can::TABS, msg("Open and close tabs")), (Can::FAVORITES, msg("Edit favorites")), (Can::CLEAR, msg("Clear history and data"))];

// The bar has the whole sound slider. A narrow one only has room for its button, and the menu has the slider.
fn wide_bar() -> bool {
    AREA.lock().unwrap().is_none_or(|a| f32::from(a.size.width) >= 760.0)
}

fn menu(host: u32, track: u8, b: &ChannelBrowser, role: &Role, cx: &mut Context<Client>) -> AnyElement {
    use crate::{icons, theme as t, ui};
    let shut = || *PANEL.lock().unwrap() = None;
    let title = |text: &'static str| div().px(px(10.0)).pt(px(8.0)).pb(px(4.0)).text_size(px(13.0)).text_color(t::rgb(t::MUTED)).child(text).into_any_element();
    let line = || div().flex_none().h(px(1.0)).mx(px(10.0)).my(px(8.0)).bg(t::rgb(t::NEUTRAL_6)).into_any_element();
    let item = |id: &'static str, icon: &'static str, label: &'static str, bad: bool| {
        div()
            .id(id)
            .role(gpui::Role::MenuItem)
            .aria_label(label)
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(42.0))
            .px(px(10.0))
            .rounded(px(t::radius_md()))
            .cursor_pointer()
            .hover(|s| s.bg(t::rgb(t::NEUTRAL_5)))
            .when(bad, |d| d.text_color(t::rgb(t::DANGER_11)))
            .child(icons::icon(icon, 17.0, if bad { t::DANGER_11 } else { t::MUTED }))
            .child(label)
    };
    let goes = |to: Panel| move |_: &mut Client, _: &gpui::ClickEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        *PANEL.lock().unwrap() = Some(to);
        cx.notify();
    };
    let mut rows = vec![];
    if let Some(v) = (!wide_bar()).then(|| crate::browser_tile::volume("browser-menu", b, cx)).flatten() {
        rows.push(title(tr("Sound")));
        rows.push(div().flex().items_center().gap_2().pr(px(14.0)).children(crate::browser_tile::mute_button("browser-menu-mute", b, cx)).child(v).into_any_element());
        rows.push(line());
    }
    let tab = page_of(host).at;
    if drawing() {
        rows.extend(crate::page_tools::zoom_row(host, track, tab));
        if !page_of(host).is_empty_tab() {
            rows.push(item("browser-find-open", icons::MAGNIFYING_GLASS_BOLD, tr("Find on the page"), false).on_click(cx.listener(move |_, _, _, cx| {
                shut();
                crate::page_tools::open_find(tab);
                cx.notify();
            })).into_any_element());
        }
        if crate::tab_book::of(host).is_some() && (role.mine || !role.private) {
            rows.push(item("browser-history-open", icons::CLOCK_CLOCKWISE_FILL, tr("History"), false).on_click(cx.listener(goes(Panel::History))).into_any_element());
        }
        rows.push(line());
    }
    if role.mine {
        rows.push(item("browser-people-open", icons::USERS_THREE_FILL, tr("Who can see it"), false).on_click(cx.listener(goes(Panel::People))).into_any_element());
    }
    rows.push(item("browser-popout", icons::ARROW_SQUARE_OUT_FILL, tr("Pop out"), false).on_click(cx.listener(move |_, _, _, cx| {
        shut();
        crate::voice_view::pop_out_browser(cx);
    })).into_any_element());
    if role.may_close_all() {
        rows.push(line());
        rows.push(item("browser-close-all", icons::X_BOLD, tr("Close it for everyone"), true).on_click(cx.listener(goes(Panel::Close))).into_any_element());
    }
    rows_panel("browser-menu", 300.0, rows, cx)
}

// For the owner of a private browser: who sees it, and what those who use it may do.
fn people_panel(role: &Role, cx: &mut Context<Client>) -> AnyElement {
    use crate::{theme as t, ui};
    let mut rows = vec![div().px(px(10.0)).pt(px(6.0)).child(ui::popover_title(tr("Who can see it"))).into_any_element()];
    rows.extend(shown_to(role, cx));
    rows.push(div().px(px(10.0)).pt(px(4.0)).pb(px(6.0)).text_size(px(13.0)).text_color(t::rgb(t::MUTED)).child(tr("Whoever can use it can also use the sites you're signed in to.")).into_any_element());
    rows_panel("browser-people", 340.0, rows, cx)
}

fn rows_panel(id: &'static str, wide: f32, rows: Vec<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    use crate::{theme as t, ui};
    thread_local!(static SCROLL: gpui::ScrollHandle = gpui::ScrollHandle::new());
    let scroll = SCROLL.with(Clone::clone);
    ui::popover(id)
        .relative()
        .flex()
        .flex_col()
        .w(px(wide))
        .max_h(px((crate::voice_view::panel_height() - 230.0).clamp(200.0, 720.0)))
        .p(px(0.0))
        .text_size(px(t::TEXT_SM))
        .occlude()
        .on_mouse_down_out(cx.listener(|_, _, _, cx| {
            *PANEL.lock().unwrap() = None;
            cx.notify();
        }))
        .child(div().id("browser-menu-rows").flex_1().min_h(px(0.0)).p(px(8.0)).overflow_y_scroll().track_scroll(&scroll).children(rows))
        .children(ui::scrollbar("browser-menu-bar", &scroll))
        .into_any_element()
}

// Someone else in the call, for the owner of a private browser to let in or take out.
pub struct Other {
    pub id: String,
    pub who: Person,
    pub access: Access,
    pub kept_out: bool,
}

// What the one looking at it may do with the browser itself.
pub struct Role {
    pub private: bool,
    pub mine: bool,
    pub may_close: bool,
    // What those the owner lets in may do.
    pub guests: Can,
    pub others: Vec<Other>,
}

impl Role {
    fn may_close_all(&self) -> bool {
        self.mine || !self.private && self.may_close
    }
}

pub fn may_close(b: &ChannelBrowser, me: &str) -> bool {
    b.owner.as_deref().map_or(b.may_use(me), |o| o == me)
}

// The site stands out and the rest of the address steps back.
fn split(url: &str) -> (&str, &str) {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    (&rest[..at], Some(&rest[at..]).filter(|p| *p != "/").unwrap_or_default())
}

fn address(url: &str, big: bool, field: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    use crate::{icons, theme as t};
    let typing = FIELD_FOCUSED.with(|f| f.get());
    let (site, rest) = split(url);
    let icon = if typing || url.is_empty() { icons::MAGNIFYING_GLASS_BOLD } else if url.starts_with("https:") { icons::LOCK_SIMPLE_FILL } else { icons::GLOBE_BOLD };
    let (into, handle) = (field.clone(), field.read(cx).focus_handle.clone());
    div()
        .id("browser-address")
        .flex()
        .flex_1()
        .min_w(px(120.0))
        .items_center()
        .gap(px(10.0))
        .h(px(if big { 58.0 } else { 38.0 }))
        .pl(px(if big { 22.0 } else { 13.0 }))
        .pr(px(if big { 22.0 } else { 40.0 }))
        .rounded(px(if big { 29.0 } else { t::radius_md() }))
        .bg(t::rgb(t::NEUTRAL_1))
        .border_2()
        .border_color(if typing { t::rgb(t::ACCENT_9) } else { gpui::Rgba { a: 0.0, ..t::rgb(t::NEUTRAL_1) } })
        .when(!typing, |d| d.hover(|s| s.border_color(t::rgb(t::NEUTRAL_7))))
        .cursor(gpui::CursorStyle::IBeam)
        .child(icons::icon(icon, 14.0, t::MUTED))
        .child({
            // Always there, as the window takes the keyboard from a field that isn't drawn.
            let hidden = !typing && !url.is_empty();
            let line = div().relative().flex_1().min_w(px(0.0)).child(div().when(hidden, |d| d.opacity(0.0)).child(field.clone()));
            let site = div().flex_none().max_w_full().truncate().font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(site.to_string());
            let text = div()
                .id("browser-address-text")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .overflow_hidden()
                .text_size(px(ADDRESS_LETTERS))
                .occlude()
                .child(site)
                .child(div().min_w(px(0.0)).truncate().text_color(t::rgb(t::MUTED)).child(rest.to_string()))
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.prevent_default();
                    window.focus(&handle, cx);
                    into.update(cx, |f, cx| f.select_whole(window, cx));
                });
            line.children(hidden.then_some(text))
        })
        .into_any_element()
}

// Keeps the page for the new tab, or stops keeping it.
fn star(host: u32, track: u8, tab: u32) -> Option<AnyElement> {
    use crate::{icons, theme as t};
    let on = crate::page_tools::marked(host, tab)?;
    let label = if on { tr("Remove from favorites") } else { tr("Add to favorites") };
    let button = div()
        .id("browser-star")
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(px(t::radius_sm()))
        .cursor_pointer()
        .occlude()
        .hover(|s| s.bg(t::rgb(t::NEUTRAL_5)))
        .tooltip(crate::ui::tip(label))
        .child(icons::icon(icons::STAR_FILL, 16.0, if on { t::ACCENT_11 } else { t::MUTED }))
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, _| crate::page_tools::mark(host, track, tab));
    Some(div().absolute().right(px(6.0)).top_0().bottom_0().flex().items_center().child(button).into_any_element())
}

// A new tab has two places to type and one field, which goes to the one that's pressed. This is the other one.
fn address_stand_in(big: bool, field: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    use crate::{icons, theme as t};
    let handle = field.read(cx).focus_handle.clone();
    div()
        .id(if big { "browser-search-stand-in" } else { "browser-address-bar" })
        .flex()
        .flex_1()
        .min_w(px(120.0))
        .items_center()
        .gap(px(10.0))
        .h(px(if big { 58.0 } else { 38.0 }))
        .px(px(if big { 24.0 } else { 15.0 }))
        .rounded(px(if big { 29.0 } else { t::radius_md() }))
        .bg(t::rgb(t::NEUTRAL_1))
        .cursor(gpui::CursorStyle::IBeam)
        .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 14.0, t::MUTED))
        .child(div().min_w(px(0.0)).truncate().text_size(px(ADDRESS_LETTERS)).text_color(t::rgb(t::MUTED)).child(tr(SEARCH)))
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            IN_BAR.with(|b| b.set(!big));
            window.focus(&handle, cx);
            window.refresh();
        })
        .into_any_element()
}

pub const ADDRESS_LETTERS: f32 = 16.0;
pub const SEARCH: Msg = msg("Search Google or type an address");

// The pictures from Gryt City, each with its own colours, three across and two down, to show while it loads.
const CITY: [(&[u8], [u32; 6]); 10] = [
    (include_bytes!("../assets/gryt-city/kite-rescue.webp"), [0x9cc8f4, 0x9cc1eb, 0xb2a7aa, 0xbdaeb4, 0xb9aa9e, 0xbe9c7e]),
    (include_bytes!("../assets/gryt-city/lighthouse-keeper.webp"), [0xf1b1ad, 0xecb1ad, 0xd29794, 0xc7a19b, 0xb68f85, 0xad836c]),
    (include_bytes!("../assets/gryt-city/first-school-day.webp"), [0xfccfbc, 0xf4b7a2, 0xd08471, 0xbe9d9a, 0xb98a83, 0xbf8174]),
    (include_bytes!("../assets/gryt-city/lily-pond.webp"), [0x72947a, 0x909076, 0xa58d7b, 0x749174, 0x818f71, 0x958773]),
    (include_bytes!("../assets/gryt-city/egg-painters.webp"), [0xfad2b9, 0xdab294, 0xc49e94, 0xecc5ac, 0xd09f8b, 0xd3a699]),
    (include_bytes!("../assets/gryt-city/northern-lights.webp"), [0x5e5590, 0x71789f, 0x7e84a6, 0xae8e9e, 0xb79baf, 0xc9a2b2]),
    (include_bytes!("../assets/gryt-city/midnight-sun.webp"), [0xe9a9bd, 0xdaa3b5, 0xca98a4, 0xd59cb2, 0xb98ca3, 0xac7d84]),
    (include_bytes!("../assets/gryt-city/mushroom-walk.webp"), [0xdfc4c2, 0xd2b4ad, 0xb57d6f, 0xb7a195, 0xa97e8e, 0xa88367]),
    (include_bytes!("../assets/gryt-city/blossom-ferry.webp"), [0xf0c7bc, 0xdeb0ac, 0xc68e8c, 0xbbabb7, 0xa495a4, 0xa48a8e]),
    (include_bytes!("../assets/gryt-city/first-skates.webp"), [0xcad9f8, 0xc9bbcf, 0xc8a4b3, 0xc0afc4, 0xbb9ebd, 0xb396bf]),
];

// Each new tab gets the next picture, and it stays while the tab does.
fn city(tab: u32) -> (String, std::sync::Arc<gpui::Image>, Vec<gryt_core::links::PalettePoint>) {
    static HAD: Mutex<std::collections::BTreeMap<usize, std::sync::Arc<gpui::Image>>> = Mutex::new(std::collections::BTreeMap::new());
    let at = tab as usize % CITY.len();
    let (bytes, colours) = CITY[at];
    let picture = HAD.lock().unwrap().entry(at).or_insert_with(|| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes.to_vec()))).clone();
    let points = colours.iter().enumerate().map(|(i, c)| gryt_core::links::PalettePoint { x: ((i % 3) as f32 + 0.5) / 3.0, y: ((i / 3) as f32 + 0.5) / 2.0, colour: *c }).collect();
    (format!("gryt-city/{at}"), picture, points)
}

// The picture behind a new tab, as it is so far.
fn behind(view: &crate::Shared, tab: u32) -> Vec<AnyElement> {
    let (key, art, colours) = crate::browser_backgrounds::for_tab(view, tab).unwrap_or_else(|| {
        let (key, art, colours) = city(tab);
        (key, Some(art), colours)
    });
    crate::images::revealing(Some(&key), art, &colours, Some((1672, 941)), |i| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover))
}

// Nobody sees it. It makes the next new tab's picture ready, so it's there at once.
fn ahead(view: &crate::Shared, host: u32) -> gpui::Div {
    let next = room(|r| r.pages.get(&host).and_then(|p| p.tabs.iter().map(|t| t.id).max())).map_or(0, |id| id + 1);
    div().absolute().size(px(1.0)).overflow_hidden().opacity(0.0).children(behind(view, next))
}

// One place to go on a new tab: something round, and its name.
pub fn tile(id: (&'static str, u64), name: String, inside: impl IntoElement, k: f32) -> gpui::Stateful<gpui::Div> {
    use crate::theme as t;
    let round = div().flex().flex_none().items_center().justify_center().size(px(56.0 * k)).rounded_full().bg(t::rgb(t::NEUTRAL_2)).child(inside);
    div()
        .id(id)
        .group("browser-shortcut")
        .role(gpui::Role::Button)
        .aria_label(name.clone())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.0 * k))
        .relative()
        .w(px(108.0 * k))
        .px(px(8.0))
        .py(px(12.0))
        .rounded(px(18.0))
        .cursor_pointer()
        .hover(|s| s.bg(gpui::Rgba { a: 0.8, ..t::rgb(t::NEUTRAL_4) }))
        .child(touches(Point::Press))
        .child(round)
        .child(div().w_full().truncate().text_center().text_size(px(t::TEXT_SM * k)).font_family(t::font_body_medium()).child(name))
}

// What lies over the page: the new tab page, or a curtain that lifts from the page of another tab.
pub fn over_page(view: &crate::Shared, host: u32, track: u8, people: HashMap<u32, Person>, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::theme as t;
    let page = page_of(host);
    let field = FIELD.with(|f| f.borrow().clone())?;
    let (seen, scale) = crate::tab_motion::page(host, page.at, page.is_empty_tab());
    if !page.is_empty_tab() {
        let tools = drawing().then(|| crate::page_tools::find_bar(page.at, crate::drawn_page::seen(host, page.at), cx)).flatten();
        if tools.is_some() {
            return tools;
        }
        return Some(div().absolute().inset_0().when(seen < 1.0, |d| d.bg(gpui::Rgba { a: 1.0 - seen, ..t::rgb(t::NEUTRAL_2) })).child(ahead(view, host)).into_any_element());
    }
    let book = crate::tab_book::of(host);
    let known = book.as_ref().map(|b| b.on_new_tab().into_iter().map(|(s, mark)| (s.clone(), mark)).collect::<Vec<_>>());
    // An older server only says where it has been.
    let shown = known.unwrap_or_else(|| room(|r| r.visited.iter().map(|v| (gryt_core::tab_book::Site { url: v.url.clone(), title: v.title.clone(), icon: v.icon, ..Default::default() }, false)).collect()));
    let leave = focus(cx);
    NEW_TAB_TOUCH.lock().unwrap().clear();
    let (width, height) = AREA.lock().unwrap().map_or((1184.0, 572.0), |a| (f32::from(a.size.width), f32::from(a.size.height)));
    let k = new_tab_scale(width);
    let mut places: Vec<AnyElement> = shown.iter().enumerate().map(|(i, (s, mark))| {
        let url = s.url.clone();
        let more = book.as_ref().and_then(|_| crate::shortcuts::dots(s, *mark, i, cx));
        tile(("browser-visited", i as u64), s.title.clone(), site_icon(s.icon, 26.0 * k), k).children(more).on_click(move |_, _, _| act(host, track, (0, 0), &Action::Goto(url.clone()))).into_any_element()
    }).collect();
    places.extend(book.as_ref().and_then(|_| crate::shortcuts::add(shown.len(), k, cx)));
    let picture = behind(view, page.at);
    let name = 64.0 * k;
    let logo = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(18.0 * k))
        .child(gpui::img(crate::first_run::logo()).size(px(name * 1.25)).rounded_full())
        .child(div().text_size(px(name)).line_height(gpui::relative(1.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child("Gryt"));
    let inside = div()
            .id("browser-empty-tab")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(28.0 * k))
            .px_4()
            .pt(px(new_tab_top(height)))
            .overflow_hidden()
            .bg(t::rgb(t::NEUTRAL_2))
            .cursor_default()
            .occlude()
            .on_mouse_move(move |e, _, _| {
                if let Some(at) = on_new_tab(e.position) {
                    moved(host, track, at);
                }
            })
            .capture_any_mouse_down(move |e, _, _| {
                if let Some(at) = on_new_tab(e.position) {
                    press(host, track, at, true);
                }
            })
            .capture_any_mouse_up(move |e, _, _| {
                if let Some(at) = on_new_tab(e.position) {
                    press(host, track, at, false);
                }
            })
            // A click beside the field leaves it.
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&leave, cx))
            .child(div().absolute().inset_0().opacity(0.15).children(picture))
            .child(ahead(view, host))
            .child(logo)
            .child(div().id("browser-search").relative().flex().flex_none().w_full().max_w(px(640.0 * k)).on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(touches(Point::Write)).child(if IN_BAR.with(|b| b.get()) { address_stand_in(true, &field, cx) } else { address("", true, &field, cx) }))
            .child(div().relative().flex().flex_wrap().justify_center().max_w(px(108.0 * k * 7.0)).children(places))
            .children(book.as_ref().and_then(|_| crate::shortcuts::settings_button(cx)))
            .children(crate::shortcuts::popup(host, track, book.as_ref().is_some_and(|b| b.only_marks), cx));
    let people = beside(people, &page);
    // The page behind it is empty and white, so what covers that is there from the start.
    Some(div().absolute().inset_0().bg(t::rgb(t::NEUTRAL_2)).child(div().absolute().inset_0().opacity(seen).child(crate::ui::scaled(scale, inside)).child(cursors::layer(OnNewTab { host }, people))).into_any_element())
}

// What can be pressed and written in on the new tab, for the shape of the others' cursors.
static NEW_TAB_TOUCH: Mutex<Vec<(Bounds<Pixels>, Point)>> = Mutex::new(vec![]);

fn touches(kind: Point) -> impl IntoElement {
    canvas(move |b, _, _| NEW_TAB_TOUCH.lock().unwrap().push((b, kind)), |_, _, _, _| {}).absolute().inset_0()
}

fn new_tab_scale(width: f32) -> f32 {
    if width >= 1600.0 { 1.3 } else { 1.0 }
}

// How many pixels the shared places cover here, and where they're counted from.
fn new_tab_from((width, height): (f32, f32)) -> (f32, (f32, f32)) {
    (NEW_TAB_SPAN * new_tab_scale(width), (width / 2.0, new_tab_top(height)))
}

fn on_new_tab(position: gpui::Point<Pixels>) -> Option<(u16, u16)> {
    let area = (*AREA.lock().unwrap())?;
    let (span, (left, top)) = new_tab_from((f32::from(area.size.width), f32::from(area.size.height)));
    let part = |v: f32| ((v / span + 0.5).clamp(0.0, 1.0) * 65535.0) as u16;
    Some((part(f32::from(position.x - area.origin.x) - left), part(f32::from(position.y - area.origin.y) - top)))
}

// Above the logo. A low page gives most of it up, so the places still fit.
fn new_tab_top(height: f32) -> f32 {
    (height * 0.13).min((height - 380.0) / 2.0).clamp(16.0, 150.0)
}

// Everyone in the browser. Whoever only listens is faded. Your own face opens your cursor.
fn watchers(me: &str, here: &[Person], listening: &[Person], cx: &mut Context<Client>) -> gpui::Div {
    let names = |all: &[Person], what: &str| (!all.is_empty()).then(|| format!("{what}: {}", all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")));
    let tip = [names(here, tr("Watching")), names(listening, tr("Listening"))].into_iter().flatten().collect::<Vec<_>>().join(". ");
    let (mine, others): (Vec<Person>, Vec<Person>) = here.iter().cloned().partition(|p| p.name == me);
    let group = div().id("browser-watchers").flex().items_center().gap(px(2.0)).tooltip(crate::ui::tip(tip)).child(faces(&others, 24.0, crate::theme::NEUTRAL_4)).child(faces(listening, 24.0, crate::theme::NEUTRAL_4).opacity(0.45));
    let own = (!mine.is_empty()).then(|| {
        div()
            .id("browser-me")
            .role(gpui::Role::Button)
            .aria_label(tr("Your cursor"))
            .p(px(2.0))
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(crate::theme::rgb(crate::theme::NEUTRAL_7)))
            .tooltip(crate::ui::tip(tr("Your cursor")))
            .child(faces(&mine[..1], 24.0, crate::theme::NEUTRAL_4))
            .on_click(cx.listener(|_, _, _, cx| {
                *PANEL.lock().unwrap() = Some(Panel::Cursor);
                cx.notify();
            }))
    });
    div().flex().flex_none().items_center().gap(px(2.0)).px(px(4.0)).child(group).children(own)
}

pub struct Look {
    pub me: Person,
    pub here: Vec<Person>,
    pub listening: Vec<Person>,
    pub people: HashMap<u32, Person>,
    pub role: Role,
    pub fullscreen: bool,
}

// Before anything is drawn, so the address already looks the way it's used.
pub fn follow_focus(window: &mut gpui::Window, cx: &mut gpui::App) {
    let Some(field) = FIELD.with(|f| f.borrow().clone()) else { return };
    if LET_GO.with(|l| l.take()) {
        window.focus(&focus(cx), cx);
    }
    crate::page_tools::follow_focus(window, cx);
    let typing = field.read(cx).focus_handle.is_focused(window);
    FIELD_FOCUSED.with(|f| f.set(typing));
}

// The tabs and the address, and what's open over the page.
pub fn bar(host: u32, track: u8, b: &ChannelBrowser, look: Look, cx: &mut Context<Client>) -> (AnyElement, Option<AnyElement>) {
    use crate::{icons, theme as t};
    let Some(field) = &FIELD.with(|f| f.borrow().clone()) else { return (div().into_any_element(), None) };
    let page = page_of(host);
    let button = |id: &'static str, icon: &'static str, label: &'static str, action: Action| round_button(id, icon, label).on_click(move |_, _, _| act(host, track, (0, 0), &action));
    // Another tab has another address, even for someone about to type.
    let other_tab = IN_FIELD.with(|t| t.replace(page.at)) != page.at;
    if other_tab {
        IN_BAR.with(|b| b.set(false));
    }
    if other_tab || !FIELD_FOCUSED.with(|f| f.get()) {
        crate::composer::Composer::sync(field, &page.url, cx);
    }
    field.update(cx, |f, _| {
        f.on_enter = Some(std::rc::Rc::new(move |typed: &str| {
            if let Some(url) = si::address(typed) {
                act(host, track, (0, 0), &Action::Goto(url));
                LET_GO.with(|l| l.set(true));
            }
        }));
    });
    let shown = *PANEL.lock().unwrap();
    let panel = shown.map(|p| match p {
        Panel::Cursor => cursor_panel(&look.me, cx),
        Panel::Clear => clear_panel(host, track, cx),
        Panel::Close => close_panel(b, shut_panel, cx),
        Panel::Menu => menu(host, track, b, &look.role, cx),
        Panel::People => people_panel(&look.role, cx),
        Panel::Motion => crate::tab_motion::panel(shut_panel, cx),
        Panel::History => crate::page_tools::history(host, track, shut_panel, cx),
    });
    let full = look.fullscreen;
    let wide = wide_bar();
    let sound = crate::browser_tile::mute_button("browser-bar-mute", b, cx).map(|mute| {
        let slider = wide.then(|| crate::browser_tile::volume("browser-bar", b, cx)).flatten();
        div().flex().flex_none().items_center().gap(px(2.0)).when(wide, |d| d.w(px(190.0)).mr(px(6.0))).child(mute).children(slider)
    });
    let tools = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .px(px(10.0))
        .py(px(8.0))
        .bg(t::rgb(t::NEUTRAL_4))
        .child(button("browser-back", icons::CARET_LEFT_BOLD, tr("Back"), Action::Back))
        .child(button("browser-forward", icons::CARET_RIGHT_BOLD, tr("Forward"), Action::Forward))
        .child(button("browser-reload", icons::ARROWS_CLOCKWISE_BOLD, tr("Reload"), Action::Reload))
        .child(div().relative().flex().flex_1().min_w(px(0.0)).mx(px(6.0)).child(if page.is_empty_tab() && !IN_BAR.with(|b| b.get()) { address_stand_in(false, field, cx) } else { address(&page.url, false, field, cx) }).children(star(host, track, page.at)))
        .children(sound)
        .child(watchers(&look.me.name, &look.here, &look.listening, cx))
        .child(round_button("browser-menu-open", icons::DOTS_THREE_BOLD, tr("More")).when(shown.is_some(), |d| d.bg(t::rgb(t::NEUTRAL_6))).on_click(cx.listener(move |_, _, _, cx| {
            *PANEL.lock().unwrap() = shown.is_none().then_some(Panel::Menu);
            cx.notify();
        })));
    let window = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .px(px(10.0))
        // In line with the tabs, which stand on the row below.
        .pt(px(8.0))
        .child(round_button("browser-minimise", icons::MINUS_BOLD, tr(MINIMISE)).on_click(cx.listener(|this, _, window, cx| {
            this.set_voice_fullscreen(false, window, cx);
            crate::browser_tile::minimise(&mut this.shared.lock().expect("ui state"));
            cx.notify();
        })))
        .child(round_button("browser-fullscreen", if full { icons::CORNERS_IN_FILL } else { icons::CORNERS_OUT_FILL }, if full { tr("Exit fullscreen") } else { tr("Fullscreen") }).on_click(cx.listener(move |this, _, window, cx| {
            this.set_voice_fullscreen(!full, window, cx);
            cx.notify();
        })))
        .child(round_button("browser-exit", icons::X_BOLD, tr("Exit the browser")).on_click(cx.listener(|this, _, window, cx| exit(this, window, cx))));
    let handle = field.read(cx).focus_handle.clone();
    let tabs = strip(host, track, &page, &look, handle, cx);
    let top = div().flex().flex_none().items_center().child(div().flex_1().min_w(px(0.0)).child(tabs)).child(window);
    let bar = div().flex().flex_col().flex_none().child(top).child(tools).into_any_element();
    (bar, panel.map(|p| gpui::deferred(div().absolute().right(px(10.0)).top(px(104.0)).child(p)).with_priority(2).into_any_element()))
}

thread_local! {
    static FIELD: std::cell::RefCell<Option<gpui::Entity<crate::composer::Composer>>> = const { std::cell::RefCell::new(None) };
    static FIELD_FOCUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // On a new tab: whether the field is up in the bar, and not in the middle of the page.
    static IN_BAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static IN_FIELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    // Going somewhere hands the keyboard back to the page.
    static LET_GO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_shortcuts_work_on_the_shared_tabs() {
        let site = Site { url: String::new(), tabs: [4, 9].map(|id| Tab { id, ..Default::default() }).into(), at: 9, ..Default::default() };
        let key = |k: &'static str| tab_key(&gpui::Keystroke::parse(k).unwrap(), &site);
        assert_eq!((key("ctrl-t"), key("ctrl-w")), (Some(Action::NewTab), Some(Action::CloseTab(9))));
        assert_eq!((key("ctrl-tab"), key("ctrl-shift-tab")), (Some(Action::ShowTab(4)), Some(Action::ShowTab(4))));
        assert_eq!((key("t"), key("ctrl-alt-t")), (None, None));
    }

    #[test]
    fn the_new_tab_page_moves_up_when_the_page_is_low() {
        assert_eq!([984.0, 572.0, 420.0, 300.0].map(|h| new_tab_top(h).round()), [128.0, 74.0, 20.0, 16.0]);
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

    #[test]
    fn the_site_is_split_from_the_rest_of_its_address() {
        assert_eq!(split("https://www.example.com/trips?a=1"), ("example.com", "/trips?a=1"));
        assert_eq!((split("https://example.com/"), split("http://a.b?c"), split("")), (("example.com", ""), ("a.b", "?c"), ("", "")));
    }

    #[test]
    fn a_site_is_remembered_once_with_the_latest_page_first() {
        let mut all = vec![];
        let page = |url: &str, title: &str| Site { url: url.into(), at: 1, tabs: vec![Tab { id: 1, title: title.into(), ..Default::default() }], ..Default::default() };
        for (url, title) in [("https://a.b/1", "One"), ("https://c.d/", "Two"), ("https://a.b/2", "Three"), ("about:blank", "No"), ("https://e.f/", "")] {
            visit(&mut all, &page(url, title));
        }
        assert_eq!(all.iter().map(|v| v.title.as_str()).collect::<Vec<_>>(), ["Three", "Two"]);
    }

    #[test]
    fn leaving_closes_it_only_when_nobody_else_is_there() {
        let b = |here: &[&str], owner: Option<&str>| ChannelBrowser { here: here.iter().map(|h| h.to_string()).collect(), owner: owner.map(String::from), users: vec!["mia".into(), "leo".into()], ..Default::default() };
        assert!(closes_behind(&b(&["mia"], None), "mia") && closes_behind(&b(&["mia"], Some("mia")), "mia"));
        assert!(!closes_behind(&b(&["mia", "leo"], None), "mia") && !closes_behind(&b(&["leo"], Some("mia")), "leo") && !closes_behind(&b(&["tor"], None), "tor"));
    }
}
