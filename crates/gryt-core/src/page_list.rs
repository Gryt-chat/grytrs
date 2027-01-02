use std::collections::HashMap;

use serde::{Deserialize, Serialize};

// Left, top, width and height, on the page.
pub type Rect = [f32; 4];

// A page as the server hands it out: plain things to draw, first to last. The apps draw these and decide nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub view: [f32; 2],
    // How much of the window's width is taken by Chromium's scrollbar.
    #[serde(default)]
    pub bar: f32,
    // Whether sites are told that dark is preferred.
    #[serde(default)]
    pub dark: bool,
    // Where Chromium itself has scrolled to. Everybody else has a place of their own.
    pub scroll: [f32; 2],
    // Another number is another page.
    pub doc: i64,
    // How many times the page has scrolled by itself, and for whom: a link inside it, or the space bar.
    pub jumps: u32,
    pub jumped: u32,
    pub places: Vec<(u32, [f32; 2])>,
    pub url: String,
    // Who has the mouse, which pointer it is there, and the link under it.
    pub over: (u32, u8, String),
    // Boxes in the page that scroll on their own.
    pub scrollers: Vec<Rect>,
    // Those the apps scroll themselves. One comes after the one it's in.
    #[serde(default)]
    pub boxes: Vec<Scroller>,
    pub sticky: Vec<Sticky>,
    // Where the films, canvases and pages inside the page are.
    #[serde(default)]
    pub things: Vec<Touch>,
    // Boxes that only the site's own code scrolls, and how far they've gone.
    #[serde(default)]
    pub slid: Vec<(i64, [f32; 2])>,
    pub films: Vec<Film>,
    #[serde(default)]
    pub fonts: Vec<Face>,
    // What can be pressed and written in, from the back to the front. None when it's as before.
    pub touch: Option<Vec<Touch>>,
    // How they look when they're pointed at. None when it's as before.
    #[serde(default)]
    pub reacts: Option<Vec<React>>,
    // Things that look different when they're pointed at, and do nothing when they're pressed. Left out when it's as before.
    #[serde(default)]
    pub zones: Option<Vec<Touch>>,
    // The one that's written in now, when what's typed can be shown before the server has it.
    #[serde(default)]
    pub field: Option<Field>,
    // For everybody who writes or presses: the last thing they did that's surely in here, and the last that may be.
    #[serde(default)]
    pub heard: Vec<(u32, u32, u32)>,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Point {
    // Hides what's behind it, and is nothing itself.
    Nothing,
    Press,
    Write,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Touch {
    pub at: Rect,
    // Its place is in the window and not on the page.
    pub fixed: bool,
    pub kind: Point,
    // Which thing on the page it is. 0 when that isn't told.
    #[serde(default)]
    pub of: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<u16>,
}

// What's behind chosen words.
pub const SELECTED: u32 = 0x3b82_f659;

// A field for one line of words, with the text cursor in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    // What the words are cut off by, and where their line is.
    pub room: Rect,
    pub at: Rect,
    pub fixed: bool,
    pub words: Text,
    // Which letters are chosen, counted in letters. The same twice is only where the cursor stands.
    pub chosen: [u32; 2],
    pub ink: u32,
    pub secret: bool,
    // It has many lines, and the layout shows what's typed in it.
    #[serde(default)]
    pub many: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<u16>,
}

// One thing that can be pressed, and what in it changes. The apps show it at once, and the server comes after.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct React {
    pub of: i64,
    pub parts: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub rest: Item,
    pub over: Item,
    pub down: Item,
    // How long the site takes to get there, and back again.
    #[serde(default)]
    pub ms: [u16; 2],
    // A card it's in, and how it looks when only that is pointed at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<(i64, Item)>,
}

// The site's own font for words in this family, weight and slant: files to fetch, the one with ordinary letters first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub files: Vec<String>,
}

// What a font calls itself once it's made from this file, with its weight when it's one of many in there.
pub fn font_name(file: &str) -> String {
    format!("Gryt page {}{}", file.get(..16).unwrap_or(file), file.get(64..).unwrap_or_default())
}

