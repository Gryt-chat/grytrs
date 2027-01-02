use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{TextRun, TextSystem, WindowTextSystem, px};
use gryt_core::http::get_with;
use gryt_core::page_list::{self, Field, Item, Page, Rect, Scroller, Sticky, What, cross, font_name};
use gryt_core::page_tree::{Change, Id, Tree, What as Told};
use gryt_core::tab_book::TREE;
use gryt_page::boxes::Boxes;
use gryt_page::letters::{Font, Letters, Metrics, faces_for, wanted};
use gryt_page::looks::{Face, Looks, Screen, Touched};
use gryt_page::page::{self, Kind};
use tokio::task::JoinSet;

use crate::drawn_page::Site;
use crate::page_map::{Map, Now, Pair};
use crate::typed::Typed;

// Pages are laid out in the app itself, and not by the server.
pub static ON: AtomicBool = AtomicBool::new(false);

const UNSEEN: Duration = Duration::from_secs(2);
const MAX_STEPS: usize = 128 << 20;
const MAX_FILE: usize = 16 << 20;
const MAX_PICTURES: usize = 400;
const AT_ONCE: usize = 8;
const MAX_WORDS: usize = 50_000;

// The window that the page is in, as the site knows it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Window {
    view: [f32; 2],
    // Without the scrollbar that Chromium has beside it.
    wide: f32,
    dark: bool,
    // The room that the scrollbars of boxes in the page take. Only Chromium knows, as a site can make them as wide as it likes.
    bars: HashMap<Id, [f32; 2]>,
    // How far the site's own code has scrolled boxes that nobody else can.
    slid: HashMap<Id, [f32; 2]>,
    // How big films and canvases are, which gives those without a size their shape.
    things: HashMap<Id, [f32; 2]>,
    // The fonts that Chromium draws with, as a site's code can bring some that no style mentions.
    fonts: Vec<page_list::Face>,
}

// What the thread below is asked for, and what it has.
struct Live {
    tab: (u32, u32),
    site: Site,
    window: Window,
    seen: Instant,
    // The page that's shown now.
    doc: i64,
    pointed: Vec<(Id, bool)>,
    made: Option<Arc<Made>>,
    // What's typed in a field with many lines, before the page has it.
    typed: Option<Typed>,
}

#[derive(Default)]
struct Made {
    // Which page it is, as the server numbers them.
    doc: i64,
    view: [f32; 2],
    tall: f32,
    items: Vec<Item>,
    lasts: Vec<u16>,
    fonts: Vec<page_list::Face>,
    field: Option<Field>,
    // Where each element is, and if it stays there when the page scrolls.
    spots: Vec<gryt_page::draw::Spot>,
    boxes: Vec<Scroller>,
    sticky: Vec<Sticky>,
}

// How long between two steps of what moves on a page. The app draws the way from one to the next itself.
const STEP: Duration = Duration::from_millis(50);
const MOST: Duration = Duration::from_millis(200);

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
// A page that our own layout couldn't do, which is shown as the server laid it out.
static GAVE_UP: Mutex<Option<((u32, u32), i64)>> = Mutex::new(None);
// Something the thread below should look at right away.
static NEWS: tokio::sync::Notify = tokio::sync::Notify::const_new();
// The last one that was put together, as the app knows a page by its place in memory.
static DRESSED: Mutex<Option<(Arc<Page>, Arc<Made>, Arc<Page>)>> = Mutex::new(None);
// From this layout to Chromium's, for the page that's shown. None when it's shown as the server laid it out.
static MAP: Mutex<Option<(Arc<Page>, Arc<Map>)>> = Mutex::new(None);
// Where Chromium has what moves by itself, by its place in the list. It's cut out of a picture of Chromium's own window.
static THERE: Mutex<Option<(Arc<Page>, HashMap<usize, Rect>, Arc<Vec<u16>>)>> = Mutex::new(None);
// Files that came for their size, so they aren't fetched again to be drawn.
static FILES: Mutex<Option<HashMap<String, Arc<Vec<u8>>>>> = Mutex::new(None);
static FONTS: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn file(name: &str) -> Option<Vec<u8>> {
    FILES.lock().unwrap().as_mut()?.remove(name).map(|f| f.to_vec())
}

pub fn has_font(name: &str) -> bool {
    FONTS.lock().unwrap().as_ref().is_some_and(|f| f.contains(name))
}

