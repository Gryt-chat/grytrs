use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, Window, point, prelude::*, px, size};
use gryt_core::http::get_with;
use gryt_core::page_list::{Change, Item, Page, Point, Scroller, Update, What};

use crate::page_fades::Fades;
use crate::paint_list::{self, Placed, Shown, Source};

const MAX_STEPS: usize = 128 << 20;
// Without a frame for this long the page isn't on screen any more.
const UNSEEN: Duration = Duration::from_secs(2);
const FROZEN: Duration = Duration::from_secs(4);

pub static ON: AtomicBool = AtomicBool::new(true);
static LIVE: Mutex<Option<Live>> = Mutex::new(None);

// Where this person is on the page. It moves at once, and the server hears about it after.
#[derive(Clone, Copy, Default)]
struct Mine {
    doc: i64,
    jumps: u32,
    to: [f32; 2],
    shown: [f32; 2],
    told: [f32; 2],
    told_at: Option<Instant>,
    painted: Option<Instant>,
}

// By tab, so going back to one finds the same place.
static MINE: Mutex<Option<HashMap<u32, Mine>>> = Mutex::new(None);
static TAB: AtomicU32 = AtomicU32::new(0);
// What each tab looked like last, to show at once.
static SEEN: Mutex<Option<HashMap<(u32, u32), Arc<Page>>>> = Mutex::new(None);
const GLIDE: f32 = 0.055;
const TELL_EVERY: Duration = Duration::from_millis(80);

impl Mine {
    fn meet(&mut self, page: &Page, me: u32) {
        let mine = page.jumped == me && page.jumps != self.jumps;
        if self.doc != page.doc || mine {
            let to = page.place_of(me);
            *self = Mine { doc: page.doc, to, shown: to, told: to, ..*self };
        }
        self.jumps = page.jumps;
        self.to = clamped(page, self.to);
    }

    fn step(&mut self, now: Instant) -> bool {
        let dt = self.painted.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
        let k = 1.0 - (-dt / GLIDE).exp();
        for i in [0, 1] {
            let far = self.to[i] - self.shown[i];
            self.shown[i] = if far.abs() < 0.5 { self.to[i] } else { self.shown[i] + far * k };
        }
        self.shown != self.to
    }
}

fn clamped(page: &Page, at: [f32; 2]) -> [f32; 2] {
    [at[0].clamp(0.0, (page.width - page.view[0]).max(0.0)), at[1].clamp(0.0, (page.height - page.view[1]).max(0.0))]
}

fn mine<T>(f: impl FnOnce(&mut Mine) -> T) -> T {
    f(MINE.lock().unwrap().get_or_insert_with(Default::default).entry(TAB.load(Ordering::Relaxed)).or_default())
}

// A box in the page that this person scrolls. It moves at once, and the server hears about it after.
struct Boxed {
    to: [f32; 2],
    shown: [f32; 2],
    told: [f32; 2],
    told_at: Option<Instant>,
    // Where the server had it last, and when this person last scrolled it.
    had: [f32; 2],
    mine: Option<Instant>,
    painted: Option<Instant>,
}

// By the page, and Chromium's number for the box.
static BOXES: Mutex<Option<HashMap<(i64, i64), Boxed>>> = Mutex::new(None);
const MY_TURN: Duration = Duration::from_millis(600);

fn boxed<T>(f: impl FnOnce(&mut HashMap<(i64, i64), Boxed>) -> T) -> T {
    f(BOXES.lock().unwrap().get_or_insert_with(Default::default))
}