// A file's own name, and the weight and width that are made from it when it's a font with many: "<name>-700w90". 0 is as it comes, and it's None for anything else.
pub fn file_name(asked: &str) -> Option<(&str, (u16, u16))> {
    let (name, cut) = asked.split_once('-').map_or((asked, None), |(n, c)| (n, Some(c)));
    let number = |n: &str| n.parse().ok().filter(|n| (1..=1000).contains(n));
    let cut = match cut.map(|c| c.split_once('w').map_or((c, None), |(a, b)| (a, Some(b)))) {
        None => (0, 0),
        Some((weight, None)) => (number(weight)?, 0),
        Some((weight, Some(width))) => (if weight.is_empty() { 0 } else { number(weight)? }, number(width)?),
    };
    (name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())).then_some((name, cut))
}

// A film as the site's own player got it, in parts the apps fetch, unpack and play themselves.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Film {
    pub id: String,
    pub clock: Clock,
    pub parts: Vec<Part>,
    // The site's own sound, in parts of its own. Empty when it can't be passed on, and then it comes with the tab's.
    #[serde(default)]
    pub sound: Vec<Part>,
    // How loud the page has it, from nothing to 1.
    #[serde(default)]
    pub loud: f32,
}

// From and to are seconds in the film. Shift is added to the times inside the part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub head: String,
    pub from: f64,
    pub to: f64,
    pub shift: f64,
}

// Where the film was, how fast it goes, and when that was: the server's clock in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    pub at: f64,
    pub rate: f32,
    pub when: u32,
}

impl Clock {
    pub fn now(&self, server_us: u32) -> f64 {
        self.at + f64::from(server_us.wrapping_sub(self.when) as i32) / 1e6 * f64::from(self.rate)
    }
}

// A box in the page that scrolls by itself. Its things say which one they belong to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scroller {
    // Chromium's number for the element.
    pub id: i64,
    // The part of it that's seen, where the things around it are counted from.
    pub at: Rect,
    pub fixed: bool,
    // How far it has scrolled, and how far it can.
    pub by: [f32; 2],
    pub most: [f32; 2],
    // Whether the site shows a scrollbar: along the bottom, and on the side.
    pub bars: [bool; 2],
    // How much room they take there.
    #[serde(default)]
    pub gutter: [f32; 2],
    pub inside: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<u16>,
}

// The box that something scrolls with, and what it sticks with.
pub type Held = [Option<u16>; 2];

// Something that follows along for part of the page. Its things say which one they belong to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sticky {
    // Where it is in the list's own places, and how far from the top it stops.
    pub at: f32,
    pub top: f32,
    pub first: f32,
    pub last: f32,
    // The box it sticks in. None when that's the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<u16>,
}

impl Sticky {
    // How much further down it is for someone who has scrolled to here.
    pub fn shift(&self, scroll: f32) -> f32 {
        (scroll + self.top).min(self.last).max(self.first) - self.at
    }
}

// A colour, and where it is from 0 to 1.
pub type Stop = (u32, f32);

// One piece for each pair of colours, as the apps draw two at a time. Each is the whole box, seen through its own strip.
pub fn strips([x, y, w, h]: Rect, angle: f32, stops: &[Stop]) -> Vec<(Rect, Stop, Stop)> {
    let (first, last) = (stops[0], stops[stops.len() - 1]);
    if stops.len() == 2 || angle % 90.0 != 0.0 {
        return vec![([x, y, w, h], first, last)];
    }
    let mut ends = vec![(first.0, 0.0)];
    ends.extend(stops.iter().map(|s| (s.0, s.1.clamp(0.0, 1.0))));
    ends.push((last.0, 1.0));
    let part = |a: f32, b: f32| match angle as i32 {
        0 => [x, y + h * (1.0 - b), w, h * (b - a)],
        90 => [x + w * a, y, w * (b - a), h],
        180 => [x, y + h * a, w, h * (b - a)],
        _ => [x + w * (1.0 - b), y, w * (b - a), h],
    };
    ends.windows(2).filter(|p| p[1].1 > p[0].1).map(|p| (part(p[0].1, p[1].1), p[0], p[1])).collect()
}

