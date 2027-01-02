use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, Bounds, Corners, Edges, Pixels, RenderImage, SharedString, Window, point, px, size};
use gryt_core::http::get_with;
use gryt_core::page_list::{self, Face, Field, Fit, Item, Page, Rect, SELECTED, Text, Turn, What, font_name};

use crate::theme::rgba;

// Where a list comes from: a site in the shared browser, a document, a board.
pub trait Source {
    // The address of one of its pictures or fonts, and the token to ask with.
    fn file(&self, name: &str) -> (String, String);

    // Something that moves by itself, like a film, and whether it could be drawn. It's black otherwise.
    fn moving(&self, _item: &Item, _at: &Placed, _window: &mut Window) -> bool {
        false
    }

    // Whether what moves all the time is better taken from there than from pictures of it.
    fn streams(&self) -> bool {
        false
    }
}

pub struct Placed {
    // All of it, and the part that's seen.
    pub at: Bounds<Pixels>,
    pub seen: Bounds<Pixels>,
}

// What part of the list is shown, and how big.
pub struct Shown {
    pub area: Bounds<Pixels>,
    pub scroll: [f32; 2],
    pub zoom: f32,
    // Those that aren't where the list says yet.
    pub gliding: crate::glide::Places,
    // Words to mark, by the number of their item.
    pub lit: HashMap<usize, Vec<(std::ops::Range<usize>, u32)>>,
    // Those that look different because of where somebody's cursor is.
    pub looks: HashMap<usize, Item>,
    // What's written in the page's field, when that's further than the page is.
    pub typed: Option<(Field, crate::typed::Typed)>,
}

// How thick the scrollbar of a box in the page is.
const BAR: f32 = 6.0;

// SVGs are drawn at twice their size.
const SVG_SCALE: f32 = 2.0;
// A tiny picture behind a whole page would be drawn a million times.
const MAX_TILES: f32 = 4000.0;

#[derive(Clone)]
struct Picture {
    image: Arc<RenderImage>,
    size: (f32, f32),
}

struct Kept {
    // None while it's being read, and when it can't be.
    picture: Option<Picture>,
    drawn: Instant,
}

impl Kept {
    fn new(picture: Option<Picture>) -> Kept {
        Kept { picture, drawn: Instant::now() }
    }

    fn bytes(&self) -> usize {
        self.picture.as_ref().and_then(|p| p.image.as_bytes(0)).map_or(0, <[u8]>::len)
    }
}

// The ones that haven't been drawn for longest go first, until the rest fits.
fn too_many(mut kept: Vec<(String, usize, Duration)>, most: usize, bytes: usize) -> Vec<String> {
    let (mut count, mut size) = (kept.len(), kept.iter().map(|k| k.1).sum::<usize>());
    kept.retain(|k| k.2 >= ON_SCREEN);
    kept.sort_by_key(|k| std::cmp::Reverse(k.2));
    kept.into_iter()
        .take_while(|k| {
            let over = count > most || size > bytes;
            if over {
                (count, size) = (count - 1, size - k.1);
            }
            over
        })
        .map(|k| k.0)
        .collect()
}

// The graphics card keeps its copy until it's dropped by hand.
fn let_go(name: &str, window: &mut Window) {
    if let Some(p) = PICTURES.with_borrow_mut(|p| p.remove(name)).and_then(|k| k.picture) {
        let _ = window.drop_image(p.image);
    }
}

const MAX_PICTURE: usize = 16 << 20;
const MAX_KEPT: usize = 600;
const MAX_BYTES: usize = 256 << 20;
const ON_SCREEN: Duration = Duration::from_secs(2);
const MAX_CANVASES: usize = 100;

// Which letters of some words are found, and the colour behind them.
type Lit<'a> = &'a [(std::ops::Range<usize>, u32)];

thread_local! {
    static PICTURES: RefCell<HashMap<String, Kept>> = RefCell::new(HashMap::new());
    static FONTS: RefCell<(HashSet<String>, HashMap<String, SharedString>)> = RefCell::new(Default::default());
}