// How far each box of this page has scrolled for this person, and whether one is still on its way.
fn step_boxes(page: &Page, now: Instant) -> bool {
    boxed(|all| {
        all.retain(|(doc, id), _| *doc == page.doc && page.boxes.iter().any(|b| b.id == *id));
        let mut moving = false;
        for s in &page.boxes {
            let b = all.entry((page.doc, s.id)).or_insert(Boxed { to: s.by, shown: s.by, told: s.by, told_at: None, had: s.by, mine: None, painted: None });
            if b.had != s.by {
                b.had = s.by;
                // Somebody else scrolled it, or the page did.
                if b.mine.is_none_or(|t| now.duration_since(t) > MY_TURN) {
                    (b.to, b.told) = (s.by, s.by);
                }
            }
            let dt = b.painted.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
            let k = 1.0 - (-dt / GLIDE).exp();
            for i in [0, 1] {
                b.to[i] = b.to[i].clamp(0.0, s.most[i]);
                let far = b.to[i] - b.shown[i];
                b.shown[i] = if far.abs() < 0.5 { b.to[i] } else { b.shown[i] + far * k };
            }
            moving |= b.shown != b.to || b.told != b.to;
        }
        moving
    })
}

// How far this one has scrolled, as this person sees it.
pub fn gone(page: &Page) -> impl Fn(&Scroller) -> [f32; 2] + use<> {
    let all: HashMap<i64, [f32; 2]> = boxed(|all| all.iter().filter(|((doc, _), _)| *doc == page.doc).map(|((_, id), b)| (*id, b.shown)).collect());
    move |s| all.get(&s.id).copied().unwrap_or(s.by)
}

// Scrolls the innermost box here that can still go that way. False when that's for the page.
fn wheel_in_box(page: &Page, on: [f32; 2], at: (f32, f32), by: [f32; 2], smooth: bool, now: Instant) -> bool {
    let under = page.boxes_under(on, at, gone(page));
    boxed(|all| {
        for s in under {
            let Some(b) = all.get_mut(&(page.doc, s.id)) else { continue };
            let to = [0, 1].map(|i| (b.to[i] + by[i]).clamp(0.0, s.most[i]));
            // One that just stopped at its end keeps the wheel, or the page would take off.
            if to == b.to && b.mine.is_none_or(|t| now.duration_since(t) > MY_TURN) {
                continue;
            }
            (b.to, b.mine) = (to, Some(now));
            if !smooth {
                b.shown = b.to;
            }
            return true;
        }
        false
    })
}

// A box to tell the server about, when it's time to.
pub fn box_news(now: Instant) -> Option<(i64, [f32; 2])> {
    boxed(|all| {
        let ((_, id), b) = all.iter_mut().find(|(_, b)| b.told != b.to && b.told_at.is_none_or(|t| now.duration_since(t) >= TELL_EVERY))?;
        (b.told, b.told_at) = (b.to, Some(now));
        Some((*id, b.to))
    })
}

// Where on the page the window's top left corner is for this person.
pub fn scrolled() -> [f32; 2] {
    mine(|m| m.shown)
}

// For the debug commands.
pub fn jump(down: f32) {
    if let Some(p) = LIVE.lock().unwrap().as_ref().and_then(|l| l.page.clone()) {
        let p = crate::page_engine::shown().unwrap_or(p);
        put(&p, down);
        crate::wake();
    }
}

pub fn go(page: &Page, to: [f32; 2]) {
    mine(|m| m.to = clamped(page, to));
}

// Straight there, as when the scrollbar is dragged.
pub fn put(page: &Page, down: f32) {
    mine(|m| {
        m.to = clamped(page, [m.to[0], down]);
        m.shown = m.to;
    });
}

// The wheel, with the pointer as a part of the window. False when it's for something inside the page, or there's nowhere to go.
pub fn wheel(page: &Page, at: (f32, f32), by: [f32; 2], smooth: bool) -> bool {
    if wheel_in_box(page, scrolled(), at, by, smooth, Instant::now()) {
        return true;
    }
    mine(|m| {
        let on = [m.shown[0] + at.0 * page.view[0], m.shown[1] + at.1 * page.view[1]];
        if page.scrollers.iter().any(|r| on[0] >= r[0] && on[0] < r[0] + r[2] && on[1] >= r[1] && on[1] < r[1] + r[3]) {
            return false;
        }
        if page.height <= page.view[1] + 1.0 && page.width <= page.view[0] + 1.0 {
            return false;
        }
        m.to = clamped(page, [m.to[0] + by[0], m.to[1] + by[1]]);
        if !smooth {
            m.shown = m.to;
        }
        true
    })
}