// The part that's in both. Nothing wide or tall when there's none.
pub fn cross(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [x, y, ((a[0] + a[2]).min(b[0] + b[2]) - x).max(0.0), ((a[1] + a[3]).min(b[1] + b[3]) - y).max(0.0)]
}

// What the server sends each time: the page without its things, and how to get those from the ones before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub head: Page,
    pub steps: Vec<Step>,
}

impl Page {
    // Whether something in or near this window can only be shown from Chromium's own picture.
    pub fn needs_video(&self, at: [f32; 2]) -> bool {
        let near = |r: &Rect, on: [f32; 2]| r[0] < on[0] + self.view[0] && r[0] + r[2] > on[0] && r[1] < on[1] + 2.0 * self.view[1] && r[1] + r[3] > on[1] - self.view[1];
        self.items.iter().filter(|i| near(&i.at, if i.fixed { [0.0; 2] } else { at })).any(|i| match &i.what {
            What::Video(Some(id)) => !self.films.iter().any(|f| f.id == *id),
            What::Video(None) => true,
            What::Canvas { picture, busy, .. } => *busy || picture.is_none(),
            _ => false,
        })
    }

    // Nothing to see but the page's own colour.
    pub fn empty(&self) -> bool {
        self.items.iter().all(|i| matches!(i.what, What::Box { .. }))
    }

    // Everything here that changes its look, from what's in front and outwards.
    pub fn lit_by(&self, on: [f32; 2], at: (f32, f32), by: impl Fn(&Scroller) -> [f32; 2]) -> Vec<i64> {
        let touched = self.under(on, at, &by);
        let first = touched.first().copied();
        // Something in front that lies outside a card, like a menu over it, keeps the pointer off it.
        let free = |z: &&Touch| first.is_none_or(|t| t.fixed == z.fixed && { let c = cross(self.laid(t.at, t.at, [t.inner, t.sticky], on[1], &by).1, self.laid(z.at, z.at, [z.inner, z.sticky], on[1], &by).1); c[2] > 0.0 && c[3] > 0.0 });
        let zones = self.zones.iter().flatten().rev().filter(|z| self.holds(z.at, [z.inner, z.sticky], z.fixed, on, at, &by)).filter(free);
        let mut out: Vec<i64> = vec![];
        for of in touched.iter().map(|t| t.of).chain(zones.map(|z| z.of)) {
            if !out.contains(&of) {
                out.push(of);
            }
        }
        out
    }

    // Where something really is, and what it's cut off by, when its boxes have scrolled this far.
    pub fn laid(&self, mut at: Rect, mut clip: Rect, [mut next, mut sticky]: Held, down: f32, by: impl Fn(&Scroller) -> [f32; 2]) -> (Rect, Rect) {
        loop {
            let scrolls = next.and_then(|i| self.boxes.get(usize::from(i)));
            if let Some(s) = sticky.and_then(|i| self.sticky.get(usize::from(i))).filter(|s| s.inner == next) {
                let more = s.shift(scrolls.map_or(down, |b| b.at[1] + by(b)[1]));
                (at[1], clip[1], sticky) = (at[1] + more, clip[1] + more, None);
            }
            let Some(s) = scrolls else { break };
            let [x, y] = by(s);
            for r in [&mut at, &mut clip] {
                (r[0], r[1]) = (r[0] - x, r[1] - y);
            }
            clip = cross(clip, s.at);
            (next, sticky) = (s.inside, sticky.or(s.sticky));
        }
        (at, clip)
    }

    fn holds(&self, r: Rect, held: Held, fixed: bool, on: [f32; 2], at: (f32, f32), by: impl Fn(&Scroller) -> [f32; 2]) -> bool {
        let (x, y) = (at.0 * self.view[0], at.1 * self.view[1]);
        let (x, y) = if fixed { (x, y) } else { (x + on[0], y + on[1]) };
        let r = self.laid(r, r, held, on[1], by).1;
        x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
    }

