use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Corners, Edges, Pixels, RenderImage, SharedString, Window, point, prelude::*, px, size};
use gryt_core::http::get_with;
use gryt_core::page_list::{Face, font_name, Fit, Item, Page, Rect, Text, Turn, Update, What};

use crate::theme::rgba;

// SVGs are drawn at twice their size.
const SVG_SCALE: f32 = 2.0;
// A tiny picture behind a whole page would be drawn a million times.
const MAX_TILES: f32 = 4000.0;

#[derive(Clone)]
struct Picture {
    image: Arc<RenderImage>,
    size: (f32, f32),
}

const MAX_STEPS: usize = 128 << 20;
const MAX_PICTURE: usize = 16 << 20;
const MAX_KEPT: usize = 600;
// Without a frame for this long the page isn't on screen any more.
const UNSEEN: Duration = Duration::from_secs(2);

pub static ON: AtomicBool = AtomicBool::new(false);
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

// Where on the page the window's top left corner is for this person.
pub fn scrolled() -> [f32; 2] {
    mine(|m| m.shown)
}

pub fn go(page: &Page, to: [f32; 2]) {
    mine(|m| m.to = clamped(page, to));
}

// The wheel, with the pointer as a part of the window. False when it's for something inside the page, or there's nowhere to go.
pub fn wheel(page: &Page, at: (f32, f32), by: [f32; 2], smooth: bool) -> bool {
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
type Site = (String, String);

// Which letters of some words are found, and the colour behind them.
type Lit<'a> = &'a [(std::ops::Range<usize>, u32)];

struct Live {
    host: u32,
    tab: u32,
    site: Site,
    page: Option<Arc<Page>>,
    seen: Instant,
}

thread_local! {
    // None while a picture is being read, and when it can't be.
    static PICTURES: RefCell<HashMap<String, Option<Picture>>> = RefCell::new(HashMap::new());
    static FONTS: RefCell<(HashSet<String>, HashMap<String, SharedString>)> = RefCell::new(Default::default());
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

async fn follow(host: u32, tab: u32) {
    let (mut after, mut page) = (0, Page::default());
    loop {
        let Some((base, token)) = LIVE.lock().unwrap().as_ref().filter(|l| l.host == host && l.tab == tab && l.seen.elapsed() < UNSEEN).map(|l| l.site.clone()) else { return };
        let again = tokio::time::sleep(Duration::from_secs(1));
        match get_with(&crate::shared_browser::page_url(&base, &format!("?tab={tab}&after={after}")), MAX_STEPS, Some(&token)).await {
            Ok(r) if r.status == 204 => {}
            Ok(r) if r.status == 200 => {
                let Some((last, next)) = read_steps(&r.body, &page) else {
                    (after, page) = (0, Page::default());
                    again.await;
                    continue;
                };
                (after, page) = (last, next);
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

// The stream of Chromium's own window. What moves in the page is shown from there.
#[derive(Clone, Copy)]
struct Stream {
    // None when the picture is of another tab.
    id: Option<u64>,
    tile: Bounds<Pixels>,
    picture: Bounds<Pixels>,
}

pub fn view(page: Arc<Page>, site: Site, me: u32, stream: Option<u64>, area: impl Fn(Bounds<Pixels>) -> Bounds<Pixels> + 'static) -> impl IntoElement {
    gpui::canvas(|_, _, _| (), move |bounds, _, window, cx| {
        let (scroll, moving) = mine(|m| {
            m.meet(&page, me);
            let moving = m.step(Instant::now());
            (m.shown, moving)
        });
        if moving || mine(|m| m.told != m.to) {
            window.request_animation_frame();
        }
        let stream = Stream { id: stream, tile: bounds, picture: area(bounds) };
        paint(&page, scroll, &site, stream, window, cx)
    }).absolute().size_full()
}

fn paint(page: &Page, scroll: [f32; 2], site: &Site, stream: Stream, window: &mut Window, cx: &mut App) {
    let bounds = stream.picture;
    let zoom = f32::from(bounds.size.width) / page.view[0].max(1.0);
    let tall = f32::from(bounds.size.height) / zoom;
    page.fonts.iter().flat_map(|f| &f.files).for_each(|file| fetch_font(file, site, window, cx));
    FACES.with_borrow_mut(|f| if *f != page.fonts { f.clone_from(&page.fonts) });
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        window.paint_quad(gpui::fill(bounds, gpui::white()));
        let lit = crate::page_tools::lit(page);
        for (n, item) in page.items.iter().enumerate() {
            let [aside, mut up] = if item.fixed { [0.0; 2] } else { scroll };
            if let Some(s) = item.sticky.and_then(|i| page.sticky.get(usize::from(i))) {
                up -= s.shift(scroll[1]);
            }
            let top = item.at[1].max(item.clip[1]) - up;
            let bottom = (item.at[1] + item.at[3]).min(item.clip[1] + item.clip[3]) - up;
            // A shadow reaches outside its box.
            let reach = if matches!(item.what, What::Shadow { .. }) { 100.0 } else { 0.0 };
            if bottom + reach < 0.0 || top - reach > tall {
                continue;
            }
            let place = |[x, y, w, h]: Rect| Bounds::new(bounds.origin + point(px((x - aside) * zoom), px((y - up) * zoom)), size(px(w * zoom), px(h * zoom)));
            window.with_content_mask(Some(gpui::ContentMask { bounds: place(item.clip) }), |window| {
                let film = match &item.what {
                    What::Video(Some(id)) => page.films.iter().find(|f| f.id == *id),
                    _ => None,
                };
                if let Some(film) = film {
                    let (at, seen) = (place(item.at), place(item.at).intersect(&place(item.clip)).intersect(&bounds));
                    window.paint_quad(gpui::fill(seen, gpui::black()));
                    if let Some((surface, (w, h))) = crate::film::show(film, site) {
                        // As big as fits, in the middle, like a browser does.
                        let by = (f32::from(at.size.width) / w.max(1) as f32).min(f32::from(at.size.height) / h.max(1) as f32);
                        let size = size(px(w as f32 * by), px(h as f32 * by));
                        let picture = Bounds::new(at.origin + point((at.size.width - size.width) / 2.0, (at.size.height - size.height) / 2.0), size);
                        let hole = seen.intersect(&picture);
                        if hole.size.width > px(1.0) && hole.size.height > px(1.0) {
                            crate::video_presenter::video_part(surface, hole, picture, picture, window);
                        }
                    }
                } else if matches!(item.what, What::Video(_)) {
                    let there = if item.fixed { [0.0; 2] } else { page.scroll };
                    let seen = place(item.at).intersect(&place(item.clip)).intersect(&bounds);
                    // Where it is in Chromium's window, against where it is in this one.
                    let from = bounds.origin + point(px((item.at[0] - there[0]) * zoom), px((item.at[1] - there[1]) * zoom));
                    let by = place(item.at).origin - from;
                    let moved = |b: Bounds<Pixels>| Bounds::new(b.origin + by, b.size);
                    window.paint_quad(gpui::fill(seen, gpui::black()));
                    let hole = seen.intersect(&moved(bounds));
                    if let Some(id) = stream.id.filter(|_| hole.size.width > px(1.0) && hole.size.height > px(1.0)) {
                        crate::video_presenter::video_part(id, hole, moved(stream.tile), moved(bounds), window);
                    }
                } else {
                    thing(item, site, zoom, &place, lit.get(&n).map_or(&[], Vec::as_slice), window, cx);
                }
            });
        }
    });
}

fn faded(color: u32, by: f32) -> gpui::Hsla {
    gpui::Hsla::from(rgba(color)).opacity(by)
}

fn thing(item: &Item, site: &Site, zoom: f32, place: &dyn Fn(Rect) -> Bounds<Pixels>, lit: Lit, window: &mut Window, cx: &mut App) {
    let at = place(item.at);
    let ink = |c: u32| faded(c, item.fade);
    let corners = |[a, b, c, d]: [f32; 4]| Corners { top_left: px(a * zoom), top_right: px(b * zoom), bottom_right: px(c * zoom), bottom_left: px(d * zoom) };
    if let Some(turn) = item.turn {
        return turned(item, turn, site, zoom, place, window, cx);
    }
    match &item.what {
        What::Box { round, fill } => window.paint_quad(gpui::fill(at, ink(*fill)).corner_radii(corners(*round))),
        What::Gradient { round, angle, from, to } => {
            let stop = |(c, at): (u32, f32)| gpui::linear_color_stop(ink(c), at);
            window.paint_quad(gpui::fill(at, gpui::linear_gradient(*angle, stop(*from), stop(*to))).corner_radii(corners(*round)));
        }
        What::Border { round, wide, color } => {
            let line = |i: usize, on: bool| if on { px(wide[i] * zoom) } else { px(0.0) };
            let edges = |on: &dyn Fn(usize) -> bool| Edges { top: line(0, on(0)), right: line(1, on(1)), bottom: line(2, on(2)), left: line(3, on(3)) };
            let mut draw = |edges, c| window.paint_quad(gpui::quad(at, corners(*round), gpui::transparent_black(), edges, ink(c), gpui::BorderStyle::Solid));
            let seen: Vec<usize> = (0..4).filter(|i| wide[*i] > 0.0).collect();
            if seen.windows(2).all(|p| color[p[0]] == color[p[1]]) {
                draw(edges(&|_| true), color[seen.first().copied().unwrap_or(0)]);
            } else {
                seen.iter().for_each(|i| draw(edges(&|n| n == *i), color[*i]));
            }
        }
        What::Shadow { round, color, x, y, blur, spread } => {
            let shadow = gpui::BoxShadow { color: ink(*color), offset: point(px(x * zoom), px(y * zoom)), blur_radius: px(blur * zoom), spread_radius: px(spread * zoom), inset: false };
            window.paint_drop_shadows(at, corners(*round), &[shadow]);
        }
        What::Text(text) => words(text, item, zoom, at, place(item.clip), lit, window, cx),
        What::Picture { round, picture, fit } => {
            if let Some(p) = picture_of(picture, None, None, site, window, cx) {
                lay(&p, *fit, item.at, corners(*round), place, window);
            }
        }
        What::Stencil { picture, color, fit } => {
            if let Some(p) = picture_of(picture, Some(*color), None, site, window, cx) {
                lay(&p, *fit, item.at, Corners::default(), place, window);
            }
        }
        What::Video(_) => {}
    }
}

// Turned things are made into a picture, as nothing here can be drawn at an angle.
fn turned(item: &Item, turn: Turn, site: &Site, zoom: f32, place: &dyn Fn(Rect) -> Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let [x, y, w, h] = item.at;
    let [a, b, c, d] = turn.map(f32::abs);
    let (wide, tall) = (a * w + c * h, b * w + d * h);
    let around = [x + (w - wide) / 2.0, y + (h - tall) / 2.0, wide, tall];
    let ink = |c: u32| {
        let c = rgba(c);
        format!("rgb({},{},{})\" fill-opacity=\"{}", (c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8, c.a * item.fade)
    };
    let part = |[x, y, w, h]: Rect, c: u32| format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{}\"/>", ink(c));
    let shape = match &item.what {
        What::Box { fill, .. } => part([0.0, 0.0, w, h], *fill),
        What::Border { wide: s, color, .. } => [([0.0, 0.0, w, s[0]], 0), ([w - s[1], 0.0, s[1], h], 1), ([0.0, h - s[2], w, s[2]], 2), ([0.0, 0.0, s[3], h], 3)].into_iter().filter(|(_, i)| s[*i] > 0.0).map(|(r, i)| part(r, color[i])).collect(),
        What::Picture { picture, fit, .. } => {
            let make = Make::Turned { turn, size: (w, h), fit: *fit };
            if let Some(p) = picture_of(picture, None, Some(make), site, window, cx) {
                lay(&p, Fit::Stretch, around, Corners::default(), place, window);
            }
            return;
        }
        What::Stencil { picture, color, fit } => {
            let make = Make::Turned { turn, size: (w, h), fit: *fit };
            if let Some(p) = picture_of(picture, Some(*color), Some(make), site, window, cx) {
                lay(&p, Fit::Stretch, around, Corners::default(), place, window);
            }
            return;
        }
        _ => return,
    };
    let [a, b, c, d] = turn;
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\"><g transform=\"scale({zoom}) translate({} {}) matrix({a} {b} {c} {d} 0 0) translate({} {})\">{shape}</g></svg>", (wide * zoom).max(1.0), (tall * zoom).max(1.0), wide / 2.0, tall / 2.0, -w / 2.0, -h / 2.0);
    if let Some(p) = picture_of(&svg, None, Some(Make::Written), site, window, cx) {
        lay(&p, Fit::Stretch, around, Corners::default(), place, window);
    }
}

// A picture that isn't used as it came.
#[derive(Clone, Copy, Debug)]
enum Make {
    // The name is the picture itself, as SVG.
    Written,
    Turned { turn: Turn, size: (f32, f32), fit: Fit },
}

// Looks up, for every dot of the turned picture, which dot of the straight one goes there.
fn turn_picture(p: &Picture, [a, b, c, d]: Turn, (w, h): (f32, f32), fit: Fit) -> Option<Picture> {
    let (wide, tall) = (a.abs() * w + c.abs() * h, b.abs() * w + d.abs() * h);
    let (out_w, out_h) = (((wide * SVG_SCALE) as u32).clamp(1, 2048), ((tall * SVG_SCALE) as u32).clamp(1, 2048));
    let (from, side) = (p.image.as_bytes(0)?, p.image.size(0));
    let (in_w, in_h) = (side.width.0 as usize, side.height.0 as usize);
    let at = fit.lay([0.0, 0.0, w, h], p.size);
    let by = a * d - b * c;
    let mut pixels = vec![0u8; (out_w * out_h * 4) as usize];
    for (i, dot) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % out_w) as f32 + 0.5, (i as u32 / out_w) as f32 + 0.5);
        let (x, y) = (x / out_w as f32 * wide - wide / 2.0, y / out_h as f32 * tall - tall / 2.0);
        let (x, y) = ((d * x - c * y) / by + w / 2.0, (a * y - b * x) / by + h / 2.0);
        if x < 0.0 || y < 0.0 || x >= w || y >= h {
            continue;
        }
        let (u, v) = ((x - at[0]) / at[2] * in_w as f32, (y - at[1]) / at[3] * in_h as f32);
        if u >= 0.0 && v >= 0.0 && (u as usize) < in_w && (v as usize) < in_h {
            let n = (v as usize * in_w + u as usize) * 4;
            dot.copy_from_slice(&from[n..n + 4]);
        }
    }
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(out_w, out_h, pixels)?)]));
    Some(Picture { image, size: (wide, tall) })
}