// For a server that has forgotten where this person is.
pub fn tell_again() {
    mine(|m| m.told = [-1.0; 2]);
    *TALL.lock().unwrap() = Tall::default();
}

// How tall a page would fill my window, told once the window has stopped changing.
#[derive(Default)]
struct Tall {
    tab: u32,
    told: u16,
    next: Option<(u16, Instant)>,
}

static TALL: Mutex<Tall> = Mutex::new(Tall { tab: 0, told: 0, next: None });
const STEADY: Duration = Duration::from_millis(250);

impl Tall {
    // What to tell the server now, and whether there's something to come back for.
    fn news(&mut self, tab: u32, window: (f32, f32), now: Instant) -> (Option<u16>, bool) {
        if self.tab != tab {
            *self = Tall { tab, ..Default::default() };
        }
        let want = (PAGE_WIDE * window.1 / window.0.max(1.0)).clamp(0.0, 4000.0) as u16;
        if want == self.told || window.0 < 1.0 || window.1 < 1.0 {
            self.next = None;
            return (None, false);
        }
        let since = self.next.filter(|(w, _)| *w == want).map_or(now, |(_, at)| at);
        self.next = Some((want, since));
        if self.told != 0 && now.duration_since(since) < STEADY {
            return (None, true);
        }
        (self.told, self.next) = (want, None);
        (Some(want), false)
    }
}

const PAGE_WIDE: f32 = 1920.0;

pub fn tall_news(window: (f32, f32), now: Instant) -> (Option<u16>, bool) {
    TALL.lock().unwrap().news(TAB.load(Ordering::Relaxed), window, now)
}

// The place to tell the server about, when it's time to.
pub fn news(now: Instant) -> Option<[f32; 2]> {
    mine(|m| {
        if m.told == m.to || m.told_at.is_some_and(|t| now.duration_since(t) < TELL_EVERY) {
            return None;
        }
        (m.told, m.told_at) = (m.to, Some(now));
        Some(m.to)
    })
}

// The server's address and what to show it.
pub type Site = (String, String);

struct Live {
    host: u32,
    tab: u32,
    site: Site,
    page: Option<Arc<Page>>,
    seen: Instant,
}

// The shared browser's page as it is now. None until it has arrived, and when the server is too old to send it.
pub fn live(host: u32, tab: u32, site: &Site) -> Option<Arc<Page>> {
    if !ON.load(Ordering::Relaxed) || tab == 0 {
        return None;
    }
    TAB.store(tab, Ordering::Relaxed);
    let mut live = LIVE.lock().unwrap();
    if let Some(l) = live.as_mut().filter(|l| l.host == host && l.tab == tab && l.site.0 == site.0) {
        l.seen = Instant::now();
        l.site.1.clone_from(&site.1);
        return l.page.clone();
    }
    let page = seen(host, tab);
    *live = Some(Live { host, tab, site: site.clone(), page: page.clone(), seen: Instant::now() });
    std::thread::spawn(move || {
        crate::updater::block_on(follow(host, tab));
        let mut live = LIVE.lock().unwrap();
        if live.as_ref().is_some_and(|l| l.host == host && l.tab == tab) {
            *live = None;
            drop(live);
            crate::shared_browser::no_longer_drawn();
        }
    });
    page
}

// The tab that is drawn, 0 for none.
pub fn tab() -> u32 {
    if LIVE.lock().unwrap().is_some() { TAB.load(Ordering::Relaxed) } else { 0 }
}

pub fn seen(host: u32, tab: u32) -> Option<Arc<Page>> {
    SEEN.lock().unwrap().as_ref()?.get(&(host, tab)).cloned()
}