pub fn paint(page: &Page, shown: &Shown, source: &dyn Source, window: &mut Window, cx: &mut App) {
    let (bounds, scroll, zoom) = (shown.area, shown.scroll, shown.zoom);
    let tall = f32::from(bounds.size.height) / zoom;
    page.fonts.iter().flat_map(|f| &f.files).for_each(|file| fetch_font(file, source, window, cx));
    FACES.with_borrow_mut(|f| if *f != page.fonts { f.clone_from(&page.fonts) });
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        window.paint_quad(gpui::fill(bounds, gpui::white()));
        let field = shown.typed.as_ref();
        let gone = crate::drawn_page::gone(page);
        for (n, item) in page.items.iter().enumerate() {
            let item = shown.looks.get(&n).unwrap_or(item);
            // The text cursor comes last of all, and jumps where everything else glides.
            let caret = page.field.is_some() && n + 1 == page.items.len() && item.at[2] == CARET;
            let retyped = field.is_some_and(|(f, _)| match &item.what {
                What::Text(t) => t.loose && item.at[1] == f.at[1],
                // The chosen letters too, as they're drawn with what's typed.
                What::Box { fill, .. } => caret || *fill == SELECTED && item.at[1] >= f.at[1] - 2.0 && item.at[1] < f.at[1] + f.at[3],
                _ => false,
            });
            if item.fade <= 0.0 || retyped {
                continue;
            }
            let on_its_way = shown.gliding.get(&n).filter(|_| !caret).map(|p| Item { at: p.at, clip: p.clip, fade: p.fade, ..item.clone() });
            let item = on_its_way.as_ref().unwrap_or(item);
            let held = [item.inner, item.sticky];
            let moves = item.inner.or(item.sticky);
            let inside = moves.map(|_| { let (at, clip) = page.laid(item.at, item.clip, held, scroll[1], &gone); Item { at, clip, ..item.clone() } });
            // Where it is in Chromium's own window, for what's cut out of its picture.
            let there = moves.map_or(item.at, |_| page.laid(item.at, item.clip, held, page.scroll[1], |s| s.by).0);
            let there = crate::page_engine::there(page, n).unwrap_or(there);
            let item = inside.as_ref().unwrap_or(item);
            if item.inner.is_some() && (item.clip[2] <= 0.0 || item.clip[3] <= 0.0) {
                continue;
            }
            let [aside, up] = if item.fixed { [0.0; 2] } else { scroll };
            let top = item.at[1].max(item.clip[1]) - up;
            let bottom = (item.at[1] + item.at[3]).min(item.clip[1] + item.clip[3]) - up;
            // A shadow reaches outside its box.
            let reach = if matches!(item.what, What::Shadow { .. }) { 100.0 } else { 0.0 };
            if bottom + reach < 0.0 || top - reach > tall {
                continue;
            }
            let place = |[x, y, w, h]: Rect| Bounds::new(bounds.origin + point(px((x - aside) * zoom), px((y - up) * zoom)), size(px(w * zoom), px(h * zoom)));
            window.with_content_mask(Some(gpui::ContentMask { bounds: place(item.clip) }), |window| {
                let (still, moves) = match &item.what {
                    What::Canvas { id, picture: Some(name), busy } => (latest(id, name, None, None, source, window, cx), *busy),
                    What::Canvas { .. } | What::Video(_) => (None, true),
                    _ => (None, false),
                };
                if let Some(p) = still.filter(|_| !moves || !source.streams()) {
                    lay(&p, Fit::Stretch, item.at, Corners::default(), &place, window);
                } else if matches!(item.what, What::Video(_) | What::Canvas { .. }) {
                    let at = place(item.at);
                    let placed = Placed { at, seen: at.intersect(&place(item.clip)).intersect(&bounds) };
                    window.paint_quad(gpui::fill(placed.seen, gpui::black()));
                    source.moving(&Item { at: there, ..item.clone() }, &placed, window);
                } else {
                    thing(item, source, zoom, &place, shown.lit.get(&n).map_or(&[], Vec::as_slice), window, cx);
                }
            });
        }
    });
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        let gone = crate::drawn_page::gone(page);
        for s in &page.boxes {
            let ([x, y, w, h], [_, _, sw, sh]) = page.laid(s.at, s.at, [s.inside, s.sticky], scroll[1], &gone);
            if sw <= 0.0 || sh <= 0.0 {
                continue;
            }
            let [aside, up] = if s.fixed { [0.0; 2] } else { scroll };
            let thumb = |seen: f32, most: f32, by: f32| { let long = (seen * seen / (seen + most)).max(BAR * 2.0).min(seen); (by / most * (seen - long), long) };
            let mut bar = |r: Rect| window.paint_quad(gpui::fill(Bounds::new(bounds.origin + point(px((r[0] - aside) * zoom), px((r[1] - up) * zoom)), size(px(r[2] * zoom), px(r[3] * zoom))), gpui::rgba(0x7a7a7ad9)).corner_radii(px(BAR / 2.0 * zoom)));
            let by = gone(s);
            if s.bars[1] && s.most[1] > 0.0 {
                let (down, long) = thumb(h, s.most[1], by[1]);
                bar([x + w + BAR / 2.0, y + down, BAR, long]);
            }
            if s.bars[0] && s.most[0] > 0.0 {
                let (along, long) = thumb(w, s.most[0], by[0]);
                bar([x + along, y + h + BAR / 2.0, long, BAR]);
            }
        }
    });
    if let Some((f, typed)) = &shown.typed {
        let [aside, up] = if f.fixed { [0.0; 2] } else { scroll };
        let place = |[x, y, w, h]: Rect| Bounds::new(bounds.origin + point(px((x - aside) * zoom), px((y - up) * zoom)), size(px(w * zoom), px(h * zoom)));
        let (at, room) = page.laid(f.at, f.room, [f.inner, f.sticky], scroll[1], crate::drawn_page::gone(page));
        let clip = place(room).intersect(&bounds);
        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| write(f, typed, zoom, place(at), window, cx));
    }
    let kept = PICTURES.with_borrow(|p| p.iter().map(|(name, k)| (name.clone(), k.bytes(), k.drawn.elapsed())).collect());
    too_many(kept, MAX_KEPT, MAX_BYTES).iter().for_each(|name| let_go(name, window));
}

