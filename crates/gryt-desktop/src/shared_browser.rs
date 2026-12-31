use gryt_core::lang::{Msg, msg, tr};
use gryt_core::{trf, trn};
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Bounds, Context, Pixels, canvas, div, point, prelude::*, px};
use gryt_core::browser_icons::Icons;
use gryt_core::channel_browser::{ChannelBrowser, TRACK, sound_track};
use gryt_core::page_list::Point;
use gryt_core::session::Command;
use gryt_core::cursor_look::{self, CursorLook, Doing, SHAPES, SIZES, Shape};
use gryt_core::spring::{Preset, Spring};
use gryt_core::shared_input::{self as si, Action, Blob, Button, Head, Inbox, Joiner, Outbox, Quality};

use crate::Client;
use crate::ui::Release;

const GONE_AFTER: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(400);
// The point stays close to where it's told to be, and the name comes swinging after.
const POINT: Preset = Preset { stiffness: 2200.0, damping: 64.0, mass: 1.0 };
const TAG: Preset = Preset { stiffness: 620.0, damping: 30.0, mass: 1.0 };
const LEAN: Preset = Preset { stiffness: 420.0, damping: 20.0, mass: 1.0 };
const PRESS: Preset = Preset { stiffness: 900.0, damping: 30.0, mass: 1.0 };
const PRESSED_FOR: Duration = Duration::from_millis(120);
const SPARKS: Duration = Duration::from_millis(380);
// Degrees at full speed, and the windows a second that count as that.
const MOST_LEAN: f64 = 16.0;
const FULL_SPEED: f64 = 1.6;
// Springs settle within half of their own unit, so the window is counted in small parts.
const PARTS: f64 = 4000.0;
// The new tab is laid out from the top of its middle, so places there are counted from that. Pixels each way before it's enlarged.
const NEW_TAB_SPAN: f32 = 3000.0;
// A page may only reach a clipboard or open a file picker for someone who just acted on it.
const ASKED_FOR: Duration = Duration::from_secs(5);
const MAX_FILE: u64 = 100 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Motion {
    point: [Spring; 2],
    tag: [Spring; 2],
    lean: Spring,
}

impl Motion {
    fn new(at: (f32, f32)) -> Motion {
        let to = [f64::from(at.0) * PARTS, f64::from(at.1) * PARTS];
        Motion { point: to.map(|v| Spring::new(v, POINT)), tag: to.map(|v| Spring::new(v, TAG)), lean: Spring::new(0.0, LEAN) }
    }

    // Whether it's still moving.
    fn step(&mut self, at: (f32, f32), dt: f32) -> bool {
        let mut moving = false;
        for (i, to) in [at.0, at.1].into_iter().enumerate() {
            self.point[i].set_target(f64::from(to) * PARTS);
            moving |= self.point[i].step(f64::from(dt));
            self.tag[i].set_target(self.point[i].value);
            moving |= self.tag[i].step(f64::from(dt));
        }
        // It hangs from its point, so the rest of it stays behind when the point goes sideways.
        let speed = self.point[0].velocity / PARTS / FULL_SPEED;
        self.lean.set_target(if gryt_core::spring::reduced() { 0.0 } else { speed.clamp(-1.0, 1.0) * MOST_LEAN });
        moving | self.lean.step(f64::from(dt))
    }

    fn pose(&self) -> Pose {
        let of = |s: &[Spring; 2]| ((s[0].value / PARTS) as f32, (s[1].value / PARTS) as f32);
        let (at, tag) = (of(&self.point), of(&self.tag));
        Pose { at, drift: (tag.0 - at.0, tag.1 - at.1), lean: (self.lean.value as f32).to_radians() }
    }
}

// Where a cursor is, how far its name is behind, and its angle.
#[derive(Clone, Copy, Default)]
struct Pose {
    at: (f32, f32),
    drift: (f32, f32),
    lean: f32,
}

struct Cursor {
    look: CursorLook,
    to: u32,
    at: (f32, f32),
    motion: Motion,
    heard: Instant,
    stamp: u32,
    doing: Doing,
    pressed: Option<Instant>,
    drawn: Drawn,
    // Both in PARTS: how far it's pressed in, and how far a new shape has come.
    push: Spring,
    swap: Spring,
}

impl Cursor {
    fn new(to: u32, at: (f32, f32), heard: Instant, stamp: u32) -> Cursor {
        let look = CursorLook::default();
        Cursor { look, to, at, motion: Motion::new(at), heard, stamp, doing: Doing::default(), pressed: None, drawn: Drawn::Own(look.shape), push: Spring::new(0.0, PRESS), swap: Spring::new(PARTS, PRESS) }
    }