// The page with everything on it where our own layout puts it. Unchanged until that's done.
pub fn dress(page: Arc<Page>, tab: (u32, u32), site: &Site, text: &Arc<TextSystem>) -> Arc<Page> {
    if !ON.load(Ordering::Relaxed) || page.view[0] < 1.0 {
        *MAP.lock().unwrap() = None;
        return page;
    }
    if *GAVE_UP.lock().unwrap() == Some((tab, page.doc)) {
        *MAP.lock().unwrap() = None;
        return page;
    }
    let window = Window { view: page.view, wide: page.view[0] - page.bar, dark: page.dark, bars: page.boxes.iter().filter(|b| b.gutter != [0.0; 2]).map(|b| (b.id, b.gutter)).collect(), slid: page.slid.iter().copied().collect(), things: page.things.iter().filter(|t| t.at[2] > 0.0 && t.at[3] > 0.0).map(|t| (t.of, [t.at[2], t.at[3]])).collect(), fonts: page.fonts.clone() };
    let mut live = LIVE.lock().unwrap();
    let made = match live.as_mut().filter(|l| l.tab == tab && l.site.0 == site.0) {
        Some(l) => {
            if l.window != window {
                NEWS.notify_one();
            }
            (l.seen, l.window, l.doc) = (Instant::now(), window, page.doc);
            l.site.1.clone_from(&site.1);
            l.made.clone()
        }
        None => {
            *live = Some(Live { tab, site: site.clone(), window, seen: Instant::now(), doc: page.doc, pointed: vec![], made: None, typed: None });
            let text = text.clone();
            let doc = page.doc;
            std::thread::spawn(move || {
                let work = std::panic::AssertUnwindSafe(|| crate::updater::block_on(Work::new(tab, text).follow()));
                if std::panic::catch_unwind(work).is_err() {
                    eprintln!("browser  our own layout gave up on a page");
                    // The page can have changed since this began, and then the last one that worked isn't it.
                    let mut live = LIVE.lock().unwrap();
                    let shown = live.take().map_or(doc, |l| l.doc);
                    *GAVE_UP.lock().unwrap() = Some((tab, shown));
                    drop(live);
                    crate::wake();
                }
            });
            None
        }
    };
    drop(live);
    // One of the page before would be a page that isn't there any more.
    let Some(made) = made.filter(|m| m.doc == page.doc) else {
        *MAP.lock().unwrap() = None;
        return page;
    };
    let mut last = DRESSED.lock().unwrap();
    if let Some((_, _, done)) = last.as_ref().filter(|(p, m, _)| Arc::ptr_eq(p, &page) && Arc::ptr_eq(m, &made)) {
        return done.clone();
    }
    let map = Map::new(&page.things, page.touch.as_deref().unwrap_or_default(), &made.spots, [made.tall, page.height]);
    let here = |[x, y]: [f32; 2]| [x, map.down(y, true)];
    let moved = |t: &Option<Vec<_>>| t.as_deref().map(|t| map.moved(t));
    let (items, there, lasts) = filled(&made.items, &made.lasts, &page);
    let done = Arc::new(Page {
        touch: moved(&page.touch),
        zones: moved(&page.zones),
        places: page.places.iter().map(|(who, at)| (*who, here(*at))).collect(),
        scroll: here(page.scroll),
        width: made.view[0].max(page.view[0]),
        height: made.tall,
        items,
        // Pages inside the page have fonts of their own.
        fonts: made.fonts.iter().chain(page.fonts.iter().filter(|f| !made.fonts.iter().any(|m| same_font(m, f)))).cloned().collect(),
        boxes: made.boxes.iter().map(|b| page.boxes.iter().find(|t| t.id == b.id).map_or(*b, |t| Scroller { by: as_far(t.by, t.most, b.most), ..*b })).collect(),
        sticky: made.sticky.clone(),
        // What the server has heard is told with its own words, so those two stay together.
        field: made.field.clone().map(|f| match &page.field {
            Some(s) if !f.many => Field { words: page_list::Text { text: s.words.text.clone(), ..f.words }, chosen: s.chosen, ..f },
            _ => f,
        }),
        reacts: None,
        ..(*page).clone()
    });
    *THERE.lock().unwrap() = Some((done.clone(), there, Arc::new(lasts)));
    *MAP.lock().unwrap() = Some((page.clone(), Arc::new(map)));
    *last = Some((page, made, done.clone()));
    done
}

// The page as it's shown, when our own layout is used.
pub fn shown() -> Option<Arc<Page>> {
    let on = MAP.lock().unwrap().is_some();
    on.then(|| DRESSED.lock().unwrap().as_ref().map(|d| d.2.clone())).flatten()
}

// What's under somebody's cursor, and if the button is down there.
pub fn point_at(mut all: Vec<(Id, bool)>) {
    all.sort_unstable();
    all.dedup();
    if let Some(l) = LIVE.lock().unwrap().as_mut().filter(|l| l.pointed != all) {
        l.pointed = all;
        NEWS.notify_one();
    }
}

pub fn write(typed: Option<Typed>) {
    if let Some(l) = LIVE.lock().unwrap().as_mut().filter(|l| l.typed != typed) {
        l.typed = typed;
        NEWS.notify_one();
    }
}

// How long each thing on this page takes to another look. None when it's shown as the server laid it out.
pub fn lasts(page: &Page) -> Option<Arc<Vec<u16>>> {
    THERE.lock().unwrap().as_ref().filter(|t| std::ptr::eq(&*t.0, page)).map(|t| t.2.clone())
}

pub fn there(page: &Page, n: usize) -> Option<Rect> {
    THERE.lock().unwrap().as_ref().filter(|t| std::ptr::eq(&*t.0, page))?.1.get(&n).copied()
}

fn same_font(a: &page_list::Face, b: &page_list::Face) -> bool {
    let plain = |f: &str| f.chars().filter(|c| !"\"' ".contains(*c)).flat_map(char::to_lowercase).collect::<String>();
    a.weight == b.weight && a.italic == b.italic && plain(&a.family) == plain(&b.family)
}