    // The boxes here, the innermost first.
    pub fn boxes_under(&self, on: [f32; 2], at: (f32, f32), by: impl Fn(&Scroller) -> [f32; 2]) -> Vec<&Scroller> {
        self.boxes.iter().rev().filter(|s| self.holds(s.at, [s.inside, s.sticky], s.fixed, on, at, &by)).collect()
    }

    // What somebody points at, from where they are in their window: 0 to 1 each way.
    pub fn pointed(&self, who: u32, at: (f32, f32), by: impl Fn(&Scroller) -> [f32; 2]) -> Point {
        self.under(self.place_of(who), at, by).first().map_or(Point::Nothing, |t| t.kind)
    }

    // The topmost thing here for someone who has scrolled to this place, and those it's inside.
    pub fn under(&self, on: [f32; 2], at: (f32, f32), by: impl Fn(&Scroller) -> [f32; 2]) -> Vec<&Touch> {
        let hit = |t: &&Touch| self.holds(t.at, [t.inner, t.sticky], t.fixed, on, at, &by);
        self.touch.iter().flatten().rev().filter(hit).take_while(|t| t.kind != Point::Nothing).collect()
    }

    // The things in the list that react, by their number: which thing they're in, which part of it, and how they can look.
    pub fn changing(&self) -> HashMap<usize, (i64, usize, &Change)> {
        let place = |i: &Item| i.at.map(f32::to_bits);
        let mut by: HashMap<[u32; 4], Vec<(i64, usize, &Change)>> = HashMap::new();
        for (of, n, c) in self.reacts.iter().flatten().flat_map(|r| r.parts.iter().enumerate().map(|(n, c)| (r.of, n, c))) {
            by.entry(place(&c.rest)).or_default().push((of, n, c));
        }
        let find = |i: &Item| by.get(&place(i))?.iter().find(|(_, _, c)| *i == c.rest).copied();
        self.items.iter().enumerate().filter_map(|(n, i)| Some((n, find(i)?))).collect()
    }

    pub fn head(&self) -> Page {
        Page { items: vec![], places: self.places.clone(), scrollers: self.scrollers.clone(), boxes: self.boxes.clone(), sticky: self.sticky.clone(), things: self.things.clone(), slid: self.slid.clone(), films: self.films.clone(), fonts: self.fonts.clone(), touch: self.touch.clone(), reacts: self.reacts.clone(), zones: self.zones.clone(), field: self.field.clone(), heard: self.heard.clone(), url: self.url.clone(), over: self.over.clone(), ..*self }
    }

    pub fn next(&self, u: Update) -> Option<Page> {
        let touch = u.head.touch.clone().or_else(|| self.touch.clone());
        let reacts = u.head.reacts.clone().or_else(|| self.reacts.clone());
        let zones = u.head.zones.clone().or_else(|| self.zones.clone());
        Some(Page { items: follow(&self.items, &u.steps)?, touch, reacts, zones, ..u.head })
    }