// The address of a tab, empty for a new one.
pub fn url(host: u32, tab: u32) -> String {
    seen(host, tab).map(|p| p.url.clone()).filter(|u| u.starts_with("http")).unwrap_or_default()
}

// When the last versions of the page came, and how big each was.
static CAME: Mutex<Vec<(Instant, usize)>> = Mutex::new(vec![]);
const LATELY: Duration = Duration::from_secs(5);

fn came(now: Instant, bytes: usize) {
    let mut all = CAME.lock().unwrap();
    all.retain(|(at, _)| now.duration_since(*at) < LATELY);
    all.push((now, bytes));
}

pub struct Figures {
    pub page: Arc<Page>,
    // Both for a second, over the last few.
    pub steps: f32,
    pub kbps: f32,
    pub since_ms: Option<u128>,
}

pub fn figures() -> Option<Figures> {
    let page = LIVE.lock().unwrap().as_ref()?.page.clone()?;
    let (now, all) = (Instant::now(), CAME.lock().unwrap());
    let lately: Vec<usize> = all.iter().filter(|(at, _)| now.duration_since(*at) < LATELY).map(|(_, b)| *b).collect();
    let secs = LATELY.as_secs_f32();
    Some(Figures { page, steps: lately.len() as f32 / secs, kbps: lately.iter().sum::<usize>() as f32 * 8.0 / 1000.0 / secs, since_ms: all.last().map(|(at, _)| now.duration_since(*at).as_millis()) })
}

async fn follow(host: u32, tab: u32) {
    let (mut after, mut page) = (0, Page::default());
    let mut failing: Option<Instant> = None;
    loop {
        let Some((base, token)) = LIVE.lock().unwrap().as_ref().filter(|l| l.host == host && l.tab == tab && l.seen.elapsed() < UNSEEN).map(|l| l.site.clone()) else { return };
        let again = tokio::time::sleep(Duration::from_secs(1));
        let got = get_with(&crate::shared_browser::page_url(&base, &format!("?tab={tab}&after={after}")), MAX_STEPS, Some(&token)).await;
        if got.as_ref().is_ok_and(|r| r.status == 200 || r.status == 204) {
            failing = None;
        } else if failing.get_or_insert_with(Instant::now).elapsed() >= FROZEN && page != Page::default() {
            // The video takes over from a page that has stopped.
            (after, page) = (0, Page::default());
            SEEN.lock().unwrap().as_mut().map(|all| all.remove(&(host, tab)));
            if let Some(l) = LIVE.lock().unwrap().as_mut().filter(|l| l.host == host && l.tab == tab) {
                l.page = None;
            }
            crate::wake();
        }
        match got {
            Ok(r) if r.status == 204 => {}
            Ok(r) if r.status == 200 => {
                let Some((last, next)) = read_steps(&r.body, &page) else {
                    (after, page) = (0, Page::default());
                    again.await;
                    continue;
                };
                (after, page) = (last, next);
                came(Instant::now(), r.body.len());
                let now = Arc::new(page.clone());
                {
                    let mut all = SEEN.lock().unwrap();
                    let all = all.get_or_insert_with(Default::default);
                    if all.len() > 60 {
                        all.clear();
                    }
                    all.insert((host, tab), now.clone());
                }
                if let Some(l) = LIVE.lock().unwrap().as_mut().filter(|l| l.host == host && l.tab == tab) {
                    l.page = Some(now);
                }
                crate::wake();
            }
            _ => again.await,
        }
    }
}

// The number of the last step, then each step with its length in front.
fn read_steps(mut b: &[u8], page: &Page) -> Option<(u64, Page)> {
    let last = u64::from_be_bytes(b.split_off(..8)?.try_into().ok()?);
    let mut page = page.clone();
    while !b.is_empty() {
        let n = u32::from_be_bytes(b.split_off(..4)?.try_into().ok()?) as usize;
        let mut text = vec![];
        flate2::read::GzDecoder::new(b.split_off(..n)?).take(MAX_STEPS as u64).read_to_end(&mut text).ok()?;
        page = page.next(serde_json::from_slice::<Update>(&text).ok()?)?;
    }
    Some((last, page))
}