// Puts what Chromium has for each film, canvas and page inside the page where our own layout left room for it.
fn filled(items: &[Item], lasts: &[u16], page: &Page) -> (Vec<Item>, HashMap<usize, Rect>, Vec<u16>) {
    let (mut out, mut there, mut long) = (vec![], HashMap::new(), vec![]);
    for (hole, ms) in items.iter().zip(lasts) {
        long.resize(out.len(), 0);
        let Some(of) = hole.thing else {
            out.push(hole.clone());
            long.push(*ms);
            continue;
        };
        let Some(t) = page.things.iter().find(|t| t.of == of) else { continue };
        let by = [hole.at[0] - t.at[0], hole.at[1] - t.at[1]];
        let moved = |r: Rect| [r[0] + by[0], r[1] + by[1], r[2], r[3]];
        for i in page.items.iter().filter(|i| i.thing == Some(of)) {
            let moves = matches!(i.what, What::Video(_) | What::Canvas { .. });
            if moves {
                there.insert(out.len(), page.laid(i.at, i.clip, [i.inner, i.sticky], page.scroll[1], |s| s.by).0);
            }
            // The thing itself is as big as its hole. What's in a page inside the page keeps its own size.
            let whole = moves && i.at == t.at;
            out.push(if whole { Item { what: i.what.clone(), ..hole.clone() } } else { Item { at: moved(i.at), clip: cross(moved(i.clip), hole.clip), fixed: hole.fixed, inner: hole.inner, sticky: hole.sticky, ..i.clone() } });
        }
    }
    long.resize(out.len(), 0);
    (out, there, long)
}

// The same part of the way in another layout of the same box.
fn as_far(by: [f32; 2], most: [f32; 2], other: [f32; 2]) -> [f32; 2] {
    [0, 1].map(|i| if most[i] > 0.0 { by[i] * other[i] / most[i] } else { by[i] })
}

// How far the server is told that a box has scrolled.
pub fn box_there(id: i64, to: [f32; 2]) -> [f32; 2] {
    let Some((page, _)) = MAP.lock().unwrap().clone() else { return to };
    let Some(shown) = shown() else { return to };
    let most = |p: &Page| p.boxes.iter().find(|b| b.id == id).map(|b| b.most);
    most(&shown).zip(most(&page)).map_or(to, |(here, there)| as_far(to, here, there))
}

// Where something is in both layouts, for somebody who has scrolled this far in each.
fn now(page: &Page, shown: &Page, map: &Map, p: &Pair, here: [f32; 2], there: [f32; 2], gone: &dyn Fn(&Scroller) -> [f32; 2]) -> Now {
    let ours = shown.laid(p.here, p.here, p.held, here[1], gone);
    let by = |b: &Scroller| shown.boxes.iter().find(|s| s.id == b.id).map_or(b.by, |s| as_far(gone(s), s.most, b.most));
    let mut theirs = page.laid(p.there, p.there, [p.inner, None], there[1], by);
    // What sticks stands as far from the top in both while it does.
    if p.held[0].is_none() && p.held[1].is_some() {
        let more = ours.0[1] - p.here[1];
        let to = if more != 0.0 { ours.0[1] - here[1] + there[1] } else { map.down(ours.0[1], false) };
        theirs = ([theirs.0[0], to, theirs.0[2], theirs.0[3]], [theirs.0[0], to, theirs.0[2], theirs.0[3]]);
    }
    [ours, theirs]
}

// Where the server is told that this person has scrolled to, or clicked as a part of the window.
pub fn place_there([x, y]: [f32; 2]) -> [f32; 2] {
    MAP.lock().unwrap().as_ref().map_or([x, y], |(_, m)| [x, m.down(y, false)])
}

pub fn spot_there(at: (u16, u16)) -> (u16, u16) {
    let Some((page, map)) = MAP.lock().unwrap().clone() else { return at };
    let Some(shown) = shown() else { return at };
    let (v, on) = (page.view, crate::drawn_page::scrolled());
    let (there, gone) = ([on[0], map.down(on[1], false)], crate::drawn_page::gone(&shown));
    let to = map.across([f32::from(at.0) / 65535.0 * v[0], f32::from(at.1) / 65535.0 * v[1]], on, there, false, |p| now(&page, &shown, &map, p, on, there, &gone));
    let part = |i: usize| ((to[i] / v[i]).clamp(0.0, 1.0) * 65535.0).round() as u16;
    (part(0), part(1))
}

// Where somebody else's cursor is in this layout, as a part of their window.
pub fn spot_here(who: u32, at: (f32, f32)) -> (f32, f32) {
    let Some((page, map)) = MAP.lock().unwrap().clone() else { return at };
    let Some(shown) = shown() else { return at };
    let (v, on) = (page.view, page.place_of(who));
    let (here, gone) = ([on[0], map.down(on[1], true)], crate::drawn_page::gone(&shown));
    let to = map.across([at.0 * v[0], at.1 * v[1]], on, here, true, |p| now(&page, &shown, &map, p, here, on, &gone));
    (to[0] / v[0], to[1] / v[1])
}