    pub fn place_of(&self, who: u32) -> [f32; 2] {
        self.places.iter().find(|(w, _)| *w == who).map_or(self.scroll, |(_, at)| *at)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub at: Rect,
    // Nothing is drawn outside this.
    pub clip: Rect,
    pub fade: f32,
    // Counted from the screen rather than the page, so it stays when the page scrolls.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sticky: Option<u16>,
    // Turned or mirrored about its middle: where its own x and y axes point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
    // The box it scrolls with. Its place and clip are then counted as if nothing in there had scrolled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<u16>,
    // The film, canvas or page inside the page that it's part of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<i64>,
    pub what: What,
}

// As in CSS: a, b, c and d of a matrix.
pub type Turn = [f32; 4];

// Colours are RGBA. Corners go clockwise from the top left, sides from the top.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Box { round: [f32; 4], fill: u32 },
    Gradient { round: [f32; 4], angle: f32, from: (u32, f32), to: (u32, f32) },
    Border { round: [f32; 4], wide: [f32; 4], color: [u32; 4] },
    Shadow { round: [f32; 4], color: u32, x: f32, y: f32, blur: f32, spread: f32 },
    Text(Text),
    Picture { round: [f32; 4], picture: String, fit: Fit },
    // A picture used as a stencil for a colour.
    Stencil { picture: String, color: u32, fit: Fit },
    // Named when the site handed its film over. Anything else that moves has no name.
    Video(Option<String>),
    // What a page draws by itself. No picture when the site doesn't let it be read. Busy when it never stands still.
    Canvas { id: String, picture: Option<String>, busy: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub text: String,
    pub family: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub color: u32,
    pub under: Option<u32>,
    // Ends in "…" where it's cut off.
    pub cut: bool,
    // Its box is only room for it, not how wide the words are.
    pub loose: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Length {
    Auto,
    Px(f32),
    Part(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fit {
    Stretch,
    Cover,
    Contain,
    Tile { size: [Length; 2], place: [Length; 2], repeat: bool },
}

impl Fit {
    // Where a picture of this size goes in its box, before it's repeated.
    pub fn lay(self, at: Rect, (w, h): (f32, f32)) -> Rect {
        let [x, y, bw, bh] = at;
        let (w, h) = (w.max(1.0), h.max(1.0));
        let middle = |w: f32, h: f32| [x + (bw - w) / 2.0, y + (bh - h) / 2.0, w, h];
        match self {
            Fit::Stretch => at,
            Fit::Cover | Fit::Contain => {
                let (a, b) = (bw / w, bh / h);
                let by = if self == Fit::Cover { a.max(b) } else { a.min(b) };
                middle(w * by, h * by)
            }
            Fit::Tile { size, place, .. } => {
                let long = |l: Length, of: f32| match l { Length::Auto => None, Length::Px(v) => Some(v), Length::Part(p) => Some(of * p) };
                let (tw, th) = match (long(size[0], bw), long(size[1], bh)) {
                    (Some(a), Some(b)) => (a, b),
                    (Some(a), None) => (a, h * a / w),
                    (None, Some(b)) => (w * b / h, b),
                    (None, None) => (w, h),
                };
                let from = |l: Length, room: f32| match l { Length::Px(v) => v, Length::Part(p) => room * p, Length::Auto => 0.0 };
                [x + from(place[0], bw - tw), y + from(place[1], bh - th), tw, th]
            }
        }
    }
}

// A picture written into the page itself, after its "data:".
pub fn written_out(data: &str) -> Option<Vec<u8>> {
    let (head, body) = data.split_once(',')?;
    let mut out = vec![];
    let mut b = body.bytes();
    while let Some(c) = b.next() {
        let hex = |c: Option<u8>| char::from(c?).to_digit(16);
        out.push(if c == b'%' { (hex(b.next())? << 4 | hex(b.next())?) as u8 } else { c });
    }
    if head.ends_with(";base64") { base64::Engine::decode(&base64::engine::general_purpose::STANDARD, out).ok() } else { Some(out) }
}

// The next page, told from the one before it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Step {
    // This many of the old things, from here on.
    Keep(u32, u32),
    New(Vec<Item>),
}

pub fn changes(old: &[Item], new: &[Item]) -> Vec<Step> {
    let key = |i: &Item| serde_json::to_string(i).unwrap_or_default();
    let mut places: HashMap<String, Vec<u32>> = HashMap::new();
    for (i, item) in old.iter().enumerate() {
        places.entry(key(item)).or_default().push(i as u32);
    }
    let mut steps: Vec<Step> = vec![];
    let mut next = 0;
    for item in new {
        let found = places.get(&key(item)).map(|at| at.iter().copied().find(|i| *i >= next).unwrap_or(at[0]));
        match (found, steps.last_mut()) {
            (Some(i), Some(Step::Keep(from, n))) if *from + *n == i => *n += 1,
            (Some(i), _) => steps.push(Step::Keep(i, 1)),
            (None, Some(Step::New(items))) => items.push(item.clone()),
            (None, _) => steps.push(Step::New(vec![item.clone()])),
        }
        next = found.map_or(next, |i| i + 1);
    }
    steps
}

// None when the steps don't fit the page, which means one was missed.
pub fn follow(old: &[Item], steps: &[Step]) -> Option<Vec<Item>> {
    let mut out = vec![];
    for step in steps {
        match step {
            Step::Keep(from, n) => out.extend_from_slice(old.get(*from as usize..from.checked_add(*n)? as usize)?),
            Step::New(items) => out.extend_from_slice(items),
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u32) -> Item {
        Item { at: [n as f32, 0.0, 1.0, 1.0], clip: [0.0, 0.0, 9.0, 9.0], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Box { round: [0.0; 4], fill: n } }
    }

    #[test]
    fn the_video_is_only_needed_for_what_cannot_be_drawn_and_is_near() {
        let page = |y: f32, what: What| Page { view: [100.0, 100.0], items: vec![Item { at: [0.0, y, 50.0, 50.0], clip: [0.0; 4], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what }], ..Default::default() };
        let canvas = |picture: Option<&str>, busy: bool| What::Canvas { id: "c".into(), picture: picture.map(String::from), busy };
        let needs = |p: Page| p.needs_video([0.0, 0.0]);
        assert_eq!([needs(page(0.0, canvas(Some("p"), false))), needs(page(0.0, canvas(Some("p"), true))), needs(page(0.0, canvas(None, false))), needs(page(0.0, What::Box { round: [0.0; 4], fill: 1 }))], [false, true, true, false]);
        assert_eq!([needs(page(150.0, What::Video(None))), needs(page(250.0, What::Video(None))), page(250.0, What::Video(None)).needs_video([0.0, 60.0])], [true, false, true], "a window ahead");
        let mut film = page(0.0, What::Video(Some("f".into())));
        assert!(film.needs_video([0.0; 2]), "until its data is here");
        film.films = vec![Film { id: "f".into(), ..Default::default() }];
        assert!(!film.needs_video([0.0; 2]));
    }

    #[test]
    fn somebody_points_at_the_topmost_thing_where_they_are() {
        let t = |at: Rect, fixed: bool, kind: Point| Touch { at, fixed, kind, of: 0, inner: None, sticky: None };
        let p = Page { view: [100.0, 100.0], places: vec![(1, [0.0, 0.0]), (2, [0.0, 500.0])], touch: Some(vec![t([0.0, 0.0, 50.0, 50.0], false, Point::Press), t([0.0, 500.0, 50.0, 50.0], false, Point::Write), t([40.0, 40.0, 20.0, 20.0], true, Point::Nothing)]), ..Default::default() };
        assert_eq!([p.pointed(1, (0.1, 0.1), |s| s.by), p.pointed(2, (0.1, 0.1), |s| s.by), p.pointed(1, (0.45, 0.45), |s| s.by), p.pointed(1, (0.9, 0.1), |s| s.by)], [Point::Press, Point::Write, Point::Nothing, Point::Nothing]);
        let next = p.next(Update { head: Page { touch: None, ..p.head() }, steps: vec![] }).unwrap();
        assert_eq!(next.touch, p.touch, "left out when it's as before");
    }

    #[test]
    fn a_card_reacts_around_its_link_but_not_under_a_menu() {
        let t = |at: Rect, kind: Point, of: i64| Touch { at, fixed: false, kind, of, inner: None, sticky: None };
        let mut p = Page { view: [100.0, 100.0], touch: Some(vec![t([10.0, 10.0, 20.0, 20.0], Point::Press, 2)]), zones: Some(vec![t([0.0, 0.0, 50.0, 50.0], Point::Nothing, 1)]), ..Default::default() };
        let on = |p: &Page, at: (f32, f32)| p.lit_by([0.0; 2], at, |s| s.by);
        assert_eq!([on(&p, (0.15, 0.15)), on(&p, (0.45, 0.45)), on(&p, (0.9, 0.9))], [vec![2, 1], vec![1], vec![]]);
        p.touch.as_mut().unwrap().push(Touch { fixed: true, ..t([0.0, 0.0, 100.0, 100.0], Point::Press, 3) });
        assert_eq!(on(&p, (0.45, 0.45)), [3]);
    }

    #[test]
    fn a_button_is_found_by_how_it_rests() {
        let change = Change { rest: item(1), over: Item { at: item(1).at, ..item(2) }, down: Item { at: item(1).at, ..item(3) }, ms: [0; 2], near: None };
        let on = |shown: &Item| Page { items: vec![item(9), shown.clone()], reacts: Some(vec![React { of: 5, parts: vec![change.clone()] }]), ..Default::default() }.changing().keys().copied().collect::<Vec<_>>();
        assert_eq!(on(&change.rest), [1]);
        assert!(on(&change.over).is_empty(), "it looks like that without anybody on it");
    }

    #[test]
    fn a_hover_sends_only_what_changed() {
        let old: Vec<Item> = (0..300).map(item).collect();
        let mut new = old.clone();
        new[40] = item(1000);
        new.insert(200, item(1001));
        new.remove(10);
        let steps = changes(&old, &new);
        assert_eq!(steps.iter().map(|s| match s { Step::New(i) => i.len(), _ => 0 }).sum::<usize>(), 2);
        assert_eq!(follow(&old, &steps), Some(new));
        assert_eq!(changes(&old, &old), [Step::Keep(0, 300)]);
        assert_eq!(follow(&old[..5], &steps), None, "a page that was missed");
    }

    #[test]
    fn the_same_thing_twice_comes_back_in_place() {
        let old = vec![item(1), item(2), item(1), item(3)];
        for new in [vec![item(1), item(1), item(3)], vec![item(3), item(1), item(2)], vec![]] {
            assert_eq!(follow(&old, &changes(&old, &new)), Some(new));
        }
    }

    #[test]
    fn a_font_can_be_asked_for_at_one_weight() {
        let name = "ab".repeat(32);
        let (bold, odd) = (format!("{name}-700"), format!("{name}-7000"));
        assert_eq!((file_name(&name), file_name(&bold), file_name(&odd), file_name("../x")), (Some((&*name, (0, 0))), Some((&*name, (700, 0))), None, None));
        let all = ["-700w90", "-w90", "-700w", "-", "-w"].map(|c| file_name(&format!("{name}{c}")).map(|f| f.1));
        assert_eq!(all, [Some((700, 90)), Some((0, 90)), None, None, None]);
        assert_ne!(font_name(&name), font_name(&bold));
    }

    #[test]
    fn a_sticky_header_follows_until_its_box_ends() {
        // Seen while Chromium is at the top: it's at 100, stops 10 from the top, and its box ends at 500.
        let s = Sticky { at: 100.0, top: 10.0, first: 100.0, last: 500.0, inner: None };
        assert_eq!([0.0, 90.0, 200.0, 900.0].map(|at| s.shift(at)), [0.0, 0.0, 110.0, 400.0]);
    }

    #[test]
    fn a_film_goes_on_between_the_servers_words() {
        let c = Clock { at: 10.0, rate: 2.0, when: u32::MAX - 499_999 };
        assert!((c.now(500_000) - 12.0).abs() < 1e-6, "also when the clock starts over");
        assert_eq!(Clock { rate: 0.0, ..c }.now(9), 10.0);
    }

    #[test]
    fn pictures_are_placed_as_a_browser_does() {
        let at = [10.0, 10.0, 100.0, 50.0];
        assert_eq!(Fit::Cover.lay(at, (50.0, 50.0)), [10.0, -15.0, 100.0, 100.0]);
        assert_eq!(Fit::Contain.lay(at, (50.0, 50.0)), [35.0, 10.0, 50.0, 50.0]);
        let tile = |size, place| Fit::Tile { size, place, repeat: false };
        assert_eq!(tile([Length::Auto; 2], [Length::Part(1.0), Length::Px(-5.0)]).lay(at, (20.0, 10.0)), [90.0, 5.0, 20.0, 10.0]);
        assert_eq!(tile([Length::Px(40.0), Length::Auto], [Length::Part(0.5); 2]).lay(at, (20.0, 10.0)), [40.0, 25.0, 40.0, 20.0]);
    }
}