thread_local! {
    static GLIDES: std::cell::RefCell<HashMap<u32, crate::glide::Glide>> = Default::default();
}

// Where a cursor is in its own window, and whether the button is down.
type Spot = ((f32, f32), bool);

// Mine, and everybody else's as they're drawn in this frame.
static MY_SPOT: Mutex<Option<Spot>> = Mutex::new(None);
static THEIRS: Mutex<Vec<(u32, Spot)>> = Mutex::new(vec![]);

fn things(page: &Page, on: [f32; 2], (at, down): Spot) -> Vec<(i64, bool)> {
    page.lit_by(on, at, gone(page)).into_iter().map(|of| (of, down)).collect()
}

// True when something on the page looks different because of it.
pub fn point_at(page: &Page, spot: Option<Spot>) -> bool {
    let was = std::mem::replace(&mut *MY_SPOT.lock().unwrap(), spot);
    let on = scrolled();
    let of = |s: Option<Spot>| s.map(|s| (things(page, on, s), page.under(on, s.0, gone(page)).first().map(|t| t.kind)));
    was != spot && of(was) != of(spot)
}

pub fn they_point_at(who: u32, spot: Spot) {
    THEIRS.lock().unwrap().push((who, spot));
}

// What I point at. None when my cursor isn't on the page.
pub fn my_point(page: &Page) -> Option<Point> {
    let (at, _) = (*MY_SPOT.lock().unwrap())?;
    Some(page.under(scrolled(), at, gone(page)).first().map_or(Point::Nothing, |t| t.kind))
}

// How the things under these cursors look, by their number in the list. The rest are as if nobody was there.
fn dressed(page: &Page, changing: &Changing, spots: &[(i64, bool)], fades: &mut Fades, now: Instant) -> HashMap<usize, Item> {
    fades.keep(page.doc, || changing.values().map(|(of, n, _)| (*of, *n)).collect());
    let mut look = |(of, n, c): &(i64, usize, Change)| {
        let on: Vec<bool> = spots.iter().filter(|(t, _)| t == of).map(|(_, down)| *down).collect();
        let near = c.near.as_ref().filter(|(card, _)| spots.iter().any(|(t, _)| t == card)).map(|(_, look)| look);
        let to = if on.is_empty() { near.unwrap_or(&c.rest) } else if on.contains(&true) { &c.down } else { &c.over };
        fades.look((*of, *n), c, to, now)
    };
    changing.iter().map(|(n, c)| (*n, look(c))).filter(|(n, i)| page.items.get(*n) != Some(i)).collect()
}

type Changing = HashMap<usize, (i64, usize, Change)>;

thread_local! {
    // For the page that was drawn last.
    static CHANGING: std::cell::RefCell<Option<(Arc<Page>, Changing)>> = const { std::cell::RefCell::new(None) };
    static FADES: std::cell::RefCell<Fades> = Default::default();
    static TURNS: std::cell::RefCell<crate::page_fades::Turns> = Default::default();
}

struct Browser<'a> {
    page: &'a Page,
    site: &'a Site,
    // The stream of Chromium's own window, which has what moves in the page. None when it's of another tab.
    stream: Option<u64>,
    tile: Bounds<Pixels>,
    area: Bounds<Pixels>,
    zoom: f32,
}

impl Browser<'_> {
    // Where all of the video would go. The page lies in its top left corner, as big as it fits.
    fn video(&self, id: u64) -> Bounds<Pixels> {
        let (w, h) = crate::video_receive::stats_of(id).filter(|s| s.width > 0).map_or((16.0, 9.0), |s| (s.width as f32, s.height as f32));
        let [pw, ph] = self.page.view.map(|v| v.max(1.0));
        let k = (w / pw).min(h / ph);
        Bounds::new(self.area.origin, size(self.area.size.width * (w / (pw * k)), self.area.size.height * (h / (ph * k))))
    }
}