fn with_live<T>(tab: (u32, u32), f: impl FnOnce(&mut Live) -> T) -> Option<T> {
    LIVE.lock().unwrap().as_mut().filter(|l| l.tab == tab && l.seen.elapsed() < UNSEEN).map(f)
}

// The file's own name, out of "gryt:<name>#part".
fn plain(name: &str) -> Option<&str> {
    name.strip_prefix("gryt:").map(|n| n.split('#').next().unwrap_or(n))
}

// A file with many weights or widths in it is asked for at the ones that are used.
fn one_cut(file: &str, (from, to): (f32, f32), weight: f32, wide: f32) -> String {
    let weight = if from < to { weight.clamp(from, to).round().to_string() } else { String::new() };
    match wide {
        100.0 if weight.is_empty() => file.into(),
        100.0 => format!("{file}-{weight}"),
        _ => format!("{file}-{weight}w{wide}"),
    }
}

// One page that's followed, on a thread of its own.
struct Work {
    tab: (u32, u32),
    tree: Tree,
    // As it was last, so only what's new is read.
    looks: Option<Looks>,
    touched: Touched,
    fonts: Fonts,
    sizes: HashMap<String, [f32; 2]>,
    // Everything that was asked for, as one that can't be had isn't asked for again.
    asked: HashSet<String>,
    tries: HashMap<String, u8>,
    // When those that couldn't be had, or had to wait, are asked for again.
    retry: Option<Instant>,
    coming: JoinSet<(String, bool, Vec<u8>)>,
    made_for: Window,
    // What's told to be under a cursor in the tree.
    marked: HashSet<(Id, &'static str)>,
    // When the page's own animations began, and when they're due for their next step.
    began: Instant,
    next: Option<Instant>,
    typed: Option<Typed>,
}

impl Work {
    fn new(tab: (u32, u32), text: Arc<TextSystem>) -> Work {
        Work { tab, tree: Tree::default(), looks: None, touched: Touched::default(), fonts: Fonts::new(text), sizes: HashMap::new(), asked: HashSet::new(), tries: HashMap::new(), retry: None, coming: JoinSet::new(), made_for: Window::default(), marked: HashSet::new(), began: Instant::now(), next: None, typed: None }
    }

    async fn follow(mut self) {
        let (host, tab) = self.tab;
        let mut after = 0;
        let mut steps = None;
        loop {
            let Some((site, window)) = with_live(self.tab, |l| (l.site.clone(), l.window.clone())) else { break };
            let url = crate::shared_browser::page_url(&site.0, &format!("?tab={}&after={after}", tab | TREE));
            let token = site.1.clone();
            let next = steps.get_or_insert_with(|| tokio::spawn(async move { get_with(&url, MAX_STEPS, Some(&token)).await.ok().map(|r| (r.status, r.body.to_vec())) }));
            let mut new = window != self.made_for;
            tokio::select! {
                got = next => {
                    steps = None;
                    match got.ok().flatten() {
                        Some((200, body)) => match read(&mut self.tree, &mut self.touched, &body) {
                            Some(last) => (after, new) = (last, true),
                            None => {
                                (after, self.tree, self.touched) = (0, Tree::default(), Touched::all());
                                tokio::time::sleep(Duration::from_secs(1)).await;
                            }
                        },
                        Some((204, _)) => {}
                        _ => tokio::time::sleep(Duration::from_secs(1)).await,
                    }
                }
                Some(file) = self.coming.join_next() => {
                    new |= self.took(file);
                    // All that are here already count as one.
                    while let Some(file) = self.coming.try_join_next() {
                        new |= self.took(file);
                    }
                }
                () = NEWS.notified() => {}
                () = tokio::time::sleep(self.next.map_or(MOST, |t| t.saturating_duration_since(Instant::now()).min(MOST))) => {}
            }
            let pointed = with_live(self.tab, |l| l.pointed.clone()).unwrap_or_default();
            new |= self.point(&pointed);
            let typed = with_live(self.tab, |l| l.typed.clone()).flatten();
            new |= typed != self.typed;
            self.typed = typed;
            new |= self.retry.take_if(|t| *t <= Instant::now()).is_some();
            let (start, steps_on) = (Instant::now(), !new);
            new |= self.next.is_some_and(|t| t <= start);
            if new && self.tree.root.is_some() {
                let own = self.write();
                let mut made = self.make(window, &site);
                if let Some((id, text, chosen)) = own {
                    self.say(id, [Some(text.clone()), Some(format!("{} {}", chosen[0], chosen[1])), None]);
                    // What the page itself says tells when it has caught up.
                    if let Some(f) = made.field.as_mut().filter(|f| f.many) {
                        (f.words.text, f.chosen) = (text, chosen);
                    }
                }
                // shortcut: everything is laid out again for each step, until only what moves can be.
                let pace = (start.elapsed() * 4).clamp(STEP, MOST);
                let old = with_live(self.tab, |l| l.made.clone()).flatten();
                let same = steps_on && old.is_some_and(|o| o.items == made.items);
                let moving = self.looks.as_mut().is_some_and(|l| l.is_moving(!gryt_core::spring::reduced()));
                self.next = moving.then(|| start + if same { MOST * 2 } else { pace });
                if same {
                    continue;
                }
                if steps_on {
                    made.lasts.fill(pace.as_millis() as u16 | crate::page_fades::EVEN);
                }
                with_live(self.tab, |l| l.made = Some(Arc::new(made)));
                crate::wake();
            }
        }
        let mut live = LIVE.lock().unwrap();
        if live.as_ref().is_some_and(|l| l.tab == (host, tab) && l.seen.elapsed() >= UNSEEN) {
            *live = None;
        }
    }