// Has its picture fetched before it's shown.
pub fn ready(item: &Item, source: &dyn Source, window: &Window, cx: &mut App) {
    match &item.what {
        What::Picture { picture, .. } => drop(picture_of(picture, None, None, source, window, cx)),
        What::Stencil { picture, color, .. } => drop(picture_of(picture, Some(*color), None, source, window, cx)),
        _ => {}
    }
}

fn faded(color: u32, by: f32) -> gpui::Hsla {
    gpui::Hsla::from(rgba(color)).opacity(by)
}

fn thing(item: &Item, source: &dyn Source, zoom: f32, place: &dyn Fn(Rect) -> Bounds<Pixels>, lit: Lit, window: &mut Window, cx: &mut App) {
    let at = place(item.at);
    let ink = |c: u32| faded(c, item.fade);
    let corners = |[a, b, c, d]: [f32; 4]| Corners { top_left: px(a * zoom), top_right: px(b * zoom), bottom_right: px(c * zoom), bottom_left: px(d * zoom) };
    if let Some(turn) = item.turn {
        return turned(item, turn, source, zoom, place, window, cx);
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
            // GPUI's blur is half as wide as CSS says it is.
            let shadow = gpui::BoxShadow { color: ink(*color), offset: point(px(x * zoom), px(y * zoom)), blur_radius: px(blur * zoom / 2.0), spread_radius: px(spread * zoom), inset: false };
            window.paint_drop_shadows(at, corners(*round), &[shadow]);
        }
        What::Text(text) => words(text, item, zoom, at, place(item.clip), lit, window, cx),
        What::Picture { round, picture, fit } => {
            // A drawing that's written in the page itself.
            let (name, make) = picture.strip_prefix("svg:").map_or((&**picture, None), |s| (s, Some(Make::Written)));
            let now = picture_of(name, None, make, source, window, cx);
            if let Some(p) = if make.is_some() { or_before(now, name, item.at) } else { now } {
                lay(&p, *fit, item.at, corners(*round), place, window);
            }
        }
        What::Stencil { picture, color, fit } => {
            if let Some(p) = picture_of(picture, Some(*color), None, source, window, cx) {
                lay(&p, *fit, item.at, Corners::default(), place, window);
            }
        }
        What::Video(_) | What::Canvas { .. } => {}
    }
}

// The same name at every angle: its middle stays about where it is, or moves a little.
fn spinning(known: &mut Vec<(String, [f32; 2], u64)>, what: &str, middle: [f32; 2]) -> String {
    let near = |at: &[f32; 2]| (at[0] - middle[0]).hypot(at[1] - middle[1]) < NEAR;
    let n = if let Some(k) = known.iter_mut().find(|(k, at, _)| k == what && near(at)) {
        k.1 = middle;
        k.2
    } else {
        let n = known.last().map_or(0, |k| k.2 + 1);
        if known.len() >= MAX_CANVASES {
            known.remove(0);
        }
        known.push((what.into(), middle, n));
        n
    };
    format!("spinning {n}")
}