impl Source for Browser<'_> {
    fn file(&self, name: &str) -> (String, String) {
        (crate::shared_browser::page_url(&self.site.0, &format!("/{name}")), self.site.1.clone())
    }

    fn streams(&self) -> bool {
        self.stream.is_some()
    }

    fn moving(&self, item: &Item, &Placed { at, seen }: &Placed, window: &mut Window) -> bool {
        let film = match &item.what {
            What::Video(Some(id)) => self.page.films.iter().find(|f| f.id == *id),
            _ => None,
        };
        let visible = |b: Bounds<Pixels>| b.size.width > px(1.0) && b.size.height > px(1.0);
        if let Some(film) = film {
            let Some((surface, (w, h))) = crate::film::show(film, self.site) else { return false };
            // As big as fits, in the middle, like a browser does.
            let by = (f32::from(at.size.width) / w.max(1) as f32).min(f32::from(at.size.height) / h.max(1) as f32);
            let size = size(px(w as f32 * by), px(h as f32 * by));
            let picture = Bounds::new(at.origin + point((at.size.width - size.width) / 2.0, (at.size.height - size.height) / 2.0), size);
            let hole = seen.intersect(&picture);
            if visible(hole) {
                crate::video_presenter::video_part(surface, hole, picture, picture, window);
            }
            return true;
        }
        // Where it is in Chromium's window, against where it is in this one.
        let there = if item.fixed { [0.0; 2] } else { self.page.scroll };
        let from = self.area.origin + point(px((item.at[0] - there[0]) * self.zoom), px((item.at[1] - there[1]) * self.zoom));
        let by = at.origin - from;
        let moved = |b: Bounds<Pixels>| Bounds::new(b.origin + by, b.size);
        let hole = seen.intersect(&moved(self.area));
        if let Some(id) = self.stream.filter(|_| visible(hole)) {
            crate::video_presenter::video_part(id, hole, moved(self.tile), moved(self.video(id)), window);
        }
        self.stream.is_some()
    }
}