    // Every element with a cursor on it, and what it's in. True when that changed.
    fn point(&mut self, pointed: &[(Id, bool)]) -> bool {
        let mut now: HashSet<(Id, &'static str)> = HashSet::new();
        for (of, down) in pointed {
            let mut up = Some(*of);
            while let Some((id, n)) = up.and_then(|id| Some((id, self.tree.get(id)?))) {
                // Nearly no style looks at the outermost ones, and all would be worked out again for it.
                if matches!(&n.what, gryt_core::page_tree::What::Element { tag, .. } if !["html", "body"].contains(&tag.as_str())) {
                    now.insert((id, " hover"));
                    now.extend(down.then_some((id, " active")));
                }
                up = n.parent;
            }
        }
        let was: HashSet<(Id, &'static str)> = self.tree_marked();
        let all: Vec<_> = was.symmetric_difference(&now).copied().collect();
        for (id, name) in &all {
            let change = Change::Attr { id: *id, name: (*name).into(), value: now.contains(&(*id, name)).then(String::new) };
            self.touched.note(&self.tree, &change);
            let _ = self.tree.apply(change);
        }
        self.marked = now;
        !all.is_empty()
    }

    // Those that were marked last, and still are: the page can have been sent again since.
    fn tree_marked(&self) -> HashSet<(Id, &'static str)> {
        let has = |id: Id, name: &str| matches!(self.tree.get(id).map(|n| &n.what), Some(gryt_core::page_tree::What::Element { attrs, .. }) if attrs.iter().any(|(n, _)| n == name));
        self.marked.iter().filter(|(id, name)| has(*id, name)).copied().collect()
    }

    fn took(&mut self, file: Result<(String, bool, Vec<u8>), tokio::task::JoinError>) -> bool {
        let Ok((name, font, bytes)) = file else { return false };
        if bytes.is_empty() {
            // It can be late or the site can be slow, so it's tried a few times more.
            let tries = self.tries.entry(name.clone()).or_default();
            *tries += 1;
            if *tries < 5 {
                self.asked.remove(&name);
                self.retry = Some(Instant::now() + Duration::from_secs((*tries).into()));
            }
            return false;
        }
        if font {
            return self.fonts.add(name, bytes);
        }
        let Some(size) = size_of(&bytes) else { return false };
        self.sizes.insert(name.clone(), size);
        let mut files = FILES.lock().unwrap();
        let files = files.get_or_insert_default();
        if files.len() > MAX_PICTURES {
            files.clear();
        }
        files.insert(name, Arc::new(bytes));
        true
    }

    fn ask(&mut self, name: &str, font: bool, site: &Site) {
        // A picture that never comes can wait for long, and fonts mustn't stand behind it.
        if self.coming.len() >= if font { AT_ONCE * 4 } else { AT_ONCE } && !self.asked.contains(name) {
            self.retry.get_or_insert_with(|| Instant::now() + MOST);
            return;
        }
        if !self.asked.insert(name.into()) {
            return;
        }
        let (url, token, name) = (crate::shared_browser::page_url(&site.0, &format!("/{name}")), site.1.clone(), name.to_string());
        self.coming.spawn(async move {
            let got = get_with(&url, MAX_FILE, Some(&token)).await.ok().filter(|r| r.status == 200);
            (name, font, got.map(|r| r.body.to_vec()).unwrap_or_default())
        });
    }

    // Puts what's typed in the field that has the cursor. Gives back which one that is, and what the page has there.
    fn write(&mut self) -> Option<(Id, String, [u32; 2])> {
        let typed = self.typed.clone()?;
        let (id, was) = self.tree.tagged(&["textarea"]).find_map(|id| {
            let Told::Element { attrs, .. } = &self.tree.get(id)?.what else { return None };
            let attr = |n: &str| attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
            Some((id, [attr(" value").unwrap_or_default(), attr(" caret")?]))
        })?;
        self.say(id, [Some(typed.text), Some(format!("{} {}", typed.chosen[0], typed.chosen[1])), Some(String::new())]);
        let [text, caret] = was;
        let mut ends = caret.split(' ').filter_map(|n| n.parse().ok());
        let from = ends.next().unwrap_or(0);
        Some((id, text, [from, ends.next().unwrap_or(from)]))
    }

    fn say(&mut self, id: Id, values: [Option<String>; 3]) {
        for (name, value) in [" value", " caret", " typed"].into_iter().zip(values) {
            let change = Change::Attr { id, name: name.into(), value };
            self.touched.note(&self.tree, &change);
            let _ = self.tree.apply(change);
        }
    }

    fn make(&mut self, window: Window, site: &Site) -> Made {
        self.made_for = window.clone();
        let (view, room) = (window.view, [window.wide, window.view[1]]);
        let screen = Screen { size: view, scale: 1.0, dark: window.dark };
        let mut looks = match self.looks.take() {
            Some(mut l) => {
                l.tick(self.began.elapsed().as_secs_f64(), &mut self.touched);
                l.again(&self.tree, &self.tree.sheets, screen, &std::mem::take(&mut self.touched))
            }
            None => {
                let mut l = Looks::new(page::Page::new(&self.tree), &self.tree.sheets, screen);
                l.now = self.began.elapsed().as_secs_f64();
                l
            }
        };
        looks.work_out();
        self.fonts.start(looks.faces(), &window.fonts);
        // Once, for a page with units like `ch`, and again when one of its fonts gets here.
        if looks.measure(&mut self.fonts) {
            looks = looks.again(&self.tree, &self.tree.sheets, screen, &Touched::all());
            looks.work_out();
        }
        let mut natural = window.things.clone();
        for n in &looks.page.nodes {
            let Kind::Element(e) = &n.kind else { continue };
            let Some(name) = e.attr("src").filter(|_| e.is("img")).and_then(plain) else { continue };
            match self.sizes.get(name) {
                Some(s) => drop(natural.insert(n.id, *s)),
                None if self.asked.len() < MAX_PICTURES => self.ask(name, false, site),
                None => {}
            }
        }
        if std::mem::take(&mut self.fonts.changed) {
            looks.forget_words();
        }
        // A style can ask how big a box is, and the box can grow because of it.
        let mut left = 3;
        let (gryt_page::draw::Drawn { mut items, lasts, field, boxes, sticky }, spots) = loop {
            let mut b = Boxes::new(&looks, &mut self.fonts, &natural);
            b.give_bars(&window.bars);
            b.lay_out(room);
            b.slide(&window.slid);
            let rooms = b.rooms();
            if left == 0 || !looks.is_news(&rooms) {
                break (gryt_page::draw::page(&b, &looks, room), gryt_page::draw::spots(&b, &looks, room));
            }
            drop(b);
            looks.give_room(&rooms);
            left -= 1;
        };
        self.looks = Some(looks);
        let missing: Vec<String> = self.fonts.used.values().flat_map(|f| &f.files).filter(|f| !has_font(f)).cloned().collect();
        for name in missing {
            self.ask(&name, true, site);
        }
        for i in &mut items {
            if let What::Picture { picture, .. } | What::Stencil { picture, .. } = &mut i.what
                && let Some(name) = plain(picture)
            {
                *picture = name.into();
            }
        }
        let tall = items.first().map_or(view[1], |i| i.at[3]);
        Made { doc: self.tree.root.unwrap_or_default(), view, tall, items, lasts, field, boxes, sticky, spots, fonts: self.fonts.used.values().cloned().collect() }
    }
}

// The number of the last step, then each step with its length in front.
fn read(tree: &mut Tree, touched: &mut Touched, mut b: &[u8]) -> Option<u64> {
    let last = u64::from_be_bytes(b.split_off(..8)?.try_into().ok()?);
    while !b.is_empty() {
        let n = u32::from_be_bytes(b.split_off(..4)?.try_into().ok()?) as usize;
        let step = std::io::Read::take(flate2::read::GzDecoder::new(b.split_off(..n)?), MAX_STEPS as u64);
        let changes: Vec<Change> = serde_json::from_reader(step).ok()?;
        // A whole page comes with all its styles, so those of the one before go.
        if changes.iter().any(|c| matches!(c, Change::Whole(_))) {
            *tree = Tree::default();
        }
        for c in changes {
            touched.note(tree, &c);
            tree.apply(c).ok()?;
        }
    }
    Some(last)
}

// How big a picture is, in the page's own pixels.
fn size_of(bytes: &[u8]) -> Option<[f32; 2]> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2000)]).into_owned();
    if let Some(at) = head.find("<svg") {
        let tag = &head[at..head[at..].find('>').map_or(head.len(), |e| at + e)];
        let attr = |n: &str| {
            let rest = &tag[tag.find(&format!(" {n}="))? + n.len() + 2..];
            let q = rest.chars().next().filter(|c| "\"'".contains(*c))?;
            rest[1..].split(q).next()
        };
        let side = |n: &str| attr(n)?.trim_end_matches("px").trim().parse::<f32>().ok().filter(|v| *v > 0.0);
        let view: Vec<f32> = attr("viewBox").unwrap_or_default().split([' ', ',']).filter_map(|v| v.parse().ok()).collect();
        let shape = view.get(2..4).filter(|v| v[0] > 0.0 && v[1] > 0.0).map(|v| v[0] / v[1]);
        return Some(match (side("width"), side("height"), shape) {
            (Some(w), Some(h), _) => [w, h],
            (Some(w), None, Some(r)) => [w, w / r],
            (None, Some(h), Some(r)) => [h * r, h],
            (None, None, Some(r)) => [300.0, 300.0 / r],
            (w, h, None) => [w.unwrap_or(300.0), h.unwrap_or(150.0)],
        });
    }
    let quick = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    let (w, h) = quick.or_else(|| crate::images::decode(bytes).map(|i| (i.width(), i.height())))?;
    (w > 0 && h > 0).then_some([w as f32, h as f32])
}