fn lay(p: &Picture, fit: Fit, at: Rect, round: Corners<Pixels>, place: &dyn Fn(Rect) -> Bounds<Pixels>, window: &mut Window) {
    let one = fit.lay(at, p.size);
    let mut draw = |to: Rect| drop(window.paint_image(place(at), place(to), round, p.image.clone(), 0, false));
    let [x, y, w, h] = one;
    if !matches!(fit, Fit::Tile { repeat: true, .. }) || w < 1.0 || h < 1.0 || (at[2] / w + 1.0) * (at[3] / h + 1.0) > MAX_TILES {
        return draw(one);
    }
    let first = |from: f32, start: f32, step: f32| from - ((from - start) / step).ceil() * step;
    let (left, mut top) = (first(x, at[0], w), first(y, at[1], h));
    while top < at[1] + at[3] {
        let mut x = left;
        while x < at[0] + at[2] {
            draw([x, top, w, h]);
            x += w;
        }
        top += h;
    }
}

fn words(text: &Text, item: &Item, zoom: f32, at: Bounds<Pixels>, clip: Bounds<Pixels>, lit: Lit, window: &mut Window, cx: &mut App) {
    let font = gpui::Font {
        weight: gpui::FontWeight(text.weight as f32),
        style: if text.italic { gpui::FontStyle::Italic } else { gpui::FontStyle::Normal },
        ..gpui::font(family(&text.family, window))
    };
    let font = own_font(text).unwrap_or(font);
    let shape = |s: &str, spacing: Option<Pixels>, window: &Window| {
        let underline = text.under.map(|c| gpui::UnderlineStyle { color: Some(faded(c, item.fade)), thickness: px((text.size * zoom / 16.0).max(1.0)), wavy: false });
        let run = gpui::TextRun { len: s.len(), font: font.clone(), color: faded(text.color, item.fade), background_color: None, underline, strikethrough: None, font_size: None, letter_spacing: spacing };
        window.text_system().shape_line(s.to_string().into(), px(text.size * zoom), &[run], None)
    };
    let mut line = shape(&text.text, None, window);
    let letters = text.text.chars().count().max(1) as f32;
    // The page's own width is right. Another font, or letters set apart, is made to fit it.
    let off = (f32::from(at.size.width) - f32::from(line.width())) / letters;
    if !text.loose && off.abs() > 0.01 {
        line = shape(&text.text, Some(px(off)), window);
    }
    if text.cut {
        let room = clip.right() - at.left() - shape("\u{2026}", None, window).width();
        let end = line.index_for_x(room.max(px(0.0))).unwrap_or(text.text.len());
        line = shape(&format!("{}\u{2026}", text.text[..end].trim_end()), Some(px(off)), window);
    }
    for (part, color) in lit {
        let (from, to) = (line.x_for_index(part.start), line.x_for_index(part.end));
        window.paint_quad(gpui::fill(Bounds::new(at.origin + point(from, px(0.0)), size(to - from, at.size.height)), crate::theme::rgb(*color)));
    }
    let _ = line.paint(at.origin, at.size.height, gpui::TextAlign::Left, None, window, cx);
}