    // What it looks like now, and whether that's still changing.
    fn touch(&mut self, on: Point, now: Instant, dt: f32) -> (Touched, bool) {
        let drawn = match on {
            Point::Press => Drawn::Hand,
            Point::Write => Drawn::Write,
            Point::Nothing => Drawn::Own(self.look.shape),
        };
        if drawn != self.drawn {
            self.drawn = drawn;
            self.swap = Spring::new(if gryt_core::spring::reduced() { PARTS } else { 0.0 }, PRESS);
            self.swap.set_target(PARTS);
        }
        let since = self.pressed.map(|p| now.duration_since(p)).filter(|s| *s < SPARKS);
        self.push.set_target(if self.doing.held || since.is_some_and(|s| s < PRESSED_FOR) { PARTS } else { 0.0 });
        let moving = self.push.step(f64::from(dt)) | self.swap.step(f64::from(dt)) | since.is_some();
        let scale = (0.7 + 0.3 * self.swap.value / PARTS) * (1.0 - 0.1 * self.push.value / PARTS);
        (Touched { drawn, scale: scale as f32, sparks: since.map(|s| s.as_secs_f32() / SPARKS.as_secs_f32()) }, moving)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Drawn {
    Own(Shape),
    Hand,
    Write,
}

#[derive(Clone, Copy)]
struct Touched {
    drawn: Drawn,
    scale: f32,
    // From 0 to 1 while they fly.
    sparks: Option<f32>,
}

impl Touched {
    fn still(shape: Shape) -> Touched {
        Touched { drawn: Drawn::Own(shape), scale: 1.0, sparks: None }
    }
}

#[derive(Clone, Default)]
struct Site {
    url: String,
    tabs: Vec<Tab>,
    at: u32,
    // The tab the picture is of, and who looks at another one on their own.
    streamed: u32,
    looks: HashMap<u32, u32>,
    quality: Option<Quality>,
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
}

impl Tab {
    fn read(v: &serde_json::Value) -> Option<Tab> {
        let number = |i: usize| v[i].as_u64().unwrap_or(0) as u32;
        Some(Tab { id: v[0].as_u64()? as u32, title: v[1].as_str()?.into(), icon: number(2) as u16, playing: number(3) != 0, muted: v[5].as_u64().map(|m| m != 0) })
    }

    fn of(t: &gryt_core::tab_book::Leaf) -> Tab {
        Tab { id: t.id, title: t.title.clone(), icon: t.icon, playing: t.playing, muted: Some(t.muted) }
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
    cursors: HashMap<u32, Cursor>,
    pages: HashMap<u32, Site>,
    icons: Icons,
    pictures: HashMap<u16, std::sync::Arc<gpui::Image>>,
    visited: Vec<Visited>,
    out: HashMap<u32, Outbox>,
    moved: Option<(u32, u8, (u16, u16))>,
    doing: Doing,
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
                let c = r.cursors.entry(sender).or_insert_with(|| Cursor { doing: Doing::read(body), ..Cursor::new(head.to, at, now, head.seq.wrapping_sub(1)) });
                if (head.seq.wrapping_sub(c.stamp) as i32) <= 0 && c.heard.elapsed() < GONE_AFTER {
                    return false;
                }
                let gap = now.duration_since(c.heard).as_micros() as u64;
                if now.duration_since(c.heard) > GONE_AFTER {
                    c.motion = Motion::new(at);
                }
                (c.to, c.at, c.heard, c.stamp) = (head.to, at, now, head.seq);
                c.look = CursorLook::from_bytes(body);
                let doing = Doing::read(body);
                if doing.presses != c.doing.presses {
                    c.pressed = Some(now);
                }
                if doing.new_tab != c.doing.new_tab {
                    c.motion = Motion::new(at);
                }
                c.doing = doing;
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
            let page = Site { url: text("url"), tabs: v["tabs"].as_array().into_iter().flatten().filter_map(Tab::read).take(40).collect(), at: v["at"].as_u64().unwrap_or(0) as u32, streamed: v["at"].as_u64().unwrap_or(0) as u32, looks: v["looks"].as_array().into_iter().flatten().filter_map(|l| Some((l[0].as_u64()? as u32, l[1].as_u64()? as u32))).collect(), quality: v["quality"].as_u64().and_then(|q| Quality::from_byte(q as u8)), stats: v["stats"].as_array().into_iter().flatten().filter_map(|n| n.as_u64().map(|n| n as u32)).collect(), trouble: (v["trouble"][0].as_u64().unwrap_or(0) as u32, v["trouble"][1].as_str().unwrap_or_default().into()), over: (v["over"][0].as_u64().unwrap_or(0) as u32, v["over"][1].as_u64().unwrap_or(0) as u8, v["over"][2].as_str().unwrap_or_default().into()) };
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
    *TOLD.lock().unwrap() = None;
    room(|r| {
        let old = std::mem::take(r);
        (r.pages, r.icons, r.pictures, r.visited) = (old.pages, old.icons, old.pictures, old.visited);
        r.out = old.out.into_iter().map(|(host, o)| (host, o.again())).collect();
    });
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
    if NOT_YOURS.lock().unwrap().is_some() {
        if !matches!(action, Action::Up { .. } | Action::KeyUp { .. } | Action::Wheel { .. }) {
            held_back();
        }
        return;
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
        r.out.entry(host).or_default().push(host, track, at, action, Instant::now())
    });
    if let Some(b) = send {
        crate::video_receive::request(b);
    }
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
            if let Some(group) = b.group_of(tab) {
                crate::tab_book::seen(host, group, tab);
                site.tabs = b.mine(&me, group).into_iter().map(Tab::of).collect();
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
    let at = ((number(1) * 65535.0) as u16, (number(2) * 65535.0) as u16);
    match words.first().copied() {
        Some("move") => moved(host, 1, at),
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
                let _ = commands.send(Command::ShareBrowser { host: host_id(), everyone: words.get(1) == Some(&"on") });
            }
        }
        Some("let") => {
            if let (Some((_, commands)), Some(user)) = (SERVER.lock().unwrap().clone(), words.get(1)) {
                let _ = commands.send(Command::LetIntoBrowser { host: host_id(), user: user.to_string(), on: words.get(2) != Some(&"out") });
            }
        }
        Some(word @ ("choose" | "open" | "join" | "agree" | "leave" | "close")) => {
            let Some((b, commands)) = SERVER.lock().unwrap().clone() else { return json!({ "error": "no browser on this server" }) };
            match word {
                "choose" => CHOOSING.store(true, std::sync::atomic::Ordering::Relaxed),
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
            *PANEL.lock().unwrap() = words.get(1).map(|w| match *w { "history" => Panel::History, "clear" => Panel::Clear, "menu" => Panel::Menu, "close" => Panel::Close, _ => Panel::Cursor });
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
            "server": SERVER.lock().unwrap().as_ref().map(|(b, _)| json!({ "available": b.available, "channel": b.channel, "live": b.live, "here": b.here, "users": b.users, "keptOut": b.kept_out })),
            "tabs": r.pages.get(&host).map(|p| p.tabs.iter().map(|t| json!([t.id, t.title, t.icon, t.playing])).collect::<Vec<_>>()),
            "book": book,
            "icons": r.pictures.len(),
            "heardOnly": SERVER.lock().unwrap().as_ref().map(|(b, _)| crate::video_receive::heard_only(&b.host, TRACK)),
            "at": r.pages.get(&host).map(|p| p.at), "looks": r.pages.get(&host).map(|p| p.looks.clone()), "me": crate::video_receive::sender_of(&ME.lock().unwrap()),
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

struct Told {
    host: u32,
    size: (u16, u16),
    since: Instant,
    sent: bool,
}

static TOLD: Mutex<Option<Told>> = Mutex::new(None);
const SETTLED: Duration = Duration::from_millis(250);

// Tells the browser how big its page is here, once that has stopped changing. Returns whether to look again.
fn fits(host: u32, track: u8, size: (u16, u16)) -> bool {
    let mut told = TOLD.lock().unwrap();
    let t = match told.as_mut().filter(|t| t.host == host && t.size == size) {
        Some(t) => t,
        None => told.insert(Told { host, size, since: Instant::now(), sent: false }),
    };
    if t.sent || NOT_YOURS.lock().unwrap().is_some() {
        return false;
    }
    t.sent = t.since.elapsed() >= SETTLED;
    if t.sent {
        act(host, track, (0, 0), &Action::Window { width: size.0, height: size.1 });
    }
    !t.sent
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
    let page_drawn = crate::drawn_page::live(host, shared.at, &site);
    *VIEW.lock().unwrap() = page_drawn.as_ref().map(|p| (p.view[0] as u32, p.view[1] as u32)).filter(|v| v.0 > 0 && v.1 > 0);
    let over = page_drawn.as_ref().map_or(shared.over.clone(), |p| p.over.clone());
    let over = (me() == over.0).then_some((over.1, over.2));
    if let Some([x, y]) = page_drawn.as_ref().and_then(|_| crate::drawn_page::news(Instant::now())) {
        act(host, track, (0, 0), &Action::Place { x: x as u32, y: y as u32 });
    }
    let on_wheel = page_drawn.clone();
    let handle = focus(cx);
    let on_click = handle.clone();
    let press = move |e: &gpui::MouseDownEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
        cx.stop_propagation();
        window.focus(&on_click, cx);
        crate::browser_page_menu::pressed(e.position);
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
        .cursor(crate::browser_page_menu::pointer(over.as_ref().map_or(0, |o| o.0)))
        .child(
            canvas(
                move |b, window, _| {
                    *AREA.lock().unwrap() = Some(b);
                    if fits(host, track, (f32::from(b.size.width) as u16, f32::from(b.size.height) as u16)) {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .on_mouse_move(move |e, _, _| {
            if let Some(at) = on_page(e.position, picture_of(underlay), e.pressed_button.is_some()) {
                moved(host, track, at);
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
            act(host, track, at, &Action::Wheel { dx: steps(delta.x), dy: steps(delta.y), mods: mods_of(&e.modifiers) });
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
            act(host, track, (0, 0), &Action::KeyDown { key: k.key.clone(), text, mods: mods_of(&k.modifiers) });
        })
        .on_key_up(move |e, _, cx| {
            cx.stop_propagation();
            act(host, track, (0, 0), &Action::KeyUp { key: e.keystroke.key.clone(), mods: mods_of(&e.keystroke.modifiers) });
        });
    for b in [gpui::MouseButton::Left, gpui::MouseButton::Middle, gpui::MouseButton::Right] {
        d = d.on_mouse_down(b, press.clone()).on_mouse_up(b, lift).on_mouse_up_out(b, lift);
    }
    let link = over.filter(|o| !o.1.is_empty()).map(|o| crate::browser_page_menu::link(o.1));
    let drawn = page_drawn.clone().map(|p| crate::drawn_page::view(p, drawn_from, me(), (shared.at == shared.streamed).then_some(underlay), move |b| picture_in(b, picture_of(underlay))));
    d.children(drawn).child(cursors(host, move |b| picture_in(b, picture_of(underlay)), beside(people, &shared), On::Page(page_drawn))).children(link).children(crate::browser_page_menu::menu(page, site, cx)).into_any_element()
}

#[derive(Clone)]
pub struct Person {
    pub name: String,
    pub worn: Option<String>,
    pub picture: Option<std::sync::Arc<gpui::Image>>,
}

impl Person {
    fn color(&self, look: &CursorLook) -> [u8; 3] {
        look.color.or_else(|| self.picture_color()).unwrap_or_else(|| {
            let hue = gryt_core::tile_tint::tile_tint(&self.name, None, Some((Some(&self.name), self.worn.as_deref()))).hue / 360.0;
            let c = gpui::Rgba::from(gpui::hsla(hue as f32, 0.68, 0.56, 1.0));
            [c.r, c.g, c.b].map(|v| (v * 255.0) as u8)
        })
    }
}

impl Person {
    // Worked out once for each picture. Until then, and for a grey one, the colour comes from the name.
    fn picture_color(&self) -> Option<[u8; 3]> {
        static KNOWN: Mutex<Option<HashMap<u64, Option<[u8; 3]>>>> = Mutex::new(None);
        // An owl has its own colour already.
        let picture = self.picture.as_ref().filter(|_| self.worn.as_ref().is_none_or(String::is_empty))?;
        let mut known = KNOWN.lock().unwrap();
        let known = known.get_or_insert_with(Default::default);
        if let Some(color) = known.get(&picture.id) {
            return *color;
        }
        known.insert(picture.id, None);
        let picture = picture.clone();
        std::thread::spawn(move || {
            // The same colour the profile card suggests for this picture.
            let color = crate::images::decode(&picture.bytes).and_then(|p| {
                let p = p.into_rgba8();
                cursor_look::rgb(crate::card_page::read_pixels(&p, p.width() as usize, p.height() as usize).first()?)
            });
            KNOWN.lock().unwrap().get_or_insert_with(Default::default).insert(picture.id, color);
            crate::wake();
        });
        None
    }
}

fn paint_of([r, g, b]: [u8; 3]) -> gpui::Rgba {
    gpui::rgb(u32::from_be_bytes([0, r, g, b]))
}

pub static HIDE_CURSORS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// How far from the edge the picture of somebody out of view sits, and how close two of them can be.
const EDGE: f32 = 30.0;
const APART: f32 = 46.0;

// Where on the edge someone out of view is shown, and which way the arrow points. Everything is in this window's own pixels.
fn edge(at: (f32, f32), size: (f32, f32)) -> ((f32, f32), f32) {
    let inside = |v: f32, long: f32| v.clamp(EDGE.min(long / 2.0), (long - EDGE).max(long / 2.0));
    let spot = (inside(at.0, size.0), inside(at.1, size.1));
    (spot, (at.1 - spot.1).atan2(at.0 - spot.0))
}

// Two people the same way out sit next to each other rather than on top.
fn spread(spots: &mut [((f32, f32), f32)], size: (f32, f32)) {
    for i in 1..spots.len() {
        let (done, rest) = spots.split_at_mut(i);
        let at = &mut rest[0].0;
        while done.iter().any(|(d, _)| (d.0 - at.0).hypot(d.1 - at.1) < APART - 0.5) {
            // Along the edge it's on, and back from the other end when there's no more room.
            let across = at.1 <= EDGE + 0.5 || at.1 >= size.1 - EDGE - 0.5;
            let (v, long) = if across { (&mut at.0, size.0) } else { (&mut at.1, size.1) };
            *v += APART;
            if *v > long - EDGE {
                *v = EDGE;
                break;
            }
        }
    }
}

fn out_of_view(who: &Person, look: &CursorLook, angle: f32) -> gpui::Stateful<gpui::Div> {
    let color = paint_of(who.color(look));
    let far = px(25.0);
    let turn = gpui::Transformation::rotate(gpui::radians(angle)).with_translation(point(far * angle.cos(), far * angle.sin()));
    div()
        .id("cursor-out-of-view")
        .role(gpui::Role::Button)
        .aria_label(who.name.clone())
        .relative()
        .size(px(36.0))
        .cursor_pointer()
        .child(gpui::svg().path(crate::icons::CARET_RIGHT_FILL).absolute().top(px(10.0)).left(px(10.0)).size(px(16.0)).text_color(color).with_transformation(turn))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .border(px(3.0))
                .border_color(color)
                .bg(color)
                .shadow(vec![gpui::BoxShadow { color: gpui::black().opacity(0.3), offset: point(px(0.0), px(2.0)), blur_radius: px(6.0), spread_radius: px(0.0), inset: false }])
                .child(crate::ui::avatar_for(&who.name, who.worn.as_deref(), who.picture.clone(), 30.0)),
        )
}

const SIDES: [f32; 3] = [22.0, 28.0, 36.0];

fn art(what: Drawn) -> (&'static str, &'static str) {
    let shape = match what {
        Drawn::Hand => return ("icons/cursor-hand.svg", "icons/cursor-hand-rim.svg"),
        Drawn::Write => return ("icons/cursor-write.svg", "icons/cursor-write-rim.svg"),
        Drawn::Own(shape) => shape,
    };
    match shape {
        Shape::Arrow => ("icons/cursor-arrow.svg", "icons/cursor-arrow-rim.svg"),
        Shape::Kite => ("icons/cursor-kite.svg", "icons/cursor-kite-rim.svg"),
        Shape::Dot => ("icons/cursor-dot.svg", "icons/cursor-dot-rim.svg"),
        Shape::Star => ("icons/cursor-star.svg", "icons/cursor-star-rim.svg"),
    }
}

// Where in its picture a cursor points: the tip of the arrows, the middle of the others.
fn tip_of(what: Drawn, side: f32) -> (f32, f32) {
    match what {
        Drawn::Hand => (side * 10.5 / 24.0, side * 1.6 / 24.0),
        Drawn::Own(Shape::Arrow | Shape::Kite) => (side * 4.0 / 24.0, side * 3.0 / 24.0),
        Drawn::Write | Drawn::Own(Shape::Dot | Shape::Star) => (side / 2.0, side / 2.0),
    }
}

fn shape_art(what: Drawn, side: f32, color: gpui::Rgba, lean: f32, scale: f32) -> gpui::Div {
    let (fill, rim) = art(what);
    // Pictures turn about their middle, so it's moved back until the tip is where it was.
    let (tip, (sin, cos)) = (tip_of(what, side), lean.sin_cos());
    let (sin, cos) = (sin * scale, cos * scale);
    let from = (tip.0 - side / 2.0, tip.1 - side / 2.0);
    let turn = gpui::Transformation::rotate(gpui::radians(lean)).with_translation(point(px(from.0 - (cos * from.0 - sin * from.1)), px(from.1 - (sin * from.0 + cos * from.1)))).with_scaling(gpui::size(scale, scale));
    let layer = |path: &'static str, down: f32, color: gpui::Hsla| gpui::svg().path(path).absolute().top(px(down)).left_0().size(px(side)).text_color(color).with_transformation(turn);
    div()
        .relative()
        .flex_none()
        .size(px(side))
        .child(layer(rim, side / 16.0, gpui::black().opacity(0.28)))
        .child(layer(rim, 0.0, gpui::white()))
        .child(layer(fill, 0.0, color.into()))
}

fn sparks(t: f32, tip: (f32, f32), side: f32, color: gpui::Rgba) -> gpui::Div {
    let out = 1.0 - (1.0 - t).powi(3);
    let (scale, wide) = (if gryt_core::spring::reduced() { 1.0 } else { 0.4 + 0.7 * out }, side * 64.0 / 34.0);
    let layer = |path: &'static str, color: gpui::Hsla| gpui::svg().path(path).absolute().inset_0().size(px(wide)).text_color(color).with_transformation(gpui::Transformation::scale(gpui::size(scale, scale)));
    div()
        .absolute()
        .left(px(tip.0 - wide / 2.0))
        .top(px(tip.1 - wide / 2.0))
        .size(px(wide))
        .opacity(((1.0 - t) / 0.45).min(1.0))
        .child(layer("icons/cursor-sparks-rim.svg", gpui::white()))
        .child(layer("icons/cursor-sparks.svg", color.into()))
}

fn pointer(who: &Person, look: &CursorLook, touched: Touched, lean: f32, drift: (f32, f32)) -> gpui::Div {
    use crate::theme as t;
    let side = SIDES[usize::from(look.size.min(2))];
    let k = side / 28.0;
    let color = who.color(look);
    let ink = if cursor_look::dark_ink(color) { gpui::rgb(0x16171c) } else { gpui::rgb(0xffffff) };
    let name: String = who.name.chars().take(24).collect();
    // Their name stays where it was when the shape changes.
    let (tip, usual) = (tip_of(touched.drawn, side), tip_of(Drawn::Own(look.shape), side));
    let tag = div()
        .absolute()
        .left(px(side * 0.68 + tip.0 - usual.0 + drift.0))
        .top(px(side * 0.74 + tip.1 - usual.1 + drift.1))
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
    div().relative().size(px(side)).children(touched.sparks.map(|t| sparks(t, tip, side, paint_of(color)))).child(shape_art(touched.drawn, side, paint_of(color), lean, touched.scale)).child(tag)
}

enum On {
    Page(Option<std::sync::Arc<gryt_core::page_list::Page>>),
    NewTab,
}

// Those who look at the same tab.
fn beside(people: HashMap<u32, Person>, site: &Site) -> HashMap<u32, Person> {
    people.into_iter().filter(|(id, _)| tab_of(site, *id) == site.at).collect()
}

fn cursors(host: u32, area_in: impl Fn(Bounds<Pixels>) -> Bounds<Pixels> + 'static, people: HashMap<u32, Person>, on: On) -> impl IntoElement {
    let (new_tab, page) = match on {
        On::Page(page) => (false, page),
        On::NewTab => (true, None),
    };
    // Someone further down the page points at what's there, not at what's in this window.
    let there = page.clone();
    let on_screen = move |id: u32, (x, y): (f32, f32), size: (f32, f32)| {
        if new_tab {
            let (span, (left, top)) = new_tab_from(size);
            return ((left + (x - 0.5) * span) / size.0.max(1.0), (top + (y - 0.5) * span) / size.1.max(1.0));
        }
        let Some(p) = &page else { return (x, y) };
        let (theirs, mine) = (p.place_of(id), crate::drawn_page::scrolled());
        (x + (theirs[0] - mine[0]) / p.view[0].max(1.0), y + (theirs[1] - mine[1]) / p.view[1].max(1.0))
    };
    canvas(
        move |bounds, window, cx| {
            if HIDE_CURSORS.load(std::sync::atomic::Ordering::Relaxed) {
                return vec![];
            }
            let now = Instant::now();
            let area = area_in(bounds);
            let size = (f32::from(area.size.width), f32::from(area.size.height));
            let points_at = |id: u32, at: (f32, f32)| match &there {
                Some(p) => p.pointed(id, at),
                None if new_tab => {
                    let (x, y) = on_screen(id, at, size);
                    let spot = area.origin + point(px(x * size.0), px(y * size.1));
                    NEW_TAB_TOUCH.lock().unwrap().iter().rev().find(|(b, _)| b.contains(&spot)).map_or(Point::Nothing, |t| t.1)
                }
                None => Point::Nothing,
            };
            let (span, _) = new_tab_from(size);
            let drift_of = if new_tab { (span, span) } else { size };
            let (drawn, moving) = room(|r| {
                let dt = r.painted.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
                let mut moving = false;
                let mut drawn = vec![];
                for (id, c) in r.cursors.iter_mut().filter(|(id, c)| **id != host && c.to == host && c.doing.new_tab == new_tab && people.contains_key(id)) {
                    let quiet = now.duration_since(c.heard);
                    if quiet >= GONE_AFTER {
                        continue;
                    }
                    let going = c.motion.step(c.at, dt);
                    let left = GONE_AFTER - quiet;
                    let pose = c.motion.pose();
                    let (touched, changing) = c.touch(points_at(*id, pose.at), now, dt);
                    moving |= going || changing || left < FADE;
                    drawn.push((*id, pose, (c.look, touched), (left.as_secs_f32() / FADE.as_secs_f32()).min(1.0)));
                }
                drawn.sort_by_key(|d| d.0);
                (drawn, moving)
            });
            if moving {
                window.request_animation_frame();
            }
            let (here, out): (Vec<_>, Vec<_>) = drawn.into_iter().map(|(id, pose, look, alpha)| (id, Pose { at: on_screen(id, pose.at, size), ..pose }, look, alpha)).partition(|(_, pose, ..)| (0.0..=1.0).contains(&pose.at.0) && (0.0..=1.0).contains(&pose.at.1));
            let mut spots: Vec<_> = out.iter().map(|(_, p, ..)| edge((p.at.0 * size.0, p.at.1 * size.1), size)).collect();
            spread(&mut spots, size);
            let far = out.into_iter().zip(spots).filter_map(|((id, _, look, alpha), ((x, y), angle))| {
                let page = there.clone()?;
                let mut drawing = out_of_view(people.get(&id)?, &look.0, angle)
                    .opacity(alpha)
                    .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        crate::drawn_page::go(&page, page.place_of(id));
                        window.refresh();
                    })
                    .into_any_element();
                let room = gpui::size(gpui::AvailableSpace::MinContent, gpui::AvailableSpace::MinContent);
                drawing.prepaint_as_root(area.origin + point(px(x - 18.0), px(y - 18.0)), room, window, cx);
                Some(drawing)
            }).collect::<Vec<_>>();
            here
                .into_iter()
                .filter_map(|(id, pose, (look, touched), alpha)| {
                    let (x, y) = pose.at;
                    let (dx, dy) = tip_of(touched.drawn, SIDES[usize::from(look.size.min(2))]);
                    let at = area.origin + point(area.size.width * x - px(dx), area.size.height * y - px(dy));
                    let mut drawing = pointer(people.get(&id)?, &look, touched, pose.lean, (pose.drift.0 * drift_of.0, pose.drift.1 * drift_of.1)).opacity(alpha).into_any_element();
                    drawing.prepaint_as_root(at, gpui::size(gpui::AvailableSpace::MinContent, gpui::AvailableSpace::MinContent), window, cx);
                    Some(drawing)
                })
                .chain(far)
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

pub fn choose() {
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
    let why = (!b.host.is_empty() && !b.may_use(&st.me)).then(|| trf!("Only people {owner} lets in can use this browser.", owner));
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
    Open { private: bool },
    Join { opened: i64 },
}

static ASKING: Mutex<Option<Ask>> = Mutex::new(None);
static AGREED: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
static AGREED_TO_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn go_on(commands: &Commands) {
    use std::sync::atomic::Ordering;
    let Some(ask) = ASKING.lock().unwrap().take() else { return };
    match ask {
        Ask::Open { private } => {
            *PICKED.lock().unwrap() = None;
            AGREED_TO_OPEN.store(true, Ordering::Relaxed);
            JOIN_WHEN_LIVE.store(true, Ordering::Relaxed);
            let _ = commands.send(Command::OpenBrowser { private });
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
        .child(div().text_size(px(18.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::BOLD).child(tr("Open a browser")))
        .child(
            div()
                .flex()
                .gap_3()
                .children(view.may_in_call("open_private_browser").then(|| kind("browser-private", icons::EYE_SLASH_FILL, tr("Private"), PRIVATE.map(tr), true, cx)))
                .children(view.may_in_call("open_public_browser").then(|| kind("browser-public", icons::USERS_THREE_FILL, tr("Public"), PUBLIC.map(tr), false, cx))),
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
    msg("Only you can use it until you let someone in."),
    msg("People in the channel can join and watch."),
];
const PUBLIC: [Msg; 3] = [
    msg("Starts empty. Everyone who joins can use it."),
    msg("If someone signs in to a site, everyone in the browser can use that account until it closes."),
    msg("Everything in it is deleted when everyone leaves."),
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
    if open { b.may_join(&view.me) } else { b.available && ["open_private_browser", "open_public_browser"].iter().any(|p| view.may_in_call(p)) }
}

pub fn call_button(view: &crate::Shared, small: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::call_controls::State;
    if !shows_call_button(view) {
        return None;
    }
    let b = view.browser.clone();
    let open = view.in_voice.as_deref().is_some_and(|v| b.is_open_in(v));
    let inside = open && b.live && crate::browser_tile::inside(&b);
    let label = match (open, inside) {
        (false, _) => tr("Open a browser"),
        (true, false) => tr("Join the browser"),
        (true, true) => tr("The browser: hide it, stop watching or change its volume"),
    };
    let menu = view.in_voice.as_deref().filter(|_| inside).and_then(|c| crate::browser_tile::menu(crate::browser_tile::From::Button, view, &b, c, true, cx));
    let shut = menu.is_none();
    let click = cx.listener(move |_: &mut Client, e: &gpui::MouseDownEvent, _, cx| {
        match (open, inside) {
            (_, true) => crate::browser_tile::open_from_button(e.position),
            (true, _) => join(&b),
            _ => CHOOSING.store(true, std::sync::atomic::Ordering::Relaxed),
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
pub fn door(b: &ChannelBrowser, owner: Option<&str>, people: Vec<Person>, kept_out: bool, can_join: bool, small: bool, cx: &mut Context<Client>) -> gpui::Div {
    use crate::{icons, theme as t, ui};
    let who = match people.as_slice() {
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
    let b = b.clone();
    base.child(icons::icon(icons::GLOBE_BOLD, 32.0, t::TEXT))
        .child(div().text_size(px(t::TEXT_SM)).font_weight(gpui::FontWeight::BOLD).text_color(t::rgb(t::TEXT)).child(owner.map_or(tr("Public browser").to_string(), |o| trf!("{name}\u{2019}s browser", name = o))))
        .when(!people.is_empty(), |d| d.child(faces(&people, 24.0, t::SURFACE_RAISED)))
        .child(div().max_w_full().px_2().text_center().when(!kept_out, |d| d.truncate()).text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(if b.live { who } else { tr("Starting\u{2026}").into() }))
        .when(can_join && !kept_out && b.live, |d| {
            d.child(ui::button("browser-join", ui::Tone::Primary, ui::Size::Small).child(tr("Join")).on_release(cx.listener(move |_, _, _, cx| {
                join(&b);
                cx.notify();
            })))
        })
}

const PICTURES: [(Msg, Msg); 3] = [(msg("Auto"), msg("Sharp for reading, smooth when a video plays.")), (msg("Sharp"), msg("Every letter crisp. Fewer pictures a second.")), (msg("Smooth"), msg("Best for video and games."))];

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
    match room(|r| r.pictures.get(&key).cloned()) {
        Some(picture) => gpui::img(picture).flex_none().size(px(side)).into_any_element(),
        None => crate::icons::icon(crate::icons::GLOBE_BOLD, side, crate::theme::MUTED),
    }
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
    Menu,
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
            .child(site_icon(tab.icon, 16.0))
            .child(div().flex_1().min_w(px(0.0)).truncate().child(title))
            .children((tab.playing || tab.muted == Some(true)).then(|| speaker(host, track, tab, on)))
            .children((!here.is_empty()).then(|| div().id(("browser-tab-here", u64::from(id))).flex_none().tooltip(crate::ui::tip(gryt_core::lang::list(&here.iter().map(|p| p.name.clone()).collect::<Vec<_>>()))).child(faces(&here[..here.len().min(3)], 18.0, if on { t::NEUTRAL_4 } else { t::NEUTRAL_2 }))))
            .children(crate::tab_book::decides(host).then(||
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
    let group = crate::tab_book::of(host).and_then(|b| b.group_of(site.at));
    let decides = crate::tab_book::decides(host);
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
                .children(crate::colour_picker::is_open(COLOR_KEY).then(|| crate::colour_picker::popup(&cursor_look::hex(own), cx)).flatten()),
        )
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
        .child(label(tr("Size")))
        .child(div().flex().gap_1().children(SIZES.iter().enumerate().map(|(i, name)| {
            choice(("browser-cursor-size", i as u64), gryt_core::lang::tr(*name), usize::from(look.size) == i, div().child(gryt_core::lang::tr(*name)).into_any_element()).on_click(cx.listener(move |_, _, _, cx| {
                set_look(|l| l.size = i as u8);
                cx.notify();
            }))
        })))
        .child(
            div().mt_4().flex().items_center().justify_between().text_size(px(t::TEXT_SM)).child(tr("Show your name")).child(ui::switch("browser-cursor-name", look.named).cursor_pointer().on_click(cx.listener(|_, _, _, cx| {
                set_look(|l| l.named = !l.named);
                cx.notify();
            }))),
        )
        .into_any_element()
}

// Closes what's open over the page, if anything is. Escape does this before it leaves the browser.
pub fn shut_top() -> bool {
    PANEL.lock().unwrap().take().is_some() || crate::tab_book::shut() || crate::page_tools::shut_find()
}

fn shut_panel() {
    *PANEL.lock().unwrap() = None;
}

// Asks before closing it for everyone, from its own menu and from the channel list.
pub fn close_panel(private: bool, shut: fn(), cx: &mut Context<Client>) -> AnyElement {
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
        .child(ui::popover_description(if private { tr("Your tabs and sign-ins are saved for next time.") } else { tr("Closes it for everyone in the channel and deletes everything in it.") }))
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

fn let_in(role: &Role, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use crate::{theme as t, ui};
    let row = |face: Option<AnyElement>, name: String, end: AnyElement| {
        div().flex().items_center().gap_3().min_h(px(42.0)).px(px(10.0)).children(face).child(div().flex_1().min_w(px(0.0)).truncate().child(name)).child(div().flex_none().child(end)).into_any_element()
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
    if role.others.is_empty() {
        return vec![div().px(px(10.0)).py(px(6.0)).text_color(t::rgb(t::MUTED)).child(tr("You're the only one in the call.")).into_any_element()];
    }
    let mut rows = vec![row(None, tr("Everyone here").into(), switch("browser-everyone".into(), role.everyone, Command::ShareBrowser { host: host_id(), everyone: !role.everyone }, cx))];
    rows.extend(role.others.iter().map(|o| {
        let face = ui::avatar_for(&o.who.name, o.who.worn.as_deref(), o.who.picture.clone(), 26.0).into_any_element();
        let end = if o.kept_out {
            div().text_size(px(t::TEXT_XS)).text_color(t::rgb(t::MUTED)).child(tr("Can't join browsers")).into_any_element()
        } else {
            switch(gpui::ElementId::Name(format!("browser-let-{}", o.id).into()), o.uses, Command::LetIntoBrowser { host: host_id(), user: o.id.clone(), on: !o.uses }, cx)
        };
        row(Some(face), o.who.name.clone(), end)
    }));
    rows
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
    // An older server doesn't say what it is, and can't change it.
    if let Some(now) = page_of(host).quality.filter(|_| role.may_close) {
        rows.push(title(tr("Picture")));
        rows.push(
            div()
                .flex()
                .flex_none()
                .gap(px(2.0))
                .mx(px(6.0))
                .p(px(4.0))
                .rounded(px(t::radius_md()))
                .bg(t::rgb(t::NEUTRAL_1))
                .children(PICTURES.iter().enumerate().map(|(i, (label, _))| {
                    let (q, on) = (Quality::ALL[i], Quality::ALL[i] == now);
                    div()
                        .id(("browser-quality", i as u64))
                        .role(gpui::Role::RadioButton)
                        .aria_label(tr(*label))
                        .flex()
                        .flex_1()
                        .h(px(34.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(9.0))
                        .cursor_pointer()
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .map(|d| if on { d.bg(t::rgb(t::NEUTRAL_6)) } else { d.text_color(t::rgb(t::MUTED)).hover(|s| s.bg(t::rgb(t::NEUTRAL_4))) })
                        .child(tr(*label))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            act(host, track, (0, 0), &Action::Quality(q));
                            room(|r| r.pages.get_mut(&host).map(|p| p.quality = Some(q)));
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        );
        rows.push(div().px(px(10.0)).pt(px(7.0)).text_size(px(13.0)).text_color(t::rgb(t::MUTED)).child(tr(PICTURES[now as usize].1)).into_any_element());
        rows.push(line());
    }
    if let Some(v) = crate::browser_tile::volume("browser-menu", b, cx) {
        rows.push(title(tr("Sound")));
        rows.push(div().flex().items_center().gap_2().pr(px(14.0)).children(crate::browser_tile::mute_button("browser-menu-mute", b, cx)).child(v).into_any_element());
        rows.push(line());
    }
    if role.mine {
        rows.push(title(tr("Who can use it")));
        rows.extend(let_in(role, cx));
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
        if let Some(on) = crate::page_tools::marked(host, tab) {
            rows.push(item("browser-mark", icons::BOOKMARK_SIMPLE_FILL, if on { tr("Remove the bookmark") } else { tr("Bookmark this page") }, false).on_click(cx.listener(move |_, _, _, cx| {
                shut();
                crate::page_tools::mark(host, track, tab);
                cx.notify();
            })).into_any_element());
        }
        if crate::tab_book::of(host).is_some() {
            rows.push(item("browser-history-open", icons::CLOCK_CLOCKWISE_FILL, tr("History"), false).on_click(cx.listener(goes(Panel::History))).into_any_element());
        }
        rows.push(line());
    }
    rows.push(item("browser-look", icons::PALETTE_FILL, tr("Your cursor"), false).on_click(cx.listener(goes(Panel::Cursor))).into_any_element());
    let hidden = HIDE_CURSORS.load(std::sync::atomic::Ordering::Relaxed);
    let (eye, label) = if hidden { (icons::EYE_FILL, tr("Show cursors")) } else { (icons::EYE_SLASH_FILL, tr("Hide cursors")) };
    rows.push(item("browser-hide-cursors", eye, label, false).on_click(cx.listener(move |_, _, _, cx| {
        crate::prefs::set(&HIDE_CURSORS, !hidden);
        shut();
        cx.notify();
    })).into_any_element());
    rows.push(item("browser-motion-open", icons::SPARKLE_FILL, tr("Animations"), false).on_click(cx.listener(goes(Panel::Motion))).into_any_element());
    if role.mine || !role.private {
        rows.push(item("browser-clear-data", icons::TRASH_SIMPLE_BOLD, tr("Clear browsing data"), false).on_click(cx.listener(goes(Panel::Clear))).into_any_element());
    }
    rows.push(item("browser-popout", icons::ARROW_SQUARE_OUT_FILL, tr("Pop out"), false).on_click(cx.listener(move |_, _, _, cx| {
        shut();
        crate::voice_view::pop_out_browser(cx);
    })).into_any_element());
    rows.push(line());
    let left = b.clone();
    rows.push(item("browser-leave", icons::DOOR_OPEN_BOLD, tr(crate::browser_tile::STOP), false).on_click(cx.listener(move |this, _, _, cx| {
        shut();
        crate::browser_tile::minimise(&mut this.shared.lock().expect("ui state"));
        leave(&left);
        cx.notify();
    })).into_any_element());
    if role.may_close_all() {
        rows.push(item("browser-close-all", icons::X_BOLD, tr("Close it for everyone"), true).on_click(cx.listener(goes(Panel::Close))).into_any_element());
    }
    ui::popover("browser-menu")
        .w(px(300.0))
        .max_h(px((crate::voice_view::panel_height() - 130.0).clamp(200.0, 720.0)))
        .overflow_y_scroll()
        .p(px(8.0))
        .text_size(px(t::TEXT_SM))
        .occlude()
        .on_mouse_down_out(cx.listener(move |_, _, _, cx| {
            shut();
            cx.notify();
        }))
        .children(rows)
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
        .px(px(if big { 22.0 } else { 13.0 }))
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
                .text_size(px(16.0))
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

// On an empty tab the field itself is on the page, as it can only be drawn once. This one hands the keyboard over.
fn address_stand_in(field: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    use crate::{icons, theme as t};
    let handle = field.read(cx).focus_handle.clone();
    div()
        .id("browser-address-bar")
        .flex()
        .flex_1()
        .min_w(px(120.0))
        .items_center()
        .gap(px(10.0))
        .h(px(38.0))
        .px(px(15.0))
        .rounded(px(t::radius_md()))
        .bg(t::rgb(t::NEUTRAL_1))
        .cursor(gpui::CursorStyle::IBeam)
        .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 14.0, t::MUTED))
        .child(div().min_w(px(0.0)).truncate().text_size(px(16.0)).text_color(t::rgb(t::MUTED)).child(tr(SEARCH)))
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            window.focus(&handle, cx);
        })
        .into_any_element()
}

pub const SEARCH: Msg = msg("Search Google or type an address");

// The pictures from Gryt City, each with its own colours, three across and two down, to show while it loads.
const CITY: [(&[u8], [u32; 6]); 10] = [
    (include_bytes!("../assets/gryt-city/coffee-in-the-rain.webp"), [0xba7a67, 0xc98581, 0xc89c90, 0xa18074, 0xaf7a77, 0xa8908b]),
    (include_bytes!("../assets/gryt-city/dawn-market.webp"), [0xdab3a8, 0xdab19a, 0xbca98b, 0xb59b99, 0xc6a186, 0xb4906f]),
    (include_bytes!("../assets/gryt-city/downhill-delivery.webp"), [0xcea394, 0xc2a79b, 0xcbb4a9, 0xc49992, 0xac9d9c, 0xafaca6]),
    (include_bytes!("../assets/gryt-city/duck-crossing.webp"), [0xb79d95, 0xbb9ea1, 0xc69e9c, 0xbaa79a, 0xc7a29e, 0xcea29c]),
    (include_bytes!("../assets/gryt-city/gryt-city.webp"), [0xaf8e82, 0xaf988a, 0xb89b88, 0xa78875, 0x9f9084, 0xa48c7a]),
    (include_bytes!("../assets/gryt-city/gryt-on-air.webp"), [0xac8aa3, 0xa593b4, 0xac9abd, 0xaa86ab, 0xaf8ea1, 0xb895a5]),
    (include_bytes!("../assets/gryt-city/night-tram.webp"), [0xb3746f, 0xb67c7a, 0xa27887, 0xa67b83, 0xbb7272, 0xa8737e]),
    (include_bytes!("../assets/gryt-city/rooftop-band.webp"), [0xcba1a5, 0xc29180, 0xc09a94, 0xb09395, 0xb28480, 0xb77d87]),
    (include_bytes!("../assets/gryt-city/slow-snail.webp"), [0xc4a188, 0xcfb8a3, 0xcdb2a5, 0xc8a891, 0xbfa791, 0xcab8a4]),
    (include_bytes!("../assets/gryt-city/the-endless-scarf.webp"), [0xc6ae9e, 0xc8b4a4, 0xc8b6ad, 0xbc877a, 0xb2746f, 0xbda499]),
];

// Each new tab gets the next picture, and it stays while the tab does.
fn city(tab: u32) -> (String, std::sync::Arc<gpui::Image>, Vec<gryt_core::links::PalettePoint>) {
    static NOW: Mutex<Option<(usize, std::sync::Arc<gpui::Image>)>> = Mutex::new(None);
    let at = tab as usize % CITY.len();
    let (bytes, colours) = CITY[at];
    let mut now = NOW.lock().unwrap();
    let picture = match now.as_ref().filter(|(i, _)| *i == at) {
        Some((_, picture)) => picture.clone(),
        None => now.insert((at, std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes.to_vec())))).1.clone(),
    };
    let points = colours.iter().enumerate().map(|(i, c)| gryt_core::links::PalettePoint { x: ((i % 3) as f32 + 0.5) / 3.0, y: ((i / 3) as f32 + 0.5) / 2.0, colour: *c }).collect();
    (format!("gryt-city/{at}"), picture, points)
}

// What lies over the page: the new tab page, or a curtain that lifts from the page of another tab.
pub fn over_page(host: u32, track: u8, edge: f32, people: HashMap<u32, Person>, cx: &mut Context<Client>) -> Option<AnyElement> {
    use crate::theme as t;
    let page = page_of(host);
    let field = FIELD.with(|f| f.borrow().clone())?;
    let (seen, scale) = crate::tab_motion::page(host, page.at);
    if !page.is_empty_tab() {
        let tools = drawing().then(|| crate::page_tools::find_bar(page.at, crate::drawn_page::seen(host, page.at), cx)).flatten();
        if tools.is_some() {
            return tools;
        }
        return (seen < 1.0).then(|| div().absolute().inset_0().rounded_b(px(edge)).bg(gpui::Rgba { a: 1.0 - seen, ..t::rgb(t::NEUTRAL_2) }).into_any_element());
    }
    // Bookmarks, or where the group has been until there are any, so everyone sees the same ones.
    let mut shown = std::collections::HashSet::new();
    let known = crate::tab_book::of(host).map(|b| {
        let from = if b.marks.is_empty() { &b.past } else { &b.marks };
        from.iter().filter(|m| shown.insert(m.url.clone())).take(12).map(|m| Visited { url: m.url.clone(), title: m.title.clone(), icon: m.icon }).collect()
    });
    let visited = known.unwrap_or_else(|| room(|r| r.visited.clone()));
    let leave = focus(cx);
    NEW_TAB_TOUCH.lock().unwrap().clear();
    let (width, height) = AREA.lock().unwrap().map_or((1184.0, 572.0), |a| (f32::from(a.size.width), f32::from(a.size.height)));
    let k = new_tab_scale(width);
    let place = |(i, v): (usize, Visited)| {
        let round = div().flex().flex_none().items_center().justify_center().size(px(56.0 * k)).rounded_full().bg(t::rgb(t::NEUTRAL_2)).child(site_icon(v.icon, 26.0 * k));
        div()
            .id(("browser-visited", i as u64))
            .role(gpui::Role::Button)
            .aria_label(v.title.clone())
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
            .child(div().w_full().truncate().text_center().text_size(px(t::TEXT_SM * k)).font_family(t::font_body_medium()).child(v.title))
            .on_click(move |_, _, _| act(host, track, (0, 0), &Action::Goto(v.url.clone())))
    };
    let (key, art, colours) = city(page.at);
    let picture = crate::images::revealing(Some(&key), Some(art), &colours, Some((1672, 941)), |i| i.absolute().inset_0().size_full().rounded_b(px(edge)).object_fit(gpui::ObjectFit::Cover));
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
            .rounded_b(px(edge))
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
            .child(logo)
            .child(div().id("browser-search").relative().flex().flex_none().w_full().max_w(px(640.0 * k)).on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(touches(Point::Write)).child(address("", true, &field, cx)))
            .child(div().relative().flex().flex_wrap().justify_center().children(visited.into_iter().enumerate().map(place)));
    let people = beside(people, &page);
    Some(div().absolute().inset_0().opacity(seen).child(crate::ui::scaled(scale, inside)).child(cursors(host, |b| b, people, On::NewTab)).into_any_element())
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

// Everyone in the browser. Whoever only listens is faded.
fn watchers(here: &[Person], listening: &[Person]) -> gpui::Stateful<gpui::Div> {
    let names = |all: &[Person], what: &str| (!all.is_empty()).then(|| format!("{what}: {}", all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")));
    let tip = [names(here, tr("Watching")), names(listening, tr("Listening"))].into_iter().flatten().collect::<Vec<_>>().join(". ");
    div().id("browser-watchers").flex().flex_none().items_center().gap(px(2.0)).px(px(6.0)).tooltip(crate::ui::tip(tip)).child(faces(here, 24.0, crate::theme::NEUTRAL_4)).child(faces(listening, 24.0, crate::theme::NEUTRAL_4).opacity(0.45))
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
    if IN_FIELD.with(|t| t.replace(page.at)) != page.at || !FIELD_FOCUSED.with(|f| f.get()) {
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
        Panel::Close => close_panel(look.role.private, shut_panel, cx),
        Panel::Menu => menu(host, track, b, &look.role, cx),
        Panel::Motion => crate::tab_motion::panel(shut_panel, cx),
        Panel::History => crate::page_tools::history(host, track, shut_panel, cx),
    });
    let full = look.fullscreen;
    // The slider is always there to be found. A narrow bar has room for the button, and the menu has the rest.
    let wide = AREA.lock().unwrap().is_none_or(|a| f32::from(a.size.width) >= 760.0);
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
        .child(div().flex().flex_1().min_w(px(0.0)).mx(px(6.0)).child(if page.is_empty_tab() { address_stand_in(field, cx) } else { address(&page.url, false, field, cx) }))
        .children(sound)
        .child(watchers(&look.here, &look.listening))
        .child(round_button("browser-menu-open", icons::DOTS_THREE_BOLD, tr("More")).when(shown.is_some(), |d| d.bg(t::rgb(t::NEUTRAL_6))).on_click(cx.listener(move |_, _, _, cx| {
            *PANEL.lock().unwrap() = shown.is_none().then_some(Panel::Menu);
            cx.notify();
        })))
        .child(div().flex_none().w(px(1.0)).h(px(22.0)).mx(px(6.0)).bg(t::rgb(t::NEUTRAL_7)))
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
    let bar = div().flex().flex_col().flex_none().child(tabs).child(tools).into_any_element();
    (bar, panel.map(|p| gpui::deferred(div().absolute().right(px(10.0)).top(px(104.0)).child(p)).with_priority(2).into_any_element()))
}

thread_local! {
    static FIELD: std::cell::RefCell<Option<gpui::Entity<crate::composer::Composer>>> = const { std::cell::RefCell::new(None) };
    static FIELD_FOCUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static IN_FIELD: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    // Going somewhere hands the keyboard back to the page.
    static LET_GO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_shortcuts_work_on_the_shared_tabs() {
        let site = Site { url: String::new(), tabs: [4, 9].map(|id| Tab { id, ..Default::default() }).into(), at: 9, quality: None, ..Default::default() };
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
        let page = |url: &str, title: &str| Site { url: url.into(), at: 1, tabs: vec![Tab { id: 1, title: title.into(), ..Default::default() }], quality: None, ..Default::default() };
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

    #[test]
    fn someone_out_of_view_is_shown_at_the_edge_they_went_out() {
        let size = (1000.0, 500.0);
        let (spot, angle) = edge((400.0, 3000.0), size);
        assert_eq!(spot, (400.0, 470.0));
        assert!((angle - std::f32::consts::FRAC_PI_2).abs() < 0.01, "straight down");
        assert_eq!(edge((400.0, -900.0), size).0, (400.0, 30.0));
        assert_eq!(edge((5000.0, 250.0), size), ((970.0, 250.0), 0.0));
        let mut two = [edge((400.0, 3000.0), size), edge((410.0, 900.0), size), edge((990.0, 900.0), size)];
        spread(&mut two, size);
        assert!(two[1].0.0 - two[0].0.0 >= APART && two[1].0.1 == 470.0, "{two:?}");
    }

    #[test]
    fn a_cursor_leans_into_its_way_and_comes_to_rest_on_the_spot() {
        let mut m = Motion::new((0.2, 0.5));
        assert!(!m.step((0.2, 0.5), 0.016), "standing still costs nothing");
        let mut to = 0.2;
        let mut most = 0.0f32;
        for _ in 0..20 {
            to += 0.02;
            m.step((to, 0.5), 0.016);
            most = most.max(m.pose().lean);
        }
        let p = m.pose();
        assert!(most > 0.1 && p.drift.0 < -0.01, "leans right with the name behind: {most} {:?}", p.drift);
        assert!((p.at.0 - to).abs() < 0.06, "the point is never far off");
        let mut past = 0.0f32;
        let frames = (0..200).take_while(|_| { past = past.max(m.pose().at.0 - to); m.step((to, 0.5), 0.016) }).count();
        assert!(frames < 90 && past > 0.0, "settles after going a little too far: {frames} {past}");
        assert_eq!((m.pose().at.0, m.pose().lean), (to, 0.0));
    }
}