// Letters as the app itself draws them.
struct Fonts {
    text: Arc<TextSystem>,
    lines: WindowTextSystem,
    here: HashSet<String>,
    faces: Vec<Face>,
    theirs: Vec<page_list::Face>,
    known: HashMap<String, usize>,
    made: Vec<(gpui::Font, f32, Metrics)>,
    words: HashMap<(usize, String), Vec<(usize, f32)>>,
    // Fonts of the page's own that are used.
    used: HashMap<String, page_list::Face>,
    // Letters can be as wide as another font has them since last time.
    changed: bool,
}

impl Fonts {
    fn new(text: Arc<TextSystem>) -> Fonts {
        let here = text.all_font_names().into_iter().collect();
        Fonts { lines: WindowTextSystem::new(text.clone()), text, here, faces: vec![], theirs: vec![], known: HashMap::new(), made: vec![], words: HashMap::new(), used: HashMap::new(), changed: false }
    }

    fn start(&mut self, faces: Vec<Face>, theirs: &[page_list::Face]) {
        // Its own memory of lines only goes when a window draws, and there's none.
        self.lines = WindowTextSystem::new(self.text.clone());
        if self.faces != faces || self.theirs != theirs || self.words.len() > MAX_WORDS {
            self.forget();
            (self.faces, self.theirs) = (faces, theirs.to_vec());
        }
    }