// The first of the page's fonts this computer has.
thread_local! {
    // The site's own fonts on the page that's being drawn, and whether each file is here.
    static FACES: RefCell<Vec<Face>> = const { RefCell::new(vec![]) };
    static FILES: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
}

// The app can't let go of a font again, so there's a limit to how many it takes.
const MAX_FONTS: usize = 400;

fn fetch_font(file: &str, (base, token): &Site, window: &Window, cx: &mut App) {
    if FILES.with_borrow(|f| f.contains_key(file) || f.len() >= MAX_FONTS) {
        return;
    }
    FILES.with_borrow_mut(|f| f.insert(file.into(), false));
    let (url, token, file) = (crate::shared_browser::page_url(base, &format!("/{file}")), token.clone(), file.to_string());
    let got = cx.background_executor().spawn(async move { crate::updater::block_on(get_with(&url, MAX_PICTURE, Some(&token))) });
    window.spawn(cx, async move |cx| {
        let bytes = got.await.ok().filter(|r| r.status == 200).map(|r| r.body.to_vec()).unwrap_or_default();
        let _ = cx.update(|window, cx| {
            if !bytes.is_empty() && cx.text_system().add_fonts(vec![bytes.into()]).is_ok() {
                FILES.with_borrow_mut(|f| f.insert(file, true));
                window.refresh();
            }
        });
    }).detach();
}