pub fn view(page: Arc<Page>, site: Site, me: u32, stream: Option<u64>, area: impl Fn(Bounds<Pixels>) -> Bounds<Pixels> + 'static) -> impl IntoElement {
    gpui::canvas(|_, _, _| (), move |bounds, _, window, cx| {
        let (scroll, moving) = mine(|m| {
            m.meet(&page, me);
            let moving = m.step(Instant::now());
            (m.shown, moving)
        });
        let mut gliding = GLIDES.with_borrow_mut(|g| {
            let tab = TAB.load(Ordering::Relaxed);
            g.retain(|t, _| *t == tab);
            g.entry(tab).or_default().step(&page, Instant::now())
        });
        let moving = step_boxes(&page, Instant::now()) | moving;
        if moving || !gliding.is_empty() || mine(|m| m.told != m.to) {
            window.request_animation_frame();
        }
        let area = area(bounds);
        // Beside a page of another shape than the window.
        window.paint_quad(gpui::fill(bounds, crate::theme::rgb(crate::theme::NEUTRAL_2)));
        let zoom = f32::from(area.size.width) / page.view[0].max(1.0);
        let source = Browser { page: &page, site: &site, stream, tile: bounds, area, zoom };
        let mut spots: Vec<(i64, bool)> = MY_SPOT.lock().unwrap().map(|s| things(&page, scroll, s)).unwrap_or_default();
        spots.extend(std::mem::take(&mut *THEIRS.lock().unwrap()).into_iter().flat_map(|(who, s)| things(&page, page.place_of(who), s)));
        // Our own layout works out by itself how things look under a cursor.
        let turning = crate::page_engine::lasts(&page).map(|lasts| {
            crate::page_engine::point_at(spots.clone());
            TURNS.with_borrow_mut(|t| t.step(&page, &lasts, Instant::now()))
        });
        let mut looks = CHANGING.with_borrow_mut(|c| {
            if c.as_ref().is_none_or(|(p, _)| !Arc::ptr_eq(p, &page)) {
                let all: Changing = page.changing().into_iter().map(|(n, (of, part, c))| (n, (of, part, c.clone()))).collect();
                all.values().flat_map(|(_, _, c)| [&c.over, &c.down]).for_each(|i| paint_list::ready(i, &source, window, cx));
                *c = Some((page.clone(), all));
            }
            let now = Instant::now();
            FADES.with_borrow_mut(|f| {
                let looks = c.as_ref().map(|(_, all)| dressed(&page, all, &spots, f, now)).unwrap_or_default();
                if f.going(now) {
                    window.request_animation_frame();
                }
                looks
            })
        });
        if let Some(turning) = turning.filter(|t| !t.is_empty()) {
            gliding.retain(|n, _| !turning.contains_key(n));
            looks.extend(turning);
            window.request_animation_frame();
        }
        // The layout shows what's typed in one with many lines.
        let typed = crate::typed::shown(&page, me, Instant::now());
        let (laid, typed) = typed.map_or((None, None), |t| if t.0.many { (Some(t.1), None) } else { (None, Some(t)) });
        if laid.is_some() {
            window.request_animation_frame();
        }
        crate::page_engine::write(laid);
        let shown = Shown { area, scroll, zoom, gliding, lit: crate::page_tools::lit(&page), looks, typed };
        if shown.typed.is_some() {
            window.request_animation_frame();
        }
        paint_list::paint(&page, &shown, &source, window, cx)
    }).absolute().size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::page_list::Step;
    use std::io::Write;

    fn packed(steps: Vec<Step>) -> Vec<u8> {
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        z.write_all(&serde_json::to_vec(&Update { head: Page { scroll: [0.0, 3.0], ..Default::default() }, steps }).unwrap()).unwrap();
        let b = z.finish().unwrap();
        [&(b.len() as u32).to_be_bytes()[..], &b].concat()
    }

    #[test]
    fn steps_are_followed_and_a_broken_one_starts_over() {
        let item = |x: f32| Item { at: [x, 0.0, 1.0, 1.0], clip: [0.0, 0.0, 9.0, 9.0], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Video(None) };
        let whole = packed(vec![Step::New(vec![item(1.0), item(2.0)])]);
        let next = packed(vec![Step::Keep(1, 1), Step::New(vec![item(3.0)])]);
        let all = [&7u64.to_be_bytes()[..], &whole, &next].concat();
        let (last, page) = read_steps(&all, &Page::default()).unwrap();
        assert_eq!((last, page.items, page.scroll), (7, vec![item(2.0), item(3.0)], [0.0, 3.0]));
        assert!(read_steps(&[&8u64.to_be_bytes()[..], &next].concat(), &Page::default()).is_none(), "a change to a page it never got");
        assert!(read_steps(&all[..all.len() - 1], &Page::default()).is_none() && read_steps(&[1, 2], &Page::default()).is_none());
    }

    #[test]
    fn a_box_scrolls_here_first_and_then_the_page() {
        let s = Scroller { id: 9, at: [0.0, 0.0, 100.0, 100.0], fixed: false, by: [0.0; 2], most: [0.0, 50.0], bars: [false, true], gutter: [0.0; 2], inside: None, sticky: None };
        let mut page = Page { doc: 4411, view: [200.0, 200.0], boxes: vec![s], ..Default::default() };
        let (t, ms) = (Instant::now(), Duration::from_millis);
        step_boxes(&page, t);
        let wheel = |page: &Page, at: (f32, f32), dy: f32, now: Instant| wheel_in_box(page, [0.0; 2], at, [0.0, dy], false, now);
        assert!(!wheel(&page, (0.9, 0.9), 30.0, t), "beside it");
        assert!(wheel(&page, (0.2, 0.2), 30.0, t));
        assert_eq!((gone(&page)(&page.boxes[0]), box_news(t), box_news(t)), ([0.0, 30.0], Some((9, [0.0, 30.0])), None));
        page.boxes[0].by = [0.0, 10.0];
        step_boxes(&page, t + ms(100));
        assert_eq!(gone(&page)(&page.boxes[0]), [0.0, 30.0], "an old answer doesn't pull it back");
        assert!(wheel(&page, (0.2, 0.2), 90.0, t + ms(200)));
        assert!(wheel(&page, (0.2, 0.2), 90.0, t + ms(300)), "at the end it keeps the wheel for a moment");
        assert!(!wheel(&page, (0.2, 0.2), 90.0, t + ms(2000)));
        page.boxes[0].by = [0.0, 20.0];
        step_boxes(&page, t + ms(3000));
        assert!(step_boxes(&page, t + ms(3050)) && gone(&page)(&page.boxes[0])[1] < 50.0, "somebody else scrolled it");
    }

    #[test]
    fn the_server_hears_how_tall_my_window_is_once_it_stands_still() {
        let (mut t, start) = (Tall::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(t.news(1, (960.0, 700.0), at(0)), (Some(1400), false));
        assert_eq!([t.news(1, (960.0, 700.0), at(1)), t.news(1, (960.0, 600.0), at(2)), t.news(1, (960.0, 500.0), at(200)), t.news(1, (960.0, 500.0), at(300))], [(None, false), (None, true), (None, true), (None, true)]);
        assert_eq!((t.news(1, (960.0, 500.0), at(460)), t.news(2, (960.0, 500.0), at(470)).0), ((Some(1000), false), Some(1000)));
    }

    #[test]
    fn whoever_is_on_a_button_makes_it_look_like_it() {
        let item = |fade: f32| Item { at: [0.0, 0.0, 9.0, 9.0], clip: [0.0; 4], fade, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Video(None) };
        let change = Change { rest: item(0.1), over: item(0.2), down: item(0.3), ms: [0; 2], near: Some((6, item(0.5))) };
        let page = Page { items: vec![item(0.1)], ..Default::default() };
        let look = |page: &Page, spots: &[(i64, bool)]| dressed(page, &HashMap::from([(0, (5, 0, change.clone()))]), spots, &mut Fades::default(), Instant::now()).remove(&0).map(|i| i.fade);
        assert_eq!([look(&page, &[]), look(&page, &[(6, true)]), look(&page, &[(5, false)]), look(&page, &[(5, false), (5, true)])], [None, Some(0.5), Some(0.2), Some(0.3)], "on the card around it, on it, and pressed");
    }

    #[test]
    fn only_a_link_i_followed_moves_my_window() {
        let mut page = Page { doc: 1, width: 100.0, height: 1000.0, view: [100.0, 100.0], ..Default::default() };
        let mut m = Mine::default();
        m.meet(&page, 7);
        m.to = [0.0, 400.0];
        (page.scroll, page.jumps, page.jumped) = ([0.0, 800.0], 1, 8);
        m.meet(&page, 7);
        assert_eq!(m.to, [0.0, 400.0], "somebody else's link");
        (page.scroll, page.jumps, page.jumped) = ([0.0, 850.0], 2, 7);
        m.meet(&page, 7);
        assert_eq!(m.to, [0.0, 850.0]);
        page.height = 500.0;
        m.meet(&page, 7);
        assert_eq!(m.to, [0.0, 400.0], "the page got shorter");
        page.doc = 2;
        page.scroll = [0.0; 2];
        m.meet(&page, 7);
        assert_eq!(m.shown, [0.0; 2]);
        (page.doc, page.scroll, page.places) = (3, [0.0, 200.0], vec![(7, [0.0, 0.0]), (8, [0.0, 200.0])]);
        m.meet(&page, 7);
        assert_eq!(m.shown, [0.0; 2], "somebody else was quicker to scroll");
    }
}