const NEAR: f32 = 8.0;

thread_local! {
    static SPINNING: RefCell<Vec<(String, [f32; 2], u64)>> = const { RefCell::new(vec![]) };
}

// Turned things are made into a picture, as nothing here can be drawn at an angle.
fn turned(item: &Item, turn: Turn, source: &dyn Source, zoom: f32, place: &dyn Fn(Rect) -> Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let [x, y, w, h] = item.at;
    let id = SPINNING.with_borrow_mut(|s| spinning(s, &format!("{:?}", item.what), [x + w / 2.0, y + h / 2.0]));
    let [a, b, c, d] = turn.map(f32::abs);
    let (wide, tall) = (a * w + c * h, b * w + d * h);
    // As big as the picture is, which can still be the one of the angle before.
    let around = |p: &Picture, by: f32| [x + (w - p.size.0 / by) / 2.0, y + (h - p.size.1 / by) / 2.0, p.size.0 / by, p.size.1 / by];
    let ink = |c: u32| {
        let c = rgba(c);
        format!("rgb({},{},{})\" fill-opacity=\"{}", (c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8, c.a * item.fade)
    };
    let part = |[x, y, w, h]: Rect, c: u32| format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{}\"/>", ink(c));
    let shape = match &item.what {
        What::Box { fill, round } => format!("<rect width=\"{w}\" height=\"{h}\" rx=\"{}\" fill=\"{}\"/>", round[0], ink(*fill)),
        What::Border { wide, color, round } if round[0] > 0.0 && wide.iter().all(|s| *s == wide[0]) => ring([w, h], wide[0], round[0], &color.map(ink)),
        What::Border { wide: s, color, .. } => [([0.0, 0.0, w, s[0]], 0), ([w - s[1], 0.0, s[1], h], 1), ([0.0, h - s[2], w, s[2]], 2), ([0.0, 0.0, s[3], h], 3)].into_iter().filter(|(_, i)| s[*i] > 0.0).map(|(r, i)| part(r, color[i])).collect(),
        What::Picture { picture, fit, .. } => {
            let make = Make::Turned { turn, size: (w, h), fit: *fit };
            if let Some(p) = latest(&id, picture, None, Some(make), source, window, cx) {
                lay(&p, Fit::Stretch, around(&p, 1.0), Corners::default(), place, window);
            }
            return;
        }
        What::Stencil { picture, color, fit } => {
            let make = Make::Turned { turn, size: (w, h), fit: *fit };
            if let Some(p) = latest(&id, picture, Some(*color), Some(make), source, window, cx) {
                lay(&p, Fit::Stretch, around(&p, 1.0), Corners::default(), place, window);
            }
            return;
        }
        _ => return,
    };
    let [a, b, c, d] = turn;
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\"><g transform=\"scale({zoom}) translate({} {}) matrix({a} {b} {c} {d} 0 0) translate({} {})\">{shape}</g></svg>", (wide * zoom).max(1.0), (tall * zoom).max(1.0), wide / 2.0, tall / 2.0, -w / 2.0, -h / 2.0);
    if let Some(p) = latest(&id, &svg, None, Some(Make::Written), source, window, cx) {
        lay(&p, Fit::Stretch, around(&p, zoom), Corners::default(), place, window);
    }
}