// The first file has the ordinary letters, and the others what it lacks.
fn own_font(text: &Text) -> Option<gpui::Font> {
    let files = FACES.with_borrow(|f| f.iter().find(|f| f.weight == text.weight && f.italic == text.italic && f.family == text.family).map(|f| f.files.clone()))?;
    let mut here = files.iter().filter(|f| FILES.with_borrow(|all| all.get(*f) == Some(&true))).map(|f| font_name(f));
    let mut font = gpui::font(here.next()?);
    let rest: Vec<String> = here.collect();
    font.fallbacks = (!rest.is_empty()).then(|| gpui::FontFallbacks::from_fonts(rest));
    Some(font)
}

fn family(css: &str, window: &Window) -> SharedString {
    FONTS.with_borrow_mut(|(here, known)| {
        if let Some(f) = known.get(css) {
            return f.clone();
        }
        if here.is_empty() {
            here.extend(window.text_system().all_font_names());
        }
        let own = |name: &str| here.contains(name).then(|| name.to_string());
        let any = |names: &[&str]| names.iter().find_map(|n| own(n));
        let found = css.split(',').map(|f| f.trim().trim_matches(['"', '\''])).find_map(|name| match name {
            "system-ui" | "-apple-system" | "BlinkMacSystemFont" | "ui-sans-serif" => Some(".SystemUIFont".to_string()),
            "sans-serif" => any(&["Helvetica", "Arial", "Liberation Sans", "DejaVu Sans"]),
            "serif" | "ui-serif" => any(&["Times", "Times New Roman", "Liberation Serif", "DejaVu Serif"]),
            "monospace" | "ui-monospace" => any(&["Menlo", "Consolas", "Liberation Mono", "DejaVu Sans Mono"]),
            name => own(name),
        });
        let found: SharedString = found.or_else(|| any(&["Times", "Times New Roman", "Liberation Serif", "DejaVu Serif"])).unwrap_or(".SystemUIFont".into()).into();
        known.insert(css.to_string(), found.clone());
        found
    })
}