    fn forget(&mut self) {
        self.changed = true;
        self.known.clear();
        self.made.clear();
        self.words.clear();
        self.used.clear();
    }

    fn add(&mut self, name: String, bytes: Vec<u8>) -> bool {
        let took = has_font(&name) || self.text.add_fonts(vec![bytes.into()]).is_ok();
        if took {
            FONTS.lock().unwrap().get_or_insert_default().insert(name);
            self.forget();
        }
        took
    }
}

impl Letters for Fonts {
    fn font(&mut self, font: &Font) -> usize {
        let w = wanted(font);
        let key = format!("{} {} {} {}", w.css, w.size, w.weight, w.slanted);
        if let Some(i) = self.known.get(&key) {
            return *i;
        }
        // The first family that the page brought or that this computer has.
        let own = w.names.iter().take_while(|n| crate::paint_list::installed(n, &self.here).is_none()).map(|n| faces_for(&self.faces, n, &w)).find(|f| !f.is_empty()).unwrap_or_default();
        let ordinary = |f: &Face| f.letters.is_empty() || f.letters.iter().any(|(a, b)| (*a..=*b).contains(&0x61));
        let mut files: Vec<(bool, String)> = own.iter().filter_map(|f| Some((!ordinary(f), one_cut(plain(f.files.first()?)?, f.weight, w.weight, w.wide)))).collect();
        files.sort_by_key(|f| f.0);
        let files: Vec<String> = files.into_iter().map(|f| f.1).collect();
        // shortcut: only the file with ordinary letters, until it's known which letters the page has.
        let as_used = page_list::Face { family: w.css.clone(), weight: w.weight as u16, italic: w.slanted, files: vec![] };
        let first = files.first().or_else(|| self.theirs.iter().find(|f| same_font(f, &as_used))?.files.first()).cloned();
        let gpui = match &first {
            Some(f) if has_font(f) => gpui::font(font_name(f)),
            _ => gpui::Font {
                weight: gpui::FontWeight(w.weight),
                style: if w.slanted { gpui::FontStyle::Italic } else { gpui::FontStyle::Normal },
                ..gpui::font(crate::paint_list::family_in(&w.css, &self.here))
            },
        };
        if let Some(f) = first {
            let face = page_list::Face { files: vec![f], ..as_used };
            self.used.insert(format!("{} {} {}", w.css, w.weight, w.slanted), face);
        }
        let (id, size) = (self.text.resolve_font(&gpui), px(w.size));
        let (mut up, down) = (f32::from(self.text.ascent(id, size)).round(), f32::from(self.text.descent(id, size)).abs().round());
        // Chromium makes these taller on a Mac, as other systems' versions of them are.
        if cfg!(target_os = "macos") && ["Times", "Helvetica", "Courier"].contains(&&*gpui.family) {
            up += ((up + down) * 0.15 + 0.5).floor();
        }
        let m = Metrics { up, down, gap: 0.0, x: self.text.x_height(id, size).into(), cap: self.text.cap_height(id, size).into() };
        self.made.push((gpui, w.size, m));
        self.known.insert(key, self.made.len() - 1);
        self.made.len() - 1
    }

    fn metrics(&self, font: usize) -> Metrics {
        self.made[font].2
    }