// A border with round corners, such as a spinner's. Each side has its own colour up to the middle of the corners.
fn ring([w, h]: [f32; 2], wide: f32, round: f32, inks: &[String; 4]) -> String {
    let m = w.min(h) / 2.0;
    let line = format!("x=\"{0}\" y=\"{0}\" width=\"{1}\" height=\"{2}\" rx=\"{3}\"", wide / 2.0, (w - wide).max(0.0), (h - wide).max(0.0), (round.min(m) - wide / 2.0).max(0.0));
    let (r, b) = (w - m, h - m);
    let sides = [format!("0 0 {w} 0 {r} {m} {m} {m}"), format!("{w} 0 {w} {h} {r} {b} {r} {m}"), format!("0 {h} {w} {h} {r} {b} {m} {b}"), format!("0 0 0 {h} {m} {b} {m} {m}")];
    sides.iter().zip(inks).enumerate().map(|(i, (side, ink))| format!("<clipPath id=\"s{i}\"><polygon points=\"{side}\"/></clipPath><rect {line} fill=\"none\" stroke-width=\"{wide}\" stroke=\"{}\" clip-path=\"url(#s{i})\"/>", ink.replace("fill-opacity", "stroke-opacity"))).collect()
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

// Each tile is rounded by itself, so only the ones in the corners are, and there only on the outside.
fn rounded(at: Rect, to: Rect, round: Corners<Pixels>) -> Corners<Pixels> {
    let (left, top) = (to[0] <= at[0] + 0.5, to[1] <= at[1] + 0.5);
    let (right, bottom) = (to[0] + to[2] >= at[0] + at[2] - 0.5, to[1] + to[3] >= at[1] + at[3] - 0.5);
    let only = |on: bool, r: Pixels| if on { r } else { px(0.0) };
    Corners {
        top_left: only(left && top, round.top_left),
        top_right: only(right && top, round.top_right),
        bottom_right: only(right && bottom, round.bottom_right),
        bottom_left: only(left && bottom, round.bottom_left),
    }
}

fn lay(p: &Picture, fit: Fit, at: Rect, round: Corners<Pixels>, place: &dyn Fn(Rect) -> Bounds<Pixels>, window: &mut Window) {
    let one = fit.lay(at, p.size);
    let mut draw = |to: Rect| drop(window.paint_image(place(at), place(to), rounded(at, to, round), p.image.clone(), 0, false));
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

const CARET: f32 = 1.5;

fn font_of(text: &Text, window: &Window) -> gpui::Font {
    let font = || gpui::Font {
        weight: gpui::FontWeight(text.weight as f32),
        style: if text.italic { gpui::FontStyle::Italic } else { gpui::FontStyle::Normal },
        ..gpui::font(family(&text.family, window))
    };
    own_font(text).unwrap_or_else(font)
}

// The words in a field and the text cursor after them. A line that's too long moves along, as it does in a browser.
fn write(f: &Field, typed: &crate::typed::Typed, zoom: f32, at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let run = gpui::TextRun { len: typed.text.len(), font: font_of(&f.words, window), color: faded(f.words.color, 1.0), background_color: None, underline: None, strikethrough: None, font_size: None, letter_spacing: None };
    let line = window.text_system().shape_line(typed.text.clone().into(), px(f.words.size * zoom), &[run], None);
    let along = |n: usize| line.x_for_index(typed.text.char_indices().nth(n).map_or(typed.text.len(), |(i, _)| i));
    let [other, caret] = typed.chosen.map(along);
    let over = (caret + px(CARET * zoom) - at.size.width).max(px(0.0));
    let start = at.origin - point(over, px(0.0));
    if other != caret {
        window.paint_quad(gpui::fill(Bounds::from_corners(start + point(other.min(caret), px(0.0)), start + point(other.max(caret), at.size.height)), faded(SELECTED, 1.0)));
    }
    let _ = line.paint(start, at.size.height, gpui::TextAlign::Left, None, window, cx);
    window.paint_quad(gpui::fill(Bounds::new(start + point(caret, px(0.0)), size(px(CARET * zoom), at.size.height)), faded(f.ink, 1.0)));
}

fn words(text: &Text, item: &Item, zoom: f32, at: Bounds<Pixels>, clip: Bounds<Pixels>, lit: Lit, window: &mut Window, cx: &mut App) {
    let font = font_of(text, window);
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

thread_local! {
    // The site's own fonts on the page that's being drawn, and whether each file is here.
    static FACES: RefCell<Vec<Face>> = const { RefCell::new(vec![]) };
    static FILES: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
}

// The app can't let go of a font again, so there's a limit to how many it takes.
const MAX_FONTS: usize = 400;

fn fetch_font(file: &str, source: &dyn Source, window: &Window, cx: &mut App) {
    if FILES.with_borrow(|f| f.contains_key(file) || f.len() >= MAX_FONTS) {
        return;
    }
    // Our own layout has it already, as it needs to know how wide the letters are.
    let here = crate::page_engine::has_font(file);
    FILES.with_borrow_mut(|f| f.insert(file.into(), here));
    if here {
        return;
    }
    let ((url, token), file) = (source.file(file), file.to_string());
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
    let mut here = files.iter().filter(|f| FILES.with_borrow(|all| all.get(*f) == Some(&true)) || crate::page_engine::has_font(f)).map(|f| font_name(f));
    let mut font = gpui::font(here.next()?);
    let rest: Vec<String> = here.collect();
    font.fallbacks = (!rest.is_empty()).then(|| gpui::FontFallbacks::from_fonts(rest));
    Some(font)
}

// The first of the page's fonts this computer has.
fn any(names: &[&str], here: &HashSet<String>) -> Option<String> {
    names.iter().find(|n| here.contains(**n)).map(|n| n.to_string())
}

// What a family in a page is called on this computer. None when it isn't here.
pub fn installed(name: &str, here: &HashSet<String>) -> Option<String> {
    match name {
        "system-ui" | "-apple-system" | "BlinkMacSystemFont" | "ui-sans-serif" => Some(".SystemUIFont".to_string()),
        "sans-serif" => any(&["Helvetica", "Arial", "Liberation Sans", "DejaVu Sans"], here),
        "serif" | "ui-serif" => any(&SERIF, here),
        "monospace" | "ui-monospace" => any(&["Menlo", "Consolas", "Liberation Mono", "DejaVu Sans Mono"], here),
        name => any(&[name], here),
    }
}

const SERIF: [&str; 4] = ["Times", "Times New Roman", "Liberation Serif", "DejaVu Serif"];

pub fn family_in(css: &str, here: &HashSet<String>) -> SharedString {
    let found = css.split(',').map(|f| f.trim().trim_matches(['"', '\''])).find_map(|name| installed(name, here));
    found.or_else(|| any(&SERIF, here)).unwrap_or(".SystemUIFont".into()).into()
}

fn family(css: &str, window: &Window) -> SharedString {
    FONTS.with_borrow_mut(|(here, known)| {
        if let Some(f) = known.get(css) {
            return f.clone();
        }
        if here.is_empty() {
            here.extend(window.text_system().all_font_names());
        }
        let found = family_in(css, here);
        known.insert(css.to_string(), found.clone());
        found
    })
}

// How many pictures are here, and how many are on their way or can't be had.
pub fn pictures() -> (usize, usize) {
    PICTURES.with_borrow(|p| {
        let here = p.values().filter(|k| k.picture.is_some()).count();
        (here, p.len() - here)
    })
}

fn key_of(name: &str, color: Option<u32>, make: Option<Make>) -> String {
    let key = color.map_or_else(|| name.to_string(), |c| format!("{c:08x} {name}"));
    make.map_or(key.clone(), |m| format!("{m:?} {key}"))
}

fn kept(name: &str) -> Option<Option<Picture>> {
    PICTURES.with_borrow_mut(|p| {
        let k = p.get_mut(name)?;
        k.drawn = Instant::now();
        Some(k.picture.clone())
    })
}

fn picture_of(name: &str, color: Option<u32>, make: Option<Make>, source: &dyn Source, window: &Window, cx: &mut App) -> Option<Picture> {
    let key = key_of(name, color, make);
    if let Some(known) = kept(&key) {
        return known;
    }
    // It's turned from the one that's here, and not fetched again for every angle.
    let straight = if let Some(Make::Turned { .. }) = make { Some(picture_of(name, color, None, source, window, cx)?) } else { None };
    PICTURES.with_borrow_mut(|p| p.insert(key.clone(), Kept::new(None)));
    let written = match make {
        Some(Make::Written) => Some(name.as_bytes().to_vec()),
        Some(Make::Turned { .. }) => None,
        None => name.strip_prefix("data:").and_then(page_list::written_out).or_else(|| crate::page_engine::file(name)),
    };
    let (url, token) = source.file(name);
    let svg = cx.svg_renderer();
    let read = cx.background_executor().spawn(async move {
        if let Some(own) = written {
            return read(&own, color, svg);
        }
        if let (Some(p), Some(Make::Turned { turn, size, fit })) = (straight, make) {
            return turn_picture(&p, turn, size, fit);
        }
        let got = crate::updater::block_on(get_with(&url, MAX_PICTURE, Some(&token))).ok()?;
        if got.status == 200 { read(&got.body, color, svg) } else { None }
    });
    window.spawn(cx, async move |cx| {
        let done = read.await;
        PICTURES.with_borrow_mut(|p| p.insert(key, Kept::new(done)));
        let _ = cx.update(|window, _| window.refresh());
    }).detach();
    None
}

// A drawing that moves is a new one each time. The one that was here before stays until that's ready.
fn or_before(now: Option<Picture>, name: &str, at: Rect) -> Option<Picture> {
    let place = at.map(|v| v.round() as i32);
    WRITTEN.with_borrow_mut(|w| {
        if now.is_none() {
            return w.get(&place).and_then(|k| kept(k).flatten());
        }
        if w.len() > MAX_WRITTEN {
            w.clear();
        }
        w.insert(place, key_of(name, None, Some(Make::Written)));
        now
    })
}

const MAX_WRITTEN: usize = 500;

// The one that's shown of each thing that keeps changing, and the one on its way with when it was asked for.
#[derive(Default)]
struct Frames {
    shown: Option<String>,
    asked: Option<(String, Instant)>,
}

thread_local! {
    static CANVASES: RefCell<HashMap<String, Frames>> = RefCell::new(HashMap::new());
    static WRITTEN: RefCell<HashMap<[i32; 4], String>> = RefCell::new(HashMap::new());
}

const GIVE_UP: Duration = Duration::from_secs(2);

// The last one that's here, so it doesn't blink while the next is on its way. Only one is asked for at a time.
fn latest(id: &str, name: &str, color: Option<u32>, make: Option<Make>, source: &dyn Source, window: &mut Window, cx: &mut App) -> Option<Picture> {
    let key = key_of(name, color, make);
    let have = |n: &str| kept(n).flatten();
    let mut f = CANVASES.with_borrow_mut(|c| {
        if c.len() > MAX_CANVASES && !c.contains_key(id) {
            c.clear();
        }
        c.remove(id).unwrap_or_default()
    });
    if let Some((next, at)) = f.asked.take() {
        if have(&next).is_some() {
            if let Some(old) = f.shown.replace(next.clone()).filter(|o| *o != next) {
                let_go(&old, window);
            }
        } else if at.elapsed() < GIVE_UP {
            f.asked = Some((next, at));
        } else {
            let_go(&next, window);
        }
    }
    if f.asked.is_none() && f.shown.as_deref() != Some(&key) {
        let _ = picture_of(name, color, make, source, window, cx);
        f.asked = Some((key, Instant::now()));
    }
    let shown = f.shown.as_deref().and_then(have);
    CANVASES.with_borrow_mut(|c| c.insert(id.into(), f));
    shown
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

    #[test]
    fn tiles_are_only_round_where_the_box_is() {
        let of = |x: f32, y: f32| { let c = rounded([10.0, 10.0, 80.0, 40.0], [x, y, 40.0, 40.0], Corners::all(px(8.0))); [c.top_left, c.top_right, c.bottom_right, c.bottom_left].map(f32::from) };
        assert_eq!((of(10.0, 10.0), of(50.0, 10.0)), ([8.0, 0.0, 0.0, 8.0], [0.0, 8.0, 8.0, 0.0]));
        assert_eq!(of(30.0, 20.0), [0.0; 4]);
    }

    #[test]
    fn a_spinner_keeps_its_name_while_it_wobbles_and_two_alike_have_their_own() {
        let mut known = vec![];
        let (a, b) = (spinning(&mut known, "ring", [100.0, 50.0]), spinning(&mut known, "ring", [140.0, 50.0]));
        assert!(a != b && spinning(&mut known, "square", [100.0, 50.0]) != a);
        assert_eq!((spinning(&mut known, "ring", [101.2, 49.4]), spinning(&mut known, "ring", [139.0, 50.6])), (a, b));
    }

    #[test]
    fn pictures_not_drawn_for_longest_go_first_and_none_on_screen() {
        let kept = || [("new", 50, 0), ("old", 50, 60), ("older", 50, 90), ("recent", 50, 5)].map(|(n, b, s)| (n.to_string(), b, Duration::from_secs(s))).to_vec();
        assert!(too_many(kept(), 4, 200).is_empty());
        assert_eq!(too_many(kept(), 4, 120), ["older", "old"]);
        assert_eq!(too_many(kept(), 3, 999), ["older"]);
        assert_eq!(too_many(kept(), 0, 0), ["older", "old", "recent"]);
    }
}