fn picture_of(name: &str, color: Option<u32>, make: Option<Make>, (base, token): &Site, window: &Window, cx: &mut App) -> Option<Picture> {
    let key = color.map_or_else(|| name.to_string(), |c| format!("{c:08x} {name}"));
    let key = make.map_or(key.clone(), |m| format!("{m:?} {key}"));
    if let Some(known) = PICTURES.with_borrow(|p| p.get(&key).cloned()) {
        return known;
    }
    PICTURES.with_borrow_mut(|p| {
        if p.len() >= MAX_KEPT {
            p.clear();
        }
        p.insert(key.clone(), None);
    });
    let (url, token, written) = (crate::shared_browser::page_url(base, &format!("/{name}")), token.clone(), matches!(make, Some(Make::Written)).then(|| name.as_bytes().to_vec()));
    let svg = cx.svg_renderer();
    let read = cx.background_executor().spawn(async move {
        if let Some(own) = written {
            return read(&own, None, svg);
        }
        let got = crate::updater::block_on(get_with(&url, MAX_PICTURE, Some(&token))).ok()?;
        let straight = if got.status == 200 { read(&got.body, color, svg) } else { None }?;
        match make {
            Some(Make::Turned { turn, size, fit }) => turn_picture(&straight, turn, size, fit),
            _ => Some(straight),
        }
    });
    window.spawn(cx, async move |cx| {
        let done = read.await;
        PICTURES.with_borrow_mut(|p| p.insert(key, done));
        let _ = cx.update(|window, _| window.refresh());
    }).detach();
    None
}