    fn shape(&mut self, font: usize, text: &str) -> Vec<(usize, f32)> {
        let key = (font, text.to_string());
        if let Some(w) = self.words.get(&key) {
            return w.clone();
        }
        let (f, size, _) = &self.made[font];
        let run = TextRun { len: text.len(), font: f.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None, font_size: None, letter_spacing: None };
        let line = self.lines.layout_line(text, px(*size), &[run], None);
        let mut at: Vec<(usize, f32)> = line.runs.iter().flat_map(|r| &r.glyphs).map(|g| (g.index, f32::from(g.position.x))).collect();
        at.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        at.dedup_by_key(|g| g.0);
        let ends = at.iter().skip(1).map(|g| g.1).chain([f32::from(line.width)]).collect::<Vec<_>>();
        let out: Vec<(usize, f32)> = at.iter().zip(ends).map(|((i, x), end)| (*i, (end - x).max(0.0))).collect();
        self.words.insert(key, out.clone());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_says_how_big_it_is() {
        let svg = |a: &str| size_of(format!("<?xml version=\"1.0\"?><svg xmlns=\"x\" {a}><path/></svg>").as_bytes());
        assert_eq!(svg("width=\"20\" height='10px'"), Some([20.0, 10.0]));
        assert_eq!(svg("viewBox=\"0 0 24 12\""), Some([300.0, 150.0]));
        assert_eq!(svg("width=\"48\" viewBox=\"0 0 24 12\""), Some([48.0, 24.0]));
        let mut png = vec![];
        image::RgbaImage::new(7, 3).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!((size_of(&png), size_of(b"nothing")), (Some([7.0, 3.0]), None));
    }

    #[test]
    fn a_file_is_known_by_its_name_only() {
        assert_eq!([one_cut("abc", (100.0, 900.0), 700.0, 100.0), one_cut("abc", (400.0, 400.0), 700.0, 100.0), one_cut("abc", (1.0, 950.0), 740.0, 90.0)], ["abc-700", "abc", "abc-740w90"]);
        assert_eq!((plain("gryt:abc#icon"), plain("gryt:abc"), plain("data:x")), (Some("abc"), Some("abc"), None));
    }

    #[test]
    fn a_font_is_the_same_however_its_name_is_written() {
        let face = |family: &str, weight| page_list::Face { family: family.into(), weight, italic: false, files: vec![] };
        assert!(same_font(&face("\"Open Sans\", Arial", 500), &face("Open Sans,arial", 500)));
        assert!(!same_font(&face("Roboto", 500), &face("Roboto", 400)));
    }

    fn step(changes: &[Change]) -> Vec<u8> {
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        std::io::Write::write_all(&mut z, &serde_json::to_vec(changes).unwrap()).unwrap();
        let b = z.finish().unwrap();
        [&(b.len() as u32).to_be_bytes()[..], &b].concat()
    }

    #[test]
    fn a_new_page_leaves_the_old_ones_styles_behind() {
        use gryt_core::page_tree::{Branch, What as Told};
        let page = |id, sheet: &str| [Change::Sheet { id: sheet.into(), css: "a{}".into() }, Change::Whole(Branch { id, what: Told::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![] })];
        let mut tree = Tree::default();
        let all = [7u64.to_be_bytes().to_vec(), step(&page(1, "one")), step(&page(2, "two"))].concat();
        assert_eq!(read(&mut tree, &mut Touched::default(), &all), Some(7));
        assert_eq!((tree.root, tree.sheets.len(), tree.sheets.contains_key("two")), (Some(2), 1, true));
        assert_eq!(read(&mut tree, &mut Touched::default(), &all[..20]), None, "cut off on the way");
    }

    #[test]
    fn what_moves_by_itself_goes_where_our_layout_left_room() {
        use gryt_core::page_list::{Point, Touch};
        let item = |at: Rect, thing: Option<i64>, what: What| Item { at, clip: [0.0, 0.0, 900.0, 900.0], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing, what };
        let canvas = || What::Canvas { id: String::new(), picture: None, busy: false };
        let fill = |fill: u32| What::Box { round: [0.0; 4], fill };
        let thing = |of: i64, at: Rect| Touch { at, fixed: false, kind: Point::Nothing, of, inner: None, sticky: None };
        let page = Page {
            things: vec![thing(1, [0.0, 100.0, 50.0, 40.0]), thing(2, [0.0, 200.0, 50.0, 40.0])],
            items: vec![item([0.0, 100.0, 50.0, 40.0], Some(1), What::Video(None)), item([5.0, 210.0, 9.0, 90.0], Some(2), fill(2)), item([0.0; 4], None, fill(3))],
            ..Default::default()
        };
        let hole = |n: i64, at: Rect| Item { clip: at, ..item(at, Some(n), canvas()) };
        let (all, there, lasts) = filled(&[item([0.0; 4], None, fill(4)), hole(2, [10.0, 220.0, 50.0, 40.0]), hole(1, [0.0, 120.0, 60.0, 48.0]), hole(9, [1.0; 4])], &[200, 0, 0, 0], &page);
        assert_eq!(lasts, [200, 0, 0]);
        let seen: Vec<_> = all.iter().map(|i| (i.at, i.clip, &i.what)).collect();
        assert_eq!(seen[1..], [([15.0, 230.0, 9.0, 90.0], [10.0, 220.0, 50.0, 40.0], &fill(2)), ([0.0, 120.0, 60.0, 48.0], [0.0, 120.0, 60.0, 48.0], &What::Video(None))]);
        assert_eq!(there, HashMap::from([(2, [0.0, 100.0, 50.0, 40.0])]), "where it's cut out of Chromium's own picture");
    }
}