fn read(file: &[u8], color: Option<u32>, svg: gpui::SvgRenderer) -> Option<Picture> {
    let head = String::from_utf8_lossy(&file[..file.len().min(400)]).to_lowercase();
    let (mut pixels, w, h, scale) = if head.contains("<svg") {
        // One that points at another picture could make this computer open any file.
        let text = String::from_utf8_lossy(file).to_lowercase();
        if text.contains("<image") || text.contains("<feimage") {
            return None;
        }
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, file.to_vec()).to_image_data(svg).ok()?;
        let side = image.size(0);
        (image.as_bytes(0)?.to_vec(), side.width.0 as u32, side.height.0 as u32, SVG_SCALE)
    } else {
        let image = crate::images::decode(file)?.into_rgba8();
        let (w, h) = image.dimensions();
        let mut pixels = image.into_raw();
        pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        (pixels, w, h, 1.0)
    };
    if let Some(color) = color {
        let [r, g, b, a] = color.to_be_bytes();
        pixels.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[b, g, r, (p[3] as u32 * a as u32 / 255) as u8]));
    }
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(w, h, pixels)?)]));
    Some(Picture { image, size: (w as f32 / scale, h as f32 / scale) })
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
        let item = |x: f32| Item { at: [x, 0.0, 1.0, 1.0], clip: [0.0, 0.0, 9.0, 9.0], fade: 1.0, fixed: false, sticky: None, turn: None, what: What::Video(None) };
        let whole = packed(vec![Step::New(vec![item(1.0), item(2.0)])]);
        let next = packed(vec![Step::Keep(1, 1), Step::New(vec![item(3.0)])]);
        let all = [&7u64.to_be_bytes()[..], &whole, &next].concat();
        let (last, page) = read_steps(&all, &Page::default()).unwrap();
        assert_eq!((last, page.items, page.scroll), (7, vec![item(2.0), item(3.0)], [0.0, 3.0]));
        assert!(read_steps(&[&8u64.to_be_bytes()[..], &next].concat(), &Page::default()).is_none(), "a change to a page it never got");
        assert!(read_steps(&all[..all.len() - 1], &Page::default()).is_none() && read_steps(&[1, 2], &Page::default()).is_none());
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
