use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use gryt_core::page_list::{Field, Fit, Item, Length, Page, Point, Rect, SELECTED, Scroller, Sticky, Text, Touch, Turn, What, cross};
use serde_json::{Value, json};

// What Chromium is asked to tell about each box. `look` finds them by place, so the order is part of the format.
const STYLES: [&str; 68] = [
    "-webkit-text-security", "appearance", "accent-color",
    "visibility", "opacity", "color", "background-color", "background-image", "background-size", "background-position", "background-repeat",
    "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
    "border-top-color", "border-right-color", "border-bottom-color", "border-left-color",
    "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
    "border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius",
    "box-shadow", "font-family", "font-size", "font-weight", "font-style", "text-decoration-line", "text-decoration-color",
    "overflow-x", "overflow-y", "position", "mask-image", "mask-size", "mask-position", "object-fit",
    "padding-top", "padding-right", "padding-bottom", "padding-left", "clip-path", "text-overflow", "clip",
    "outline-width", "outline-style", "outline-color", "outline-offset", "content-visibility", "text-transform", "top", "pointer-events", "transform", "rotate", "display", "cursor",
    "width", "height", "box-sizing", "filter", "mask-composite", "font-stretch", "font-variation-settings", "transition-duration",
];

// Nobody waits longer than this for a button.
const LONGEST: f32 = 1000.0;

pub fn ask() -> Value {
    json!({ "computedStyles": STYLES.as_slice(), "includePaintOrder": true, "includeDOMRects": true })
}

// How long each element takes to change its look, in milliseconds. Those that do it at once are left out.
pub fn lasting(shot: &Value) -> HashMap<i64, u16> {
    let text = |i: &Value| i.as_i64().and_then(|i| shot["strings"].get(i as usize)).and_then(Value::as_str).unwrap_or_default();
    let at = STYLES.iter().position(|s| *s == "transition-duration").unwrap_or_default();
    let mut out = HashMap::new();
    for doc in shot["documents"].as_array().into_iter().flatten() {
        let (ids, layout) = (&doc["nodes"]["backendNodeId"], &doc["layout"]);
        for (node, style) in layout["nodeIndex"].as_array().into_iter().flatten().zip(layout["styles"].as_array().into_iter().flatten()) {
            let ms = text(&style[at]).split(',').map(|s| px(s.trim()) * 1000.0).fold(0.0, f32::max).min(LONGEST);
            if let Some(id) = ids[node.as_u64().unwrap_or(u64::MAX) as usize].as_i64().filter(|_| ms > 0.0) {
                out.insert(id, ms as u16);
            }
        }
    }
    out
}

// Whether a pointer lands on this rather than on what's behind it.
pub fn touchable(shot: &Value, layout: usize) -> bool {
    let of = |name: &str| STYLES.iter().position(|s| *s == name).and_then(|at| shot["strings"][shot["documents"][0]["layout"]["styles"][layout][at].as_u64()? as usize].as_str()).unwrap_or_default();
    of("pointer-events") != "none" && of("visibility") != "hidden"
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().into_iter().flatten().map(|n| n.as_f64().unwrap_or(-1.0)).collect()
}

fn px(s: &str) -> f32 {
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-').unwrap_or(s.len());
    s[..end].parse().unwrap_or(0.0)
}

// None for a colour nobody can see.
pub fn color(s: &str) -> Option<u32> {
    let (kind, rest) = s.split_once('(')?;
    let number = |p: &str| if p == "none" { Some(0.0) } else { p.strip_suffix('%').map_or_else(|| p.parse().ok(), |n| n.parse::<f32>().ok().map(|n| n / 100.0)) };
    // A colour space's name isn't a number, so it's left out here.
    let parts: Vec<f32> = rest.split(')').next()?.split([' ', ',', '/']).filter(|p| !p.is_empty()).filter_map(number).collect();
    let v: [f32; 3] = parts.get(..3)?.try_into().ok()?;
    let rgb = match kind.trim() {
        "rgb" | "rgba" => v.map(|v| v / 255.0),
        "color" => v,
        "oklab" => oklab(v),
        "oklch" => oklab([v[0], v[1] * v[2].to_radians().cos(), v[1] * v[2].to_radians().sin()]),
        _ => return None,
    };
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u32;
    let a = byte(parts.get(3).copied().unwrap_or(1.0));
    (a > 0).then_some(byte(rgb[0]) << 24 | byte(rgb[1]) << 16 | byte(rgb[2]) << 8 | a)
}

// The numbers are the ones in CSS Color 4.
fn oklab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let [l, m, s] = [l + 0.396_337_78 * a + 0.215_803_76 * b, l - 0.105_561_346 * a - 0.063_854_17 * b, l - 0.089_484_18 * a - 1.291_485_5 * b].map(|v| v * v * v);
    let line = [4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s, -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s, -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s];
    line.map(|v| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}

// Splits at commas that aren't inside brackets or quotes.
fn list(s: &str) -> Vec<&str> {
    let (mut out, mut deep, mut from, mut quoted, mut escaped) = (vec![], 0, 0, false, false);
    for (i, c) in s.char_indices() {
        match c {
            _ if escaped => {}
            '"' => quoted = !quoted,
            '(' if !quoted => deep += 1,
            ')' if !quoted => deep -= 1,
            ',' if deep == 0 && !quoted => {
                out.push(s[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
        escaped = c == '\\' && !escaped;
    }
    out.push(s[from..].trim());
    out
}

// An address can have quotes in it, with a backslash before each.
fn link(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = s.split_once("url(\"")?.1.chars();
    loop {
        match rest.next()? {
            '\\' => out.push(rest.next()?),
            '"' => return Some(out),
            c => out.push(c),
        }
    }
}

fn length(s: &str) -> Length {
    match s {
        "auto" | "" => Length::Auto,
        s if s.ends_with('%') => Length::Part(px(s) / 100.0),
        s => Length::Px(px(s)),
    }
}

fn fit(size: &str, place: &str, repeat: bool) -> Fit {
    let first = |s: &str| list(s).first().map(|s| s.to_string()).unwrap_or_default();
    match first(size).as_str() {
        "cover" => Fit::Cover,
        "contain" => Fit::Contain,
        size => {
            let two = |s: &str| { let mut w = s.split(' ').map(length); [w.next().unwrap_or(Length::Auto), w.next().unwrap_or(Length::Auto)] };
            Fit::Tile { size: two(size), place: two(&first(place)), repeat }
        }
    }
}

type Stop = (u32, f32);

// Angles that aren't along a side keep their first and last colour only.
fn gradient(s: &str, [_, _, w, h]: Rect) -> Option<(f32, Vec<Stop>)> {
    let inside = s.strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let mut parts = list(inside);
    let angle = match *parts.first()? {
        a if a.ends_with("deg") => Some(px(a).rem_euclid(360.0)),
        a if a.starts_with("to ") => Some(match a { "to top" => 0.0, "to right" => 90.0, "to left" => 270.0, "to top right" => 45.0, "to bottom right" => 135.0, "to bottom left" => 225.0, "to top left" => 315.0, _ => 180.0 }),
        _ => None,
    };
    if angle.is_some() {
        parts.remove(0);
    }
    let angle = angle.unwrap_or(180.0);
    let long = if angle % 180.0 == 0.0 { h } else { w };
    let last = parts.len().checked_sub(1).filter(|n| *n > 0)?;
    let read = |(i, p): (usize, &&str)| {
        let after = p.split_once(')').map_or("", |(_, at)| at.trim());
        (color(p), if after.is_empty() { i as f32 / last as f32 } else { along(after, long) / long.max(1.0) })
    };
    let stops: Vec<(Option<u32>, f32)> = parts.iter().enumerate().map(read).collect();
    // A see-through stop takes its neighbour's colour, so it doesn't turn grey on the way.
    let near = |i: usize| stops[..i].iter().rev().chain(&stops[i..]).find_map(|s| s.0).map(|c| c & !0xff);
    let stops: Vec<Stop> = (0..stops.len()).map(|i| Some((stops[i].0.or_else(|| near(i))?, stops[i].1))).collect::<Option<_>>()?;
    Some((angle, stops))
}

// "20px", "50%" or "calc(100% - 32px)", as pixels.
fn along(s: &str, of: f32) -> f32 {
    let s = s.trim_start_matches("calc(").trim_end_matches(')');
    let one = |s: &str| if s.trim_end().ends_with('%') { px(s) * of / 100.0 } else { px(s) };
    match (s.split_once(" - "), s.split_once(" + ")) {
        (Some((a, b)), _) => one(a) - one(b),
        (_, Some((a, b))) => one(a) + one(b),
        _ => one(s),
    }
}

// One piece for each pair of colours, as the apps draw two at a time. Each is the whole box, seen through its own strip.
fn pieces([x, y, w, h]: Rect, angle: f32, stops: &[Stop]) -> Vec<(Rect, Stop, Stop)> {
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

// Changes when a drawing in the page does, like play turning into pause. What's in an element comes right after it.
fn shape(d: &Doc, svg: usize) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    let nodes = &d.doc["nodes"];
    for n in (svg..d.parent.len()).take_while(|n| *n == svg || d.parent[*n] >= svg as f64) {
        nodes["attributes"][n].as_array().into_iter().flatten().for_each(|a| d.text(a).hash(&mut h));
    }
    h.finish()
}

// The font names, and the width asked of a font that comes in several, which the page's own fonts are made in.
fn family(names: &str, stretch: &str, settings: &str) -> String {
    let asked = list(settings).iter().find_map(|s| s.trim().strip_prefix("\"wdth\"")).map(|w| px(w.trim()));
    match asked.unwrap_or_else(|| if stretch.is_empty() { 100.0 } else { px(stretch) }) {
        w if w > 0.0 && w != 100.0 => format!("{names}, {} {w}", crate::fonts::WIDTH),
        _ => names.into(),
    }
}

// Only which way it's turned: how big it became is in its place already.
fn turn(transform: &str, rotate: &str) -> Option<Turn> {
    let own = transform.strip_prefix("matrix(").and_then(|m| {
        let v: Vec<f32> = m.trim_end_matches(')').split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let (x, y) = (v.first()?.hypot(*v.get(1)?), v.get(2)?.hypot(*v.get(3)?));
        (x > 0.0 && y > 0.0).then(|| [v[0] / x, v[1] / x, v[2] / y, v[3] / y])
    });
    let by = rotate.strip_suffix("deg").and_then(|d| d.parse::<f32>().ok()).map(|d| {
        let (s, c) = d.to_radians().sin_cos();
        [c, s, -s, c]
    });
    match (by, own) {
        (Some(a), Some(b)) => Some(times(a, b)),
        (a, b) => a.or(b),
    }
}

fn times([a, b, c, d]: Turn, [e, f, g, h]: Turn) -> Turn {
    [a * e + c * f, b * e + d * f, a * g + c * h, b * g + d * h]
}

// Chromium tells the box around a turned one. This is the box itself, with the same middle.
fn unturned([x, y, w, h]: Rect, [a, b, c, d]: Turn) -> Rect {
    let [a, b, c, d] = [a, b, c, d].map(f32::abs);
    let by = a * d - b * c;
    // At 45 degrees every box looks alike from around it, so it's taken to be a square.
    let (own_w, own_h) = if by.abs() < 0.05 { (w / (a + c), w / (a + c)) } else { ((w * d - h * c) / by, (h * a - w * b) / by) };
    let (own_w, own_h) = (own_w.max(0.0), own_h.max(0.0));
    [x + (w - own_w) / 2.0, y + (h - own_h) / 2.0, own_w, own_h]
}

// The same from the size the page gave it, which is right at every angle. It can be shown bigger than that.
fn sized([x, y, w, h]: Rect, turn: Turn, own: [f32; 2]) -> Option<Rect> {
    let [a, b, c, d] = turn.map(f32::abs);
    let (wide, tall) = (a * own[0] + c * own[1], b * own[0] + d * own[1]);
    if own[0] <= 0.0 || own[1] <= 0.0 {
        return None;
    }
    let k = (w + h) / (wide + tall);
    Some([x + (w - own[0] * k) / 2.0, y + (h - own[1] * k) / 2.0, own[0] * k, own[1] * k])
}

// Something that lies right in the corner of a box that cuts it off is as round as that box is there.
fn rounded(own: [f32; 4], at: Rect, curve: Option<(Rect, [f32; 4])>) -> [f32; 4] {
    let Some((by, round)) = curve else { return own };
    let near = |a: f32, b: f32| (a - b).abs() < 1.5;
    let [left, top, right, bottom] = [near(at[0], by[0]), near(at[1], by[1]), near(at[0] + at[2], by[0] + by[2]), near(at[1] + at[3], by[1] + by[3])];
    let there = [left && top, right && top, right && bottom, left && bottom];
    [0, 1, 2, 3].map(|i| if there[i] { own[i].max(round[i]).min(at[2].min(at[3]) / 2.0) } else { own[i] })
}

// What a box hands down to everything in it.
#[derive(Clone, Copy)]
struct Around {
    clip: Rect,
    fade: f32,
    fixed: bool,
    icon: bool,
    // Text that runs out of its box ends in "…".
    cut: bool,
    sticky: Option<u16>,
    turn: Turn,
    // The nearest box around it that cuts with rounded corners.
    curve: Option<(Rect, [f32; 4])>,
    // The colour of the nearest box behind that hides what's further back.
    behind: u32,
    // The box that scrolls it, and how much of that is worth telling about.
    inner: Option<u16>,
    reach: Option<Rect>,
    // Something between it and that box holds on to whatever is placed freely.
    held: bool,
}

const STRAIGHT: Turn = [1.0, 0.0, 0.0, 1.0];

// Icons drawn in the page are named by the number Chromium gives the element, and the colour they take.
pub const ICON: &str = "icon:";
pub const CANVAS: &str = "canvas:";

struct Doc<'a> {
    strings: &'a [Value],
    doc: &'a Value,
    parent: Vec<f64>,
    names: Vec<f64>,
    kinds: Vec<f64>,
    of_node: HashMap<usize, usize>,
    bounds: Vec<Vec<f64>>,
    shift: (f32, f32),
    scroll: f32,
    // Not a page inside another one, where nothing stays put by itself.
    outer: bool,
    sticky: std::cell::RefCell<Vec<Sticky>>,
    // The part of each that's seen now, what the apps are told, and how things are around it.
    boxes: std::cell::RefCell<Vec<(Rect, Scroller, Around)>>,
}

impl<'a> Doc<'a> {
    fn text(&self, i: &Value) -> &'a str {
        i.as_i64().filter(|i| *i >= 0).and_then(|i| self.strings.get(i as usize)).and_then(Value::as_str).unwrap_or_default()
    }

    fn look(&self, layout: usize, name: &str) -> &'a str {
        STYLES.iter().position(|s| *s == name).map_or("", |at| self.text(&self.doc["layout"]["styles"][layout][at]))
    }

    fn at(&self, layout: usize) -> Rect {
        self.rect(&self.bounds[layout])
    }

    fn rect(&self, b: &[f64]) -> Rect {
        let n = |i: usize| b.get(i).copied().unwrap_or(0.0) as f32;
        [n(0) + self.shift.0, n(1) + self.shift.1, n(2), n(3)]
    }

    fn name(&self, node: usize) -> &'a str {
        self.names.get(node).map_or("", |i| self.text(&json!(*i as i64)))
    }

    // Values that only some nodes have come as two lists: which nodes, and what.
    fn rare(&self, key: &str) -> HashMap<usize, &'a Value> {
        let v = &self.doc["nodes"][key];
        let values = v["value"].as_array().map(Vec::as_slice).unwrap_or_default();
        v["index"].as_array().into_iter().flatten().zip(values).filter_map(|(n, v)| Some((n.as_u64()? as usize, v))).collect()
    }

    fn round(&self, l: usize, at: Rect) -> [f32; 4] {
        ["top-left", "top-right", "bottom-right", "bottom-left"].map(|c| {
            let r = self.look(l, &format!("border-{c}-radius"));
            (if r.ends_with('%') { at[2].min(at[3]) * px(r) / 100.0 } else { px(r) }).min(at[2].min(at[3]) / 2.0)
        })
    }

    // The same as it would be outside this box.
    fn out_of(&self, a: Around, b: u16) -> Around {
        let before = self.boxes.borrow()[usize::from(b)].2;
        Around { clip: before.clip, inner: before.inner, reach: before.reach, curve: before.curve, held: before.held, ..a }
    }

    // A box the apps can scroll by themselves: what's seen of it, and the rest. None for anything odd, which the server scrolls.
    fn scroller(&self, n: usize, l: usize, a: &Around) -> Option<(Rect, Scroller)> {
        if !self.outer || ["HTML", "BODY", "TEXTAREA"].contains(&self.name(n)) || a.turn.iter().zip(STRAIGHT).any(|(t, s)| (t - s).abs() > 0.01) {
            return None;
        }
        let rect = |k: &str| <[f64; 4]>::try_from(numbers(&self.doc["layout"][k][l])).ok().map(|r| r.map(|n| n as f32));
        let ([left, top, w, h], [x, y, all_w, all_h]) = (rect("clientRects")?, rect("scrollRects")?);
        let goes = |k: &str, room: f32| if ["auto", "scroll"].contains(&self.look(l, k)) && room > 1.0 { room } else { 0.0 };
        let most = [goes("overflow-x", all_w - w), goes("overflow-y", all_h - h)];
        let at = self.at(l);
        let view = cross(a.clip, [at[0] + left, at[1] + top, w, h]);
        if most == [0.0; 2] || x < 0.0 || y < 0.0 || view[2] < 1.0 || view[3] < 1.0 || self.boxes.borrow().len() >= MAX_BOXES {
            return None;
        }
        let border = |k: &str| px(self.look(l, &format!("border-{k}-width")));
        let gutter = [at[3] - h - border("top") - border("bottom"), at[2] - w - border("left") - border("right")].map(|g| if g > 2.0 { g } else { 0.0 });
        let id = self.doc["nodes"]["backendNodeId"][n].as_i64()?;
        Some((view, Scroller { id, at: view, fixed: a.fixed, by: [x, y], most, bars: gutter.map(|g| g > 0.0), gutter, inside: a.inner, sticky: None }))
    }

    fn around(&self, node: Option<usize>, top: Around, known: &mut HashMap<usize, Around>) -> Around {
        let Some(n) = node else { return top };
        if let Some(a) = known.get(&n) {
            return *a;
        }
        let parent = self.parent.get(n).copied().filter(|p| *p >= 0.0).map(|p| p as usize);
        let mut a = self.around(parent, top, known);
        let name = self.name(n);
        if let Some(l) = self.of_node.get(&n).copied().filter(|_| self.kinds.get(n) == Some(&1.0)) {
            let opacity = self.look(l, "opacity");
            a.fade *= if opacity.is_empty() { 1.0 } else { px(opacity) };
            if let Some(t) = turn(self.look(l, "transform"), self.look(l, "rotate")) {
                a.turn = times(a.turn, t);
            }
            a.behind = color(self.look(l, "background-color")).filter(|c| c & 0xff == 0xff).unwrap_or(a.behind);
            let position = self.look(l, "position");
            if position == "fixed" {
                (a.fixed, a.clip, a.sticky, a.curve, a.inner, a.reach) = (self.outer || a.fixed, top.clip, None, None, None, None);
            }
            let top_at = self.look(l, "top");
            // What's placed freely only scrolls with a box that holds it.
            while let Some(b) = a.inner.filter(|_| position == "absolute" && !a.held) {
                a = self.out_of(a, b);
            }
            // A heading that has stopped at the top of its box stands still while the rest goes by.
            if let Some(b) = a.inner.filter(|_| position == "sticky" && top_at.ends_with("px")) {
                let view = self.boxes.borrow()[usize::from(b)].0;
                if self.at(l)[1] <= view[1] + px(top_at) + 0.5 {
                    a = self.out_of(a, b);
                    a.clip = cross(a.clip, view);
                }
            }
            a.held |= !["static", ""].contains(&position) || !["none", ""].contains(&self.look(l, "transform"));
            if self.outer && self.look(l, "position") == "sticky" && top_at.ends_with("px") && !a.fixed && a.sticky.is_none() && a.clip == top.clip {
                let (at, home) = (self.at(l), parent.and_then(|p| self.of_node.get(&p)).map_or(top.clip, |p| self.at(*p)));
                // Once it follows along, where it came from isn't told, so that's taken to be the top of its box.
                let loose = at[1] > self.scroll + px(top_at) + 0.5;
                let mut all = self.sticky.borrow_mut();
                a.sticky = Some(all.len() as u16);
                all.push(Sticky { at: at[1], top: px(top_at), first: if loose { at[1] } else { home[1].min(at[1]) }, last: (home[1] + home[3] - at[3]).max(at[1]), inner: None });
            }
            let hidden = self.look(l, "clip-path").contains("inset(50%") || self.look(l, "clip").contains("rect(0px, 0px") || self.look(l, "clip") == "rect(1px, 1px, 1px, 1px)";
            let cut = !["visible", ""].contains(&self.look(l, "overflow-x")) || !["visible", ""].contains(&self.look(l, "overflow-y"));
            if hidden {
                a.clip = [0.0; 4];
            } else if let Some(s) = self.scroller(n, l, &a) {
                let (view, content) = (s.0, [s.0[0] - s.1.by[0], s.0[1] - s.1.by[1], s.0[2] + s.1.most[0], s.0[3] + s.1.most[1]]);
                let mut all = self.boxes.borrow_mut();
                let i = all.len() as u16;
                all.push((view, s.1, Around { held: a.held, ..a }));
                (a.clip, a.inner, a.curve, a.cut) = (content, Some(i), None, false);
                a.reach = Some([view[0] - REACH, view[1] - REACH, view[2] + 2.0 * REACH, view[3] + 2.0 * REACH]);
                a.held = !["static", ""].contains(&position);
            } else if cut && !["HTML", "BODY"].contains(&name) {
                a.clip = cross(a.clip, self.at(l));
                let round = self.round(l, self.at(l));
                if round.iter().any(|r| *r > 0.0) {
                    a.curve = Some((self.at(l), round));
                }
                a.cut = self.look(l, "text-overflow") == "ellipsis";
            }
        }
        a.icon |= name.eq_ignore_ascii_case("svg");
        known.insert(n, a);
        a
    }
}

// Another site's page inside this one. Chromium runs it on its own, so it has a snapshot of its own.
pub struct Frame {
    pub shot: Value,
    // Whom to ask for its pictures.
    pub session: String,
    pub frames: Frames,
}

// By Chromium's number for the element it's in.
pub type Frames = HashMap<i64, Frame>;

const INSIDE: &str = "in:";

// Whom a picture belongs to when it's in another site's page, and its own name.
pub fn owner(name: &str) -> (Option<&str>, &str) {
    let (mut session, mut rest) = (None, name);
    while let Some((s, r)) = rest.strip_prefix(INSIDE).and_then(|r| r.split_once(':')) {
        (session, rest) = (Some(s), r);
    }
    (session, rest)
}

// Anything wider is the page's own doing.
const MAX_BAR: f32 = 20.0;

pub fn page(snapshot: &Value, frames: &Frames) -> Page {
    page_of(snapshot, frames, Ghosts::new(), &HashSet::new()).0
}

// The same, and what each thing in it belongs to.
pub fn page_of(snapshot: &Value, frames: &Frames, ghosts: Ghosts, cards: &HashSet<i64>) -> (Page, Vec<Whose>) {
    let strings = snapshot["strings"].as_array().map(Vec::as_slice).unwrap_or_default();
    let main = &snapshot["documents"][0];
    let long = |k: &str| main[k].as_f64().unwrap_or(0.0) as f32;
    // The document's own box is as big as the window, whatever is in it.
    let window = numbers(&main["layout"]["bounds"][0]);
    let view = [2, 3].map(|i| window.get(i).copied().unwrap_or(0.0) as f32);
    let scroll = [long("scrollOffsetX"), long("scrollOffsetY")];
    // The next one is the page's outermost element, and that stops at the scrollbar.
    let bar = Some(view[0] - numbers(&main["layout"]["bounds"][1]).get(2).copied().unwrap_or(0.0) as f32).filter(|b| (1.0..=MAX_BAR).contains(b)).unwrap_or(0.0);
    let dark = snapshot["marked"]["dark"] == true;
    let mut out = Page { bar, dark, width: long("contentWidth").max(view[0]), height: long("contentHeight").max(view[1]), view, scroll, doc: main["nodes"]["backendNodeId"][0].as_i64().unwrap_or(0), url: main["documentURL"].as_u64().and_then(|i| strings.get(i as usize)).and_then(Value::as_str).unwrap_or_default().into(), ..Default::default() };
    let all = [0.0, 0.0, out.width, out.height];
    let mut aside = Aside { ghosts, cards: cards.clone(), ..Default::default() };
    document(snapshot, frames, 0, (0.0, 0.0), Around { clip: all, fade: 1.0, fixed: false, icon: false, cut: false, sticky: None, turn: STRAIGHT, curve: None, behind: 0xffffffff, inner: None, reach: None, held: false }, 0, &mut out.items, &mut aside);
    out.sticky = aside.sticky;
    out.things = aside.things;
    out.boxes = aside.boxes;
    // What the apps scroll themselves, the server doesn't.
    let local: Vec<i64> = out.boxes.iter().map(|b| b.id).collect();
    out.scrollers = scrollers(main, strings, &local);
    // Everything in a box is told as if it hadn't scrolled, so scrolling changes nothing in the list.
    let back: Vec<[f32; 2]> = totals(&out.boxes);
    let still = |r: &mut Rect, inner: Option<u16>| if let Some([x, y]) = inner.and_then(|i| back.get(usize::from(i))) { (r[0], r[1]) = (r[0] + x, r[1] + y) };
    for b in &mut out.boxes {
        still(&mut b.at, b.inside);
        if b.fixed {
            (b.at[0], b.at[1]) = (b.at[0] - scroll[0], b.at[1] - scroll[1]);
        }
    }
    for i in &mut out.items {
        still(&mut i.at, i.inner);
        still(&mut i.clip, i.inner);
    }
    out.things.iter_mut().chain(&mut aside.touch).chain(&mut aside.zones).for_each(|t| still(&mut t.at, t.inner));
    if let Some(f) = &mut aside.field {
        still(&mut f.at, f.inner);
        still(&mut f.room, f.inner);
    }
    for t in out.things.iter_mut().chain(&mut aside.touch).chain(&mut aside.zones).filter(|t| t.fixed) {
        (t.at[0], t.at[1]) = (t.at[0] - scroll[0], t.at[1] - scroll[1]);
    }
    out.touch = Some(aside.touch);
    out.zones = Some(aside.zones);
    out.field = aside.field;
    if let Some(f) = out.field.as_mut().filter(|f| f.fixed) {
        for r in [&mut f.at, &mut f.room] {
            (r[0], r[1]) = (r[0] - scroll[0], r[1] - scroll[1]);
        }
    }
    let marked = marks(&snapshot["marked"], (0.0, 0.0), all);
    for item in out.items.iter_mut().filter(|i| i.fixed) {
        if item.clip == all {
            item.clip = [scroll[0], scroll[1], view[0], view[1]];
        }
        for r in [&mut item.at, &mut item.clip] {
            (r[0], r[1]) = (r[0] - scroll[0], r[1] - scroll[1]);
        }
    }
    out.items.extend(marked);
    aside.whose.resize(out.items.len(), Whose::default());
    (out, aside.whose)
}


// What's selected, and where the text cursor stands.
fn marks(v: &Value, shift: (f32, f32), clip: Rect) -> Vec<Item> {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
    let item = |at: Rect, fill: u32| Item { at: [at[0] + shift.0, at[1] + shift.1, at[2], at[3]], clip, fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Box { round: [0.0; 4], fill } };
    let mut out: Vec<Item> = v["rows"].as_array().into_iter().flatten().map(|r| item([0, 1, 2, 3].map(|i| n(&r[i])), SELECTED)).collect();
    if let Some(c) = v["caret"].as_array() {
        out.push(item([n(&c[0]), n(&c[1]), 1.5, n(&c[2])], color(c[3].as_str().unwrap_or_default()).unwrap_or(0xff)));
    }
    out
}

// The lines the words in here take up.
fn rows_of(d: &Doc, node: usize, lines: &HashMap<usize, Vec<usize>>, bounds: &Value) -> Vec<Rect> {
    let mut out: Vec<Rect> = vec![];
    // What's inside a node comes right after it.
    let inside = (node + 1..d.parent.len()).take_while(|n| {
        let mut at = *n;
        while at > node {
            match d.parent.get(at) {
                Some(p) if *p >= 0.0 => at = *p as usize,
                _ => return false,
            }
        }
        at == node
    });
    for row in inside.filter_map(|n| lines.get(d.of_node.get(&n)?)).flatten() {
        let r = d.rect(&numbers(&bounds[*row]));
        match out.iter_mut().find(|o| (o[1] - r[1]).abs() < o[3] / 2.0) {
            Some(o) => {
                let (left, top) = (o[0].min(r[0]), o[1].min(r[1]));
                *o = [left, top, (o[0] + o[2]).max(r[0] + r[2]) - left, (o[1] + o[3]).max(r[1] + r[3]) - top];
            }
            None => out.push(r),
        }
    }
    out
}

// Boxes that scroll on their own, so the wheel over them isn't for the page.
fn scrollers(doc: &Value, strings: &[Value], not: &[i64]) -> Vec<Rect> {
    let l = &doc["layout"];
    let place = |name: &str| STYLES.iter().position(|s| *s == name).unwrap_or(0);
    let (down, tag) = (place("overflow-y"), &doc["nodes"]["nodeName"]);
    let text = |v: &Value| v.as_u64().and_then(|i| strings.get(i as usize)).and_then(Value::as_str).unwrap_or_default();
    (0..l["nodeIndex"].as_array().map_or(0, Vec::len))
        .filter(|i| ["auto", "scroll"].contains(&text(&l["styles"][i][down])) && !["HTML", "BODY"].contains(&text(&tag[l["nodeIndex"][i].as_u64().unwrap_or(0) as usize])))
        .filter(|i| !not.contains(&doc["nodes"]["backendNodeId"][l["nodeIndex"][i].as_u64().unwrap_or(0) as usize].as_i64().unwrap_or(0)))
        .filter(|i| l["scrollRects"][i][3].as_f64() > l["clientRects"][i][3].as_f64().map(|h| h + 1.0))
        .map(|i| { let b = numbers(&l["bounds"][i]); [0, 1, 2, 3].map(|n| b.get(n).copied().unwrap_or(0.0) as f32) })
        .collect()
}

const BAR: u32 = 0x7a7a7ad9;
const BAR_WIDE: f32 = 6.0;

// The scrollbars Chromium has made room for beside what's in a box, and half how thick each is.
fn bars(at: Rect, border: [f32; 4], inner: &[f64], scrolled: &[f64]) -> Vec<(Rect, f32)> {
    let (&[left, top, w, h], &[x, y, all_w, all_h]) = (inner, scrolled) else { return vec![] };
    let [left, top, w, h, x, y, all_w, all_h] = [left, top, w, h, x, y, all_w, all_h].map(|n| n as f32);
    // One on the left is before what's inside, where there's more than the border.
    let (side, room) = (left - border[3] > 1.0, [at[2] - border[1] - border[3] - w, at[3] - border[0] - border[2] - h]);
    let thumb = |view: f32, all: f32, from: f32| {
        let long = (view * view / all).max(BAR_WIDE * 2.0).min(view);
        (from.abs() / (all - view) * (view - long), long)
    };
    let mut out = vec![];
    if room[0] > 2.0 && all_h > h + 1.0 && h > 0.0 {
        let (thick, (down, long)) = (BAR_WIDE.min(room[0] - 2.0), thumb(h, all_h, y));
        let edge = if side { at[0] + border[3] } else { at[0] + border[3] + w };
        out.push(([edge + (room[0] - thick) / 2.0, at[1] + top + down, thick, long], thick / 2.0));
    }
    if room[1] > 2.0 && all_w > w + 1.0 && w > 0.0 {
        let (thick, (along, long)) = (BAR_WIDE.min(room[1] - 2.0), thumb(w, all_w, x));
        out.push(([at[0] + left + along, at[1] + top + h + (room[1] - thick) / 2.0, long, thick], thick / 2.0));
    }
    out
}

// How far everything in each box has gone, with the boxes that one is in.
fn totals(boxes: &[Scroller]) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = vec![];
    for b in boxes {
        let more = b.inside.and_then(|i| out.get(usize::from(i)).copied()).unwrap_or_default();
        out.push([b.by[0] + more[0], b.by[1] + more[1]]);
    }
    out
}

const MAX_BOXES: usize = 60;
// How far beyond its edges a box is told about, so there's something to see while it scrolls.
const REACH: f32 = 1500.0;

// What a page has besides the things to draw.
#[derive(Default)]
struct Aside {
    boxes: Vec<Scroller>,
    sticky: Vec<Sticky>,
    things: Vec<Touch>,
    touch: Vec<Touch>,
    // What the page's own styles change when it's pointed at, and where those are.
    cards: HashSet<i64>,
    zones: Vec<Touch>,
    // For each thing in the list.
    whose: Vec<Whose>,
    ghosts: Ghosts,
    field: Option<Field>,
}

// What's only seen while something is hovered, by the element it's drawn for.
pub type Ghosts = HashMap<i64, Vec<Item>>;

impl Aside {
    // What was drawn since the last time is this one's, and what it could show as well goes in behind it, see-through.
    fn done(&mut self, whose: Whose, out: &mut Vec<Item>, d: &Doc) {
        let from = self.whose.len();
        let Some(ghosts) = self.ghosts.get(&whose.node) else { return self.whose.resize(out.len(), whose) };
        // They were told as if nothing had scrolled, and everything here is still where Chromium has it.
        let gone = totals(&d.boxes.borrow().iter().map(|b| b.1).collect::<Vec<_>>());
        let ghosts: Vec<Item> = ghosts.iter().map(|g| {
            let [x, y] = g.inner.and_then(|i| gone.get(usize::from(i)).copied()).unwrap_or_default();
            let by = |r: Rect| [r[0] - x, r[1] - y, r[2], r[3]];
            Item { at: by(g.at), clip: by(g.clip), fade: 0.0, ..g.clone() }
        }).collect();
        let same = |a: &Item, b: &Item| (a.at, &a.what) == (b.at, &b.what);
        let more: Vec<Item> = ghosts.into_iter().filter(|g| !out[from..].iter().any(|i| same(i, g))).collect();
        out.splice(from..from, more);
        self.whose.resize(out.len(), whose);
    }
}

// Chromium's number for the element something is drawn for, and for the one that's pressed there. 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Whose {
    pub node: i64,
    pub host: i64,
    // The nearest other one around that.
    pub card: i64,
}

// What a press here would be on. A pointer that's only passed down from outside doesn't count.
fn host(d: &Doc, node: usize, ids: &[f64], cards: &HashSet<i64>) -> (i64, i64) {
    let up = |n: usize| d.parent.get(n).copied().filter(|p| *p >= 0.0).map(|p| p as usize);
    let hand = |n: Option<usize>| n.and_then(|n| d.of_node.get(&n)).is_some_and(|l| d.look(*l, "cursor") == "pointer");
    let own = |n: &usize| d.kinds.get(*n) == Some(&1.0) && (["A", "BUTTON", "SELECT", "SUMMARY", "INPUT", "TEXTAREA"].contains(&d.name(*n)) || hand(Some(*n)) && !hand(up(*n)) || ids.get(*n).is_some_and(|i| cards.contains(&(*i as i64))));
    let id = |n: usize| ids.get(n).map_or(0, |i| *i as i64);
    let Some(host) = std::iter::successors(Some(node), |n| up(*n)).find(&own) else { return (0, 0) };
    (id(host), std::iter::successors(up(host), |n| up(*n)).find(&own).map_or(0, id))
}

const MAX_TOUCH: usize = 3000;
// A smaller plain box in front of a link is part of how the link looks.
const COVERS: f32 = 40_000.0;

fn document(snapshot: &Value, others: &Frames, which: usize, shift: (f32, f32), top: Around, deep: usize, out: &mut Vec<Item>, aside: &mut Aside) {
    let strings = snapshot["strings"].as_array().map(Vec::as_slice).unwrap_or_default();
    let doc = &snapshot["documents"][which];
    let layout = &doc["layout"];
    let on: Vec<usize> = numbers(&layout["nodeIndex"]).into_iter().map(|n| n.max(0.0) as usize).collect();
    let mut of_node = HashMap::new();
    for (l, n) in on.iter().enumerate() {
        of_node.entry(*n).or_insert(l);
    }
    let nodes = &doc["nodes"];
    let d = Doc { strings, doc, parent: numbers(&nodes["parentIndex"]), names: numbers(&nodes["nodeName"]), kinds: numbers(&nodes["nodeType"]), of_node, bounds: layout["bounds"].as_array().into_iter().flatten().map(numbers).collect(), shift, scroll: if deep == 0 { doc["scrollOffsetY"].as_f64().unwrap_or(0.0) as f32 } else { f32::MIN }, outer: deep == 0, sticky: Default::default(), boxes: Default::default() };
    let (sources, frames, ids) = (d.rare("currentSourceURL"), d.rare("contentDocumentIndex"), numbers(&nodes["backendNodeId"]));
    let written: HashMap<&str, _> = ["inputValue", "textValue"].map(|k| (k, d.rare(k))).into();
    let marked = |k: &str| -> HashSet<usize> { nodes[k]["index"].as_array().into_iter().flatten().filter_map(|n| Some(n.as_u64()? as usize)).collect() };
    let (ticked, chosen) = (marked("inputChecked"), marked("optionSelected"));
    let attributes = |n: usize| {
        let all = nodes["attributes"][n].as_array().map(Vec::as_slice).unwrap_or_default();
        all.chunks_exact(2).map(|p| (d.text(&p[0]), d.text(&p[1])))
    };
    let boxes = &doc["textBoxes"];
    let (starts, longs) = (numbers(&boxes["start"]), numbers(&boxes["length"]));
    let mut lines: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, l) in numbers(&boxes["layoutIndex"]).into_iter().enumerate() {
        lines.entry(l.max(0.0) as usize).or_default().push(i);
    }
    let paint = numbers(&layout["paintOrders"]);
    let mut order: Vec<usize> = (0..on.len()).collect();
    order.sort_by_key(|l| paint.get(*l).copied().unwrap_or(0.0) as i64);
    let mut known = HashMap::new();
    let (mut backed, mut here) = (false, Whose::default());
    for l in order {
        let n = on[l];
        // The page's own background is behind everything, wherever its element ends. The body's is, when there's no other.
        let root = deep == 0 && (d.name(n) == "HTML" || d.name(n) == "BODY" && !backed);
        let parent = d.parent.get(n).copied().filter(|p| *p >= 0.0).map(|p| p as usize);
        let (outer, own) = (d.around(parent, top, &mut known), d.around(Some(n), top, &mut known));
        // The box it scrolls with itself, which isn't the one it opens, and not always the one its parent is in.
        let base = own.inner.and_then(|i| d.boxes.borrow().get(usize::from(i)).filter(|b| Some(b.1.id) == ids.get(n).map(|i| *i as i64)).map(|b| b.2)).unwrap_or(own);
        let outer = if base.inner == outer.inner { outer } else { Around { clip: base.clip, inner: base.inner, reach: base.reach, curve: base.curve, ..outer } };
        let inner = outer.inner.filter(|_| deep == 0);
        let near = |r: Rect| outer.reach.is_none_or(|all| { let c = cross(r, all); c[2] > 0.0 && c[3] > 0.0 });
        let look = |k: &str| d.look(l, k);
        aside.done(here, out, &d);
        let node = ids.get(n).filter(|_| deep == 0).map_or(0, |i| *i as i64);
        let (host, card) = if node == 0 { (0, 0) } else { host(&d, n, &ids, &aside.cards) };
        here = Whose { node, host, card };
        if outer.icon || own.fade <= 0.0 || look("visibility") == "hidden" || outer.clip[2] <= 0.0 || outer.clip[3] <= 0.0 {
            continue;
        }
        let (fixed, stuck) = (own.fixed, own.sticky.filter(|_| deep == 0));
        if let Some(rows) = lines.get(&l) {
            let whole: Vec<u16> = d.text(&layout["text"][l]).encode_utf16().collect();
            // A link that goes over many lines can be pressed on each, and not on what's between them.
            if let Some(t) = aside.touch.last().filter(|t| rows.len() > 1 && host != 0 && t.of == host).cloned() {
                let each: Vec<Rect> = rows.iter().map(|r| cross(d.rect(&numbers(&boxes["bounds"][*r])), outer.clip).map(f32::round)).filter(|r| r[2] > 0.0 && r[3] > 0.0).collect();
                let edge = |f: fn(f32, f32) -> f32, of: fn(&Rect) -> f32| each.iter().map(of).reduce(f).unwrap_or(0.0);
                let all = [edge(f32::min, |r| r[0]), edge(f32::min, |r| r[1]), edge(f32::max, |r| r[0] + r[2]), edge(f32::max, |r| r[1] + r[3])];
                if all.iter().zip([t.at[0], t.at[1], t.at[0] + t.at[2], t.at[1] + t.at[3]]).all(|(a, b)| (a - b).abs() < 4.0) {
                    aside.touch.pop();
                    aside.touch.extend(each.into_iter().map(|at| Touch { at, ..t.clone() }));
                }
            }
            for row in rows {
                let at = d.rect(&numbers(&boxes["bounds"][*row]));
                let from = starts.get(*row).copied().unwrap_or(0.0).max(0.0) as usize;
                let to = (from + longs.get(*row).copied().unwrap_or(0.0).max(0.0) as usize).min(whole.len());
                let text = String::from_utf16_lossy(whole.get(from..to).unwrap_or_default()).replace(|c: char| c.is_whitespace(), " ");
                let seen = cross(at, outer.clip);
                let Some(ink) = color(look("color")).filter(|_| !text.trim().is_empty() && seen[2] > 0.0 && seen[3] > 0.0 && near(at)) else { continue };
                let under = look("text-decoration-line").contains("underline").then(|| color(look("text-decoration-color")).unwrap_or(ink));
                let cut = outer.cut && at[0] + at[2] > outer.clip[0] + outer.clip[2] + 0.5;
                let words = Text { text, family: family(look("font-family"), look("font-stretch"), look("font-variation-settings")), size: px(look("font-size")), weight: look("font-weight").parse().unwrap_or(400), italic: look("font-style") == "italic", color: ink, under, cut, loose: false };
                let line = |y: f32, what| Item { at: [at[0], y, at[2], (words.size / 14.0).max(1.0)], clip: outer.clip, fade: own.fade, fixed, sticky: stuck, turn: None, inner, thing: None, what };
                let struck = look("text-decoration-line").contains("line-through").then(|| line(at[1] + at[3] * 0.55, What::Box { round: [0.0; 4], fill: color(look("text-decoration-color")).unwrap_or(ink) }));
                out.push(Item { at, clip: outer.clip, fade: own.fade, fixed, sticky: stuck, turn: None, inner, thing: None, what: What::Text(words) });
                out.extend(struck);
            }
            continue;
        }
        let at = d.at(l);
        let shadows = look("box-shadow");
        let seen = cross(at, outer.clip);
        if d.kinds.get(n) == Some(&3.0) || (seen[2] <= 0.0 || seen[3] <= 0.0 || !near(at)) && shadows == "none" && !root {
            continue;
        }
        let of = |key: &str| attributes(n).find(|(k, _)| *k == key).map_or("", |(_, v)| v);
        let kind = match (look("cursor"), d.name(n)) {
            _ if look("pointer-events") == "none" => None,
            ("pointer", _) | (_, "BUTTON" | "SELECT" | "SUMMARY") => Some(Point::Press),
            (_, "INPUT") if ["button", "submit", "reset", "checkbox", "radio", "file", "image", "color", "range"].contains(&of("type")) => Some(Point::Press),
            ("text", _) | (_, "INPUT" | "TEXTAREA") => Some(Point::Write),
            _ if of("role") == "button" => Some(Point::Press),
            _ if seen[2] * seen[3] > COVERS && color(look("background-color")).is_some_and(|c| c & 0xff == 0xff) => Some(Point::Nothing),
            _ => None,
        };
        if let Some(kind) = kind.filter(|_| aside.touch.len() < MAX_TOUCH && seen[2] > 0.0 && seen[3] > 0.0) {
            let at = seen.map(f32::round);
            // Most things in a link say they're a link too.
            if aside.touch.last().is_none_or(|t| t.kind != kind || t.fixed != fixed || t.inner != inner || cross(t.at, at) != at) {
                aside.touch.push(Touch { at, fixed, kind, of: here.host, inner, sticky: None });
            }
        }
        if aside.cards.contains(&node) && seen[2] > 0.0 && seen[3] > 0.0 {
            aside.zones.push(Touch { at: seen.map(f32::round), fixed, kind: Point::Nothing, of: node, inner, sticky: None });
        }
        let turned = own.turn.iter().zip(STRAIGHT).any(|(t, s)| (t - s).abs() > 0.01);
        let at = if turned {
            let edges = |sides: [&str; 2]| if look("box-sizing") == "border-box" { 0.0 } else { sides.iter().map(|s| px(look(&format!("padding-{s}"))) + px(look(&format!("border-{s}-width")))).sum() };
            let size = [("width", ["left", "right"]), ("height", ["top", "bottom"])].map(|(k, sides)| if look(k).ends_with("px") { px(look(k)) + edges(sides) } else { 0.0 });
            sized(at, own.turn, size).unwrap_or_else(|| unturned(at, own.turn))
        } else {
            at
        };
        let (all, out) = (if inner.is_some() { outer.clip } else { top.clip }, std::cell::RefCell::new(&mut *out));
        let within = |clip: Rect, at: Rect, what: What| out.borrow_mut().push(Item { at, clip: cross(outer.clip, clip), fade: own.fade, fixed, sticky: stuck, turn: turned.then_some(own.turn), inner, thing: None, what });
        let put = |at: Rect, what: What| within(all, at, what);
        // Chromium draws these itself, and tells only the old look they'd have without that.
        let plain = ["INPUT", "BUTTON", "TEXTAREA"].contains(&d.name(n)) && look("appearance") != "none" && ["inset", "outset"].contains(&look("border-top-style"));
        let round = rounded(if plain { [2.5; 4] } else { d.round(l, at) }, at, outer.curve);
        let fill = color(look("background-color"));
        if let Some(fill) = fill.filter(|_| root) {
            backed = true;
            put(all, What::Box { round: [0.0; 4], fill });
        }
        // Highlighted words over several lines are as wide as the words on each line.
        let rows = if look("display") == "inline" { rows_of(&d, n, &lines, &boxes["bounds"]) } else { vec![] };
        if let (Some(fill), true) = (fill, rows.len() > 1) {
            let [above, below] = ["top", "bottom"].map(|k| px(look(&format!("padding-{k}"))));
            rows.iter().for_each(|r| put([r[0], r[1] - above, r[2], r[3] + above + below], What::Box { round: [0.0; 4], fill }));
        }
        let fill = fill.filter(|_| !root && rows.len() < 2);
        // With only plain colour behind it, that colour goes back in the middle once the shadow is drawn.
        let plainly = list(shadows).iter().any(|s| s.contains(')') && !s.contains("inset")) && !out.borrow().iter().any(|i| !matches!(i.what, What::Box { .. } | What::Shadow { .. } | What::Border { .. }) && { let c = cross(cross(i.at, i.clip), at); c[2] > 0.0 && c[3] > 0.0 });
        for one in list(shadows).into_iter().filter(|s| *s != "none" && !s.contains("inset")).rev() {
            let (ink, rest) = one.split_once(')').map_or((None, one), |(c, rest)| (color(&format!("{c})")), rest));
            let v: Vec<f32> = rest.split_whitespace().map(px).collect();
            if let (Some(color), &[x, y, blur, spread]) = (ink, &v[..]) {
                let shadow = What::Shadow { round, color, x, y, blur, spread };
                let solid = fill.is_some_and(|c| c & 0xff == 0xff);
                if solid || plainly {
                    put(at, shadow);
                    continue;
                }
                // It's never seen through its own box, so it's drawn once for each side of it.
                let [far, right, bottom] = [blur * 2.0 + spread.max(0.0) + x.abs().max(y.abs()), at[0] + at[2], at[1] + at[3]];
                let wide = at[2] + 2.0 * far;
                for side in [[at[0] - far, at[1] - far, wide, far], [at[0] - far, bottom, wide, far], [at[0] - far, at[1], far, at[3]], [right, at[1], far, at[3]]] {
                    within(side, at, shadow.clone());
                }
            }
        }
        if plainly && fill.is_none_or(|c| c & 0xff != 0xff) {
            put(at, What::Box { round, fill: outer.behind });
        }
        if let Some(u) = link(look("mask-image")) {
            if let Some(color) = fill {
                put(at, What::Stencil { picture: u, color, fit: fit(look("mask-size"), look("mask-position"), false) });
            }
            continue;
        }
        let sides = ["top", "right", "bottom", "left"];
        let pad = sides.map(|k| px(look(&format!("padding-{k}"))));
        // A mask that takes the middle out leaves the padding, as a thin edge of light.
        if look("mask-composite").contains("exclude") && look("mask-image").contains("gradient") {
            if let Some((_, stops)) = gradient(look("background-image"), at) {
                let (from, to) = (stops[0].0, stops[stops.len() - 1].0);
                let side = from & !0xff | ((from & 0xff) + (to & 0xff)) / 2;
                put(at, What::Border { round, wide: pad, color: [from, side, to, side] });
            }
            continue;
        }
        let blur = look("filter").split_once("blur(").map_or(0.0, |(_, by)| px(by));
        match (fill, outer.curve) {
            (Some(fill), Some((c, round))) if blur > 0.0 && at[1] <= c[1] && at[0] <= c[0] && at[0] + at[2] >= c[0] + c[2] => {
                let along = |y: f32| ((y - c[1]) / c[3]).clamp(0.0, 1.0);
                let end = at[1] + at[3];
                put(c, What::Gradient { round, angle: 180.0, from: (fill, along(end - 2.0 * blur)), to: (fill & !0xff, along(end + 2.0 * blur)) });
            }
            (Some(color), _) if blur > 0.0 => put(at, What::Shadow { round, color, x: 0.0, y: 0.0, blur: 2.0 * blur, spread: 0.0 }),
            (Some(fill), _) => put(at, What::Box { round, fill }),
            _ => {}
        }
        // The first is on top, so they're drawn from the last.
        for one in list(look("background-image")).into_iter().rev() {
            if let Some(u) = link(one) {
                put(at, What::Picture { round, picture: u, fit: fit(look("background-size"), look("background-position"), look("background-repeat") == "repeat") });
            } else if one.starts_with("linear-gradient(") {
                let to = match fit(look("background-size"), look("background-position"), false) {
                    Fit::Tile { size, place, .. } => Fit::Tile { size: size.map(|s| if s == Length::Auto { Length::Part(1.0) } else { s }), place, repeat: false }.lay(at, (1.0, 1.0)),
                    _ => at,
                };
                let Some((angle, stops)) = gradient(one, to) else { continue };
                pieces(to, angle, &stops).into_iter().for_each(|(part, a, b)| within(cross(at, part), to, What::Gradient { round, angle, from: a, to: b }));
            }
        }
        let color_of = sides.map(|k| color(look(&format!("border-{k}-color"))));
        let wide = [0, 1, 2, 3].map(|i| if color_of[i].is_none() || ["none", "hidden", ""].contains(&look(&format!("border-{}-style", sides[i]))) { 0.0 } else { px(look(&format!("border-{}-width", sides[i]))) });
        if plain {
            put(at, What::Border { round, wide: [1.0; 4], color: [EDGE; 4] });
        } else if wide.iter().any(|w| *w > 0.0) {
            put(at, What::Border { round, wide, color: color_of.map(|c| c.unwrap_or(0)) });
        }
        let opened = own.inner.is_some_and(|i| Some(d.boxes.borrow()[usize::from(i)].1.id) == ids.get(n).map(|i| *i as i64));
        if !root && !opened {
            for (bar, half) in bars(at, wide, &numbers(&layout["clientRects"][l]), &numbers(&layout["scrollRects"][l])) {
                put(bar, What::Box { round: [half; 4], fill: BAR });
            }
        }
        let line = px(look("outline-width"));
        if let Some(c) = color(look("outline-color")).filter(|_| line > 0.0 && look("outline-style") != "none") {
            let by = line + px(look("outline-offset"));
            put([at[0] - by, at[1] - by, at[2] + 2.0 * by, at[3] + 2.0 * by], What::Border { round: round.map(|r| if r > 0.0 { r + by } else { 0.0 }), wide: [line; 4], color: [c; 4] });
        }
        let content = [at[0] + pad[3] + wide[3], at[1] + pad[0] + wide[0], at[2] - pad[1] - pad[3] - wide[1] - wide[3], at[3] - pad[0] - pad[2] - wide[0] - wide[2]];
        let first = out.borrow().len();
        match d.name(n) {
            "IMG" => {
                if let Some(u) = sources.get(&n).map(|v| d.text(v)).filter(|u| !u.is_empty()) {
                    let fit = match look("object-fit") { "cover" => Fit::Cover, "contain" | "scale-down" => Fit::Contain, _ => Fit::Stretch };
                    put(content, What::Picture { round, picture: u.into(), fit });
                }
            }
            name @ ("PROGRESS" | "METER") if look("appearance") != "none" => {
                let amount = |key: &str, or: f32| of(key).parse().unwrap_or(or);
                let low = amount("min", 0.0);
                let part = (amount("value", low) - low) / (amount("max", 1.0) - low);
                if let Some(picture) = control(name, true, part, at, look("accent-color")) {
                    put(at, What::Picture { round: [0.0; 4], picture, fit: Fit::Stretch });
                }
            }
            "SELECT" if of("multiple").is_empty() && matches!(of("size"), "" | "1") => {
                let above = |m: usize| std::iter::successors(Some(m), |m| d.parent.get(*m).filter(|p| **p >= 0.0).map(|p| *p as usize)).any(|m| m == n);
                let words = |o: usize| (o..d.parent.len()).filter(|t| d.parent[*t] as usize == o && d.kinds.get(*t) == Some(&3.0)).map(|t| d.text(&nodes["nodeValue"][t])).collect::<String>();
                let Some((ink, option)) = color(look("color")).zip(chosen.iter().copied().find(|o| above(*o))) else { continue };
                let size = px(look("font-size"));
                let text = Text { text: words(option).trim().into(), family: family(look("font-family"), look("font-stretch"), look("font-variation-settings")), size, weight: look("font-weight").parse().unwrap_or(400), italic: look("font-style") == "italic", color: ink, under: None, cut: false, loose: false };
                within(content, [content[0] + 4.0, content[1] + (content[3] - size * 1.2) / 2.0, content[2] - 4.0, size * 1.2], What::Text(text));
            }
            "VIDEO" => put(content, What::Video(attributes(n).find(|(k, _)| *k == "data-gryt-film").map(|(_, v)| v.to_string()))),
            "CANVAS" => {
                if let Some(id) = ids.get(n).map(|i| *i as i64) {
                    put(content, What::Canvas { id: format!("{CANVAS}{id}"), picture: None, busy: false });
                }
            }
            name @ ("INPUT" | "TEXTAREA") => {
                let of = |key: &str| attributes(n).find(|(k, _)| *k == key).map(|(_, v)| v);
                let kind = &*of("type").unwrap_or("text").to_ascii_lowercase();
                let dots = kind == "password" || !matches!(look("-webkit-text-security"), "" | "none");
                let typed = ["inputValue", "textValue"].iter().find_map(|k| written[*k].get(&n)).map(|v| d.text(v)).filter(|t| !t.is_empty());
                if look("appearance") != "none" {
                    let amount = |key: &str, or: f32| of(key).and_then(|v| v.parse().ok()).unwrap_or(or);
                    let (low, high) = (amount("min", 0.0), amount("max", 100.0));
                    let part = typed.and_then(|v| v.parse::<f32>().ok()).map_or(0.5, |v| (v - low) / (high - low));
                    if let Some(picture) = control(kind, ticked.contains(&n), part, at, look("accent-color")) {
                        put(at, What::Picture { round: [0.0; 4], picture, fit: Fit::Stretch });
                    }
                }
                if let ("color", Some(fill)) = (kind, typed.and_then(hex)) {
                    put([at[0] + 4.0, at[1] + 4.0, at[2] - 8.0, at[3] - 8.0], What::Box { round: [0.0; 4], fill });
                }
                let Some(ink) = color(look("color")).filter(|_| !["checkbox", "radio", "range", "file", "image", "color", "hidden"].contains(&kind)) else { continue };
                let (words, color) = match typed {
                    Some(t) if dots => ("\u{2022}".repeat(t.chars().count()), ink),
                    Some(t) => (t.to_string(), ink),
                    // The hint's own colour isn't told, so it's the text's, half see-through.
                    None => (of("placeholder").unwrap_or_default().to_string(), ink & !0xff | (ink & 0xff) / 2),
                };
                let size = px(look("font-size"));
                let line = size * 1.2;
                let told = &snapshot["marked"]["field"];
                let here = deep == 0 && told["scrolled"] == false && numbers(&told["at"]).iter().zip(at).all(|(a, b)| (*a as f32 - b).abs() < 1.0);
                if here && told["text"].is_string() {
                    // Read after the picture, so a letter can have come in between. The app lets go of its own once these match, so they have to be the picture's.
                    let written = if typed.is_some() { &*words } else { "" };
                    let n = |k: &str| told[k].as_u64().unwrap_or(0) as u32;
                    let top = if name == "INPUT" { content[1] + (content[3] - line) / 2.0 } else { content[1] };
                    let words = Text { text: written.into(), family: family(look("font-family"), look("font-stretch"), look("font-variation-settings")), size, weight: look("font-weight").parse().unwrap_or(400), italic: look("font-style") == "italic", color: ink, under: None, cut: false, loose: true };
                    aside.field = Some(Field { room: cross(outer.clip, content), at: [content[0], top, content[2], line], fixed, words, chosen: [n("from"), n("to")], ink: told["ink"].as_str().and_then(self::color).unwrap_or(ink), secret: told["secret"] == true, inner, sticky: None });
                }
                let first = if name == "INPUT" { content[1] + (content[3] - line) / 2.0 } else { content[1] };
                for (i, row) in words.lines().enumerate().filter(|(_, r)| !r.trim().is_empty()) {
                    let text = Text { text: row.into(), family: family(look("font-family"), look("font-stretch"), look("font-variation-settings")), size, weight: look("font-weight").parse().unwrap_or(400), italic: look("font-style") == "italic", color, under: None, cut: false, loose: true };
                    within(content, [content[0], first + i as f32 * line, content[2], line], What::Text(text));
                }
            }
            name if name.eq_ignore_ascii_case("svg") => {
                if let Some(id) = ids.get(n).map(|i| *i as i64) {
                    put(content, What::Picture { round: [0.0; 4], picture: format!("{ICON}{id}:{}#{:x}", look("color"), shape(&d, n)), fit: Fit::Stretch });
                }
            }
            "IFRAME" => {
                let mut framed = None;
                if let Some(inner) = frames.get(&n).and_then(|v| v.as_u64()).filter(|_| deep < 4) {
                    let inner = inner as usize;
                    let scrolled = |k: &str| snapshot["documents"][inner][k].as_f64().unwrap_or(0.0) as f32;
                    let shift = (content[0] - scrolled("scrollOffsetX"), content[1] - scrolled("scrollOffsetY"));
                    document(snapshot, others, inner, shift, Around { clip: cross(outer.clip, content), ..own }, deep + 1, &mut out.borrow_mut(), aside);
                    framed = Some(&snapshot["documents"][inner]);
                } else if let Some(f) = ids.get(n).and_then(|id| others.get(&(*id as i64))).filter(|_| deep < 4) {
                    let scrolled = |k: &str| f.shot["documents"][0][k].as_f64().unwrap_or(0.0) as f32;
                    let shift = (content[0] - scrolled("scrollOffsetX"), content[1] - scrolled("scrollOffsetY"));
                    let mut out = out.borrow_mut();
                    let first = out.len();
                    document(&f.shot, &f.frames, 0, shift, Around { clip: cross(outer.clip, content), ..own }, deep + 1, &mut out, aside);
                    for item in &mut out[first..] {
                        if let What::Picture { picture, .. } | What::Stencil { picture, .. } | What::Canvas { id: picture, .. } = &mut item.what {
                            *picture = format!("{INSIDE}{}:{picture}", f.session);
                        }
                    }
                    out.extend(marks(&f.shot["marked"], shift, cross(outer.clip, content)));
                    framed = Some(&f.shot["documents"][0]);
                }
                if let Some(f) = framed {
                    let whole = ["scrollOffsetX", "scrollOffsetY", "contentWidth", "contentHeight"].map(|k| f[k].as_f64().unwrap_or(0.0));
                    // The root element says how much of the frame is left beside the bars.
                    for (bar, half) in bars(content, [0.0; 4], &numbers(&f["layout"]["clientRects"][1]), &whole) {
                        within(content, bar, What::Box { round: [half; 4], fill: BAR });
                    }
                }
            }
            _ => {}
        }
        if let Some(of) = ids.get(n).map(|i| *i as i64).filter(|_| deep == 0 && ["VIDEO", "CANVAS", "IFRAME"].contains(&d.name(n))) {
            out.borrow_mut()[first..].iter_mut().for_each(|i| i.thing = Some(of));
            aside.things.push(Touch { at: content, fixed, kind: Point::Nothing, of, inner, sticky: None });
        }
    }
    aside.done(here, out, &d);
    if deep == 0 {
        aside.sticky = d.sticky.take();
        aside.boxes = d.boxes.take().into_iter().map(|b| b.1).collect();
    }
}

const EDGE: u32 = 0x767676ff;

fn hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#').filter(|t| t.len() == 6)?;
    Some(u32::from_str_radix(digits, 16).ok()? << 8 | 0xff)
}

// The ones Chromium draws by itself, as it draws them.
fn control(kind: &str, on: bool, part: f32, at: Rect, accent: &str) -> Option<String> {
    let ink = color(accent).map_or("#0075ff".into(), |c| format!("#{:06x}", c >> 8));
    let (w, h, part) = (at[2], at[3], if part.is_finite() { part.clamp(0.0, 1.0) } else { 0.0 });
    let mid = h / 2.0;
    let bar = |ink: &str, tall: f32, to: f32| {
        let (top, half) = (mid - tall / 2.0, tall / 2.0);
        format!(r##"<rect x=".5" y="{top}" width="{}" height="{tall}" rx="{half}" fill="#efefef" stroke="#b2b2b2"/><rect y="{top}" width="{to}" height="{tall}" rx="{half}" fill="{ink}"/>"##, w - 1.0)
    };
    let (w, h, inside) = match kind {
        "checkbox" if on => (13.0, 13.0, format!(r##"<rect width="13" height="13" rx="2" fill="{ink}"/><path d="M2.8 6.700 5.300 9.200 10.200 3.900" fill="none" stroke="#fff" stroke-width="1.900"/>"##)),
        "checkbox" => (13.0, 13.0, r##"<rect x=".5" y=".5" width="12" height="12" rx="2" fill="#fff" stroke="#767676"/>"##.into()),
        "radio" if on => (13.0, 13.0, format!(r##"<circle cx="6.5" cy="6.5" r="6" fill="#fff" stroke="{ink}"/><circle cx="6.5" cy="6.5" r="3.900" fill="{ink}"/>"##)),
        "radio" => (13.0, 13.0, r##"<circle cx="6.5" cy="6.5" r="6" fill="#fff" stroke="#767676"/>"##.into()),
        "range" => {
            let x = 8.0 + (w - 16.0).max(0.0) * part;
            (w, h, bar(&ink, 6.0, x) + &format!(r#"<circle cx="{x}" cy="{mid}" r="8" fill="{ink}"/>"#))
        }
        "PROGRESS" => (w, h, bar(&ink, h * 0.5, w * part)),
        "METER" => (w, h, bar("#107c10", h * 0.5, w * part)),
        _ => return None,
    };
    let drawing = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{inside}</svg>"#);
    Some(format!("data:image/svg+xml,{}", drawing.replace('#', "%23")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_lengths_and_lists_are_read_as_chromium_writes_them() {
        assert_eq!(color("rgb(255, 0, 16)"), Some(0xff0010ff));
        assert_eq!(color("rgba(1, 2, 3, 0.5)"), Some(0x01020380));
        assert_eq!(color("color(srgb 1 0 0 / 0.5)"), Some(0xff000080));
        assert_eq!((color("rgba(0, 0, 0, 0)"), color("none")), (None, None));
        assert_eq!(list("rgb(1, 2, 3) 0px, url(\"a,b\")"), ["rgb(1, 2, 3) 0px", "url(\"a,b\")"]);
        assert_eq!(link(r#"url("data:image/svg+xml;utf8,<svg width=\"2\" d=\"m1),2\"/>") no-repeat"#).unwrap(), r#"data:image/svg+xml;utf8,<svg width="2" d="m1),2"/>"#);
        assert_eq!(list(r#"url("a\"(,b"), none"#), [r#"url("a\"(,b")"#, "none"]);
        assert_eq!(fit("20px", "100% 50%", true), Fit::Tile { size: [Length::Px(20.0), Length::Auto], place: [Length::Part(1.0), Length::Part(0.5)], repeat: true });
        assert_eq!(color("oklch(0.25 0.065 155)"), Some(0x002a13ff));
        assert_eq!(color("oklab(1 0 0 / 0.5)"), Some(0xffffff80));
        let at = [0.0, 0.0, 10.0, 100.0];
        assert_eq!(gradient("linear-gradient(to right, rgb(9, 0, 0) 10%, rgba(0, 0, 0, 0))", at), Some((90.0, vec![(0x090000ff, 0.1), (0x09000000, 1.0)])));
        let (angle, stops) = gradient("linear-gradient(rgb(9, 0, 0) 0px, rgb(9, 0, 0) calc(100% - 50px), rgba(0, 0, 0, 0) 100%)", at).unwrap();
        assert_eq!(pieces(at, angle, &stops), [([0.0, 0.0, 10.0, 50.0], (0x090000ff, 0.0), (0x090000ff, 0.5)), ([0.0, 50.0, 10.0, 50.0], (0x090000ff, 0.5), (0x09000000, 1.0))]);
        assert_eq!(family("A, B", "100%", "\"wght\" 5, \"wdth\" 25"), "A, B, wdth 25");
        assert_eq!((family("A", "75%", "normal"), family("A", "100%", "normal")), ("A, wdth 75".to_string(), "A".to_string()));
    }

    #[test]
    fn a_turned_box_is_found_inside_the_one_around_it() {
        let close = |a: Rect, b: Rect| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1);
        let quarter = turn("matrix(0, 1, -1, 0, 0, 0)", "none").unwrap();
        assert!(close(unturned([10.0, 10.0, 20.0, 40.0], quarter), [0.0, 20.0, 40.0, 20.0]));
        let (s, c) = 15f32.to_radians().sin_cos();
        let slash = turn("", "15deg").unwrap();
        assert!(close(unturned([0.0, 0.0, c + 11.0 * s, s + 11.0 * c], slash), [(c + 11.0 * s - 1.0) / 2.0, (s + 11.0 * c - 11.0) / 2.0, 1.0, 11.0]));
        assert!(close(unturned([0.0, 0.0, 14.142, 14.142], turn("", "45deg").unwrap()), [2.07, 2.07, 10.0, 10.0]));
        assert_eq!(turn("matrix(2, 0, 0, 2, 5, 5)", "none"), Some(STRAIGHT), "only bigger");
        assert_eq!(turn("none", "none"), None);
    }

    #[test]
    fn a_turned_box_of_a_known_size_is_right_at_every_angle() {
        for degrees in [1, 20, 45, 46, 90, 133] {
            let t = turn("", &format!("{degrees}deg")).unwrap();
            let [a, b, c, d] = t.map(f32::abs);
            let around = [0.0, 0.0, 2.0 * (a * 30.0 + c * 10.0), 2.0 * (b * 30.0 + d * 10.0)];
            let got = sized(around, t, [30.0, 10.0]).unwrap();
            assert!((got[2] - 60.0).abs() < 0.01 && (got[3] - 20.0).abs() < 0.01 && (got[0] + 30.0 - around[2] / 2.0).abs() < 0.01, "{degrees}: {got:?}");
        }
        assert!(sized([0.0, 0.0, 9.0, 9.0], STRAIGHT, [0.0, 5.0]).is_none());
    }

    #[test]
    fn a_picture_takes_the_corners_of_the_card_that_cuts_it() {
        let card = Some(([10.0, 10.0, 200.0, 300.0], [16.0; 4]));
        assert_eq!(rounded([0.0; 4], [10.0, 10.0, 200.0, 120.0], card), [16.0, 16.0, 0.0, 0.0], "the picture on top of it");
        assert_eq!(rounded([4.0; 4], [10.4, 9.8, 199.6, 300.0], card), [16.0; 4]);
        assert_eq!(rounded([4.0; 4], [30.0, 30.0, 50.0, 50.0], card), [4.0; 4]);
        assert_eq!((rounded([2.0; 4], [10.0, 10.0, 200.0, 20.0], card)[0], rounded([2.0; 4], [0.0; 4], None)), (10.0, [2.0; 4]));
    }

    #[test]
    fn a_small_page_becomes_its_boxes_and_text() {
        // The page is a box that cuts off what's outside it, with a line of text half out of it.
        let strings = ["", "HTML", "DIV", "#text", "Hello owls", "rgb(255, 0, 0)", "rgb(0, 0, 0)", "hidden", "ellipsis", "16px", "1", "none"];
        let style = |set: &[(&str, usize)]| STYLES.map(|s| set.iter().find(|(k, _)| *k == s).map_or(if s == "box-shadow" { 11 } else if s == "opacity" { 10 } else { 0 }, |(_, v)| *v)).to_vec();
        let snapshot = json!({ "strings": strings, "documents": [{
            "contentWidth": 200, "contentHeight": 100,
            "nodes": { "parentIndex": [-1, 0, 1], "nodeName": [1, 2, 3], "nodeType": [1, 1, 3], "backendNodeId": [1, 2, 3] },
            "layout": { "nodeIndex": [1, 2], "bounds": [[10, 10, 50, 20], [10, 12, 90, 16]], "text": [-1, 4], "paintOrders": [1, 2],
                "styles": [style(&[("background-color", 5), ("overflow-x", 7), ("text-overflow", 8)]), style(&[("color", 6), ("font-size", 9)])] },
            "textBoxes": { "layoutIndex": [1], "bounds": [[10, 12, 90, 16]], "start": [0], "length": [10] }
        }] });
        let p = page(&snapshot, &Frames::new());
        assert_eq!(p.items.len(), 2);
        assert_eq!((p.items[0].at, &p.items[0].what), ([10.0, 10.0, 50.0, 20.0], &What::Box { round: [0.0; 4], fill: 0xff0000ff }));
        let What::Text(t) = &p.items[1].what else { panic!("{:?}", p.items[1]) };
        assert_eq!((t.text.as_str(), t.size, t.cut, p.items[1].clip), ("Hello owls", 16.0, true, [10.0, 10.0, 50.0, 20.0]));
    }

    #[test]
    fn a_link_over_two_lines_is_pressed_on_each() {
        let strings = ["", "HTML", "A", "#text", "two lines", "pointer", "rgb(0, 0, 0)", "16px", "1", "none"];
        let style = |set: &[(&str, usize)]| STYLES.map(|s| set.iter().find(|(k, _)| *k == s).map_or(if s == "box-shadow" { 9 } else if s == "opacity" { 8 } else { 0 }, |(_, v)| *v)).to_vec();
        let link = style(&[("cursor", 5), ("color", 6), ("font-size", 7)]);
        let snapshot = json!({ "strings": strings, "documents": [{
            "contentWidth": 200, "contentHeight": 100,
            "nodes": { "parentIndex": [-1, 0, 1], "nodeName": [1, 2, 3], "nodeType": [1, 1, 3], "backendNodeId": [1, 2, 3] },
            "layout": { "nodeIndex": [0, 1, 2], "bounds": [[0, 0, 200, 100], [0, 10, 200, 40], [0, 10, 200, 40]], "text": [-1, -1, 4], "paintOrders": [1, 2, 3], "styles": [style(&[]), link.clone(), link] },
            "textBoxes": { "layoutIndex": [2, 2], "bounds": [[150, 10, 50, 18], [0, 32, 40, 18]], "start": [0, 4], "length": [4, 5] }
        }] });
        let touch = page(&snapshot, &Frames::new()).touch.unwrap();
        assert_eq!(touch.iter().map(|t| (t.of, t.at)).collect::<Vec<_>>(), [(2, [150.0, 10.0, 50.0, 18.0]), (2, [0.0, 32.0, 40.0, 18.0])]);
    }

    #[test]
    fn a_box_that_scrolls_has_its_bars_where_chromium_made_room() {
        let at = [100.0, 50.0, 200.0, 120.0];
        // 1 of border around, 15 of bar to the right, and twice as much inside as fits.
        assert_eq!(bars(at, [1.0; 4], &[1.0, 1.0, 183.0, 118.0], &[0.0, 118.0, 183.0, 236.0]), [([288.5, 110.0, 6.0, 59.0], 3.0)]);
        assert_eq!(bars(at, [0.0; 4], &[0.0, 0.0, 200.0, 105.0], &[0.0, 0.0, 400.0, 105.0]), [([100.0, 159.5, 100.0, 6.0], 3.0)]);
        assert!(bars(at, [1.0; 4], &[1.0, 1.0, 198.0, 118.0], &[0.0, 0.0, 198.0, 900.0]).is_empty(), "hidden by the site");
        assert_eq!(bars(at, [0.0; 4], &[15.0, 0.0, 185.0, 120.0], &[0.0, 0.0, 185.0, 240.0])[0].0[0], 104.5, "on the left");
    }

    #[test]
    fn the_pages_own_colour_reaches_every_edge() {
        let page_of = |outer: usize, body: usize| {
            let style = |fill: usize| STYLES.map(|s| if s == "background-color" { fill } else if s == "box-shadow" { 5 } else { 0 }).to_vec();
            let shot = json!({ "strings": ["", "HTML", "BODY", "rgb(9, 9, 9)", "rgb(8, 8, 8)", "none"], "documents": [{ "contentWidth": 80, "contentHeight": 90,
                "nodes": { "backendNodeId": [1, 2, 3], "nodeType": [9, 1, 1], "nodeName": [0, 1, 2], "parentIndex": [-1, 0, 1] },
                "layout": { "nodeIndex": [0, 1, 2], "bounds": [[0, 0, 95, 90], [0, 0, 80, 0], [0, 0, 80, 40]], "styles": [[], style(outer), style(body)], "paintOrders": [0, 1, 2] } }] });
            page(&shot, &Frames::new()).items.iter().map(|i| i.at).collect::<Vec<_>>()
        };
        let whole = [0.0, 0.0, 95.0, 90.0];
        assert_eq!(page_of(3, 0), [whole], "though its element has no height");
        assert_eq!(page_of(0, 4), [whole]);
        assert_eq!(page_of(3, 4), [whole, [0.0, 0.0, 80.0, 40.0]]);
    }

    #[test]
    fn a_canvas_is_named_by_its_element_until_there_is_a_picture_of_it() {
        let snapshot = json!({ "strings": ["", "CANVAS"], "documents": [{ "contentWidth": 90, "contentHeight": 90, "nodes": { "backendNodeId": [44], "nodeType": [1], "nodeName": [1], "parentIndex": [-1] }, "layout": { "nodeIndex": [0], "bounds": [[0, 0, 50, 40]], "styles": [vec![0; STYLES.len()]], "paintOrders": [0] } }] });
        assert_eq!(page(&snapshot, &Frames::new()).items[0].what, What::Canvas { id: "canvas:44".into(), picture: None, busy: false });
    }

    #[test]
    fn a_page_from_another_site_goes_where_its_frame_is() {
        let look = || vec![0; STYLES.len()];
        let one = |tags: &[&str], boxes: Value, extra: Value| {
            let mut strings = vec![json!("")];
            strings.extend(tags.iter().map(|t| json!(t)));
            strings.extend([json!("rgb(1, 2, 3)"), json!("https://b.example/x.png")]);
            let n = tags.len();
            let styles: Vec<_> = (0..n).map(|i| { let mut l = look(); if i + 1 == n && extra == "red" { l[STYLES.iter().position(|s| *s == "background-color").unwrap()] = n + 1; } l }).collect();
            json!({ "strings": strings, "documents": [{ "contentWidth": 100, "contentHeight": 100, "nodes": { "backendNodeId": (0..n).map(|i| 10 + i).collect::<Vec<_>>(), "nodeType": vec![1; n], "nodeName": (1..=n).collect::<Vec<_>>(), "parentIndex": (0..n).map(|i| i as i64 - 1).collect::<Vec<_>>() }, "layout": { "nodeIndex": (0..n).collect::<Vec<_>>(), "bounds": boxes, "styles": styles, "paintOrders": (0..n).collect::<Vec<_>>() } }] })
        };
        let mut inner = one(&["HTML", "DIV"], json!([[0, 0, 40, 40], [5, 5, 500, 10]]), json!("red"));
        inner["marked"] = json!({ "rows": [], "caret": [7, 8, 12, "rgb(0, 0, 0)"] });
        let outer = one(&["HTML", "IFRAME"], json!([[0, 0, 100, 100], [20, 30, 40, 40]]), json!(null));
        let frames = Frames::from([(11, Frame { shot: inner, session: "S1".into(), frames: Frames::new() })]);
        assert!(page(&outer, &Frames::new()).items.is_empty());
        let marked = page(&outer, &frames);
        assert_eq!((marked.things[0].of, marked.things[0].at), (11, [20.0, 30.0, 40.0, 40.0]));
        assert!(marked.items.iter().all(|i| i.thing == Some(11)));
        let got = marked.items;
        assert_eq!((got.len(), got[0].at, got[0].clip), (2, [25.0, 35.0, 500.0, 10.0], [20.0, 30.0, 40.0, 40.0]), "{got:?}");
        assert_eq!((got[1].at, got[1].clip), ([27.0, 38.0, 1.5, 12.0], got[0].clip), "the text cursor in it");
        assert_eq!((owner("in:S1:in:S2:icon:5:"), owner("https://a.example/in:x")), ((Some("S2"), "icon:5:"), (None, "https://a.example/in:x")));
    }

    #[test]
    fn a_box_that_scrolls_is_told_as_if_it_had_not() {
        let strings = ["", "HTML", "DIV", "rgb(1, 2, 3)", "auto", "sticky", "0px"];
        let look = |s: &[(&str, usize)]| {
            let mut l = vec![0; STYLES.len()];
            s.iter().for_each(|(k, v)| l[STYLES.iter().position(|s| s == k).unwrap()] = *v);
            l
        };
        // A box of 100 with 1000 in it, a heading that stays, and something at 50 and at 900 in there.
        let shot = |by: i64| json!({ "strings": strings, "documents": [{ "contentWidth": 300, "contentHeight": 300,
            "nodes": { "backendNodeId": [1, 2, 3, 4, 5], "nodeType": [1, 1, 1, 1, 1], "nodeName": [1, 2, 2, 2, 2], "parentIndex": [-1, 0, 1, 1, 1] },
            "layout": { "nodeIndex": [0, 1, 2, 3, 4], "bounds": [[0, 0, 300, 300], [10, 10, 100, 100], [10, 10, 100, 9], [10, 60 - by, 50, 20], [10, 910 - by, 50, 20]],
                "clientRects": [[], [0, 0, 100, 100], [], [], []], "scrollRects": [[], [0, by, 100, 1000], [], [], []], "paintOrders": [0, 1, 2, 3, 4],
                "styles": [look(&[]), look(&[("overflow-y", 4)]), look(&[("background-color", 3), ("position", 5), ("top", 6)]), look(&[("background-color", 3)]), look(&[("background-color", 3)])] } }] });
        let (top, down) = (page(&shot(0), &Frames::new()), page(&shot(300), &Frames::new()));
        assert_eq!((top.boxes.len(), top.boxes[0].at, top.boxes[0].most, down.boxes[0].by), (1, [10.0, 10.0, 100.0, 100.0], [0.0, 900.0], [0.0, 300.0]));
        assert!(top.scrollers.is_empty(), "the server leaves it alone");
        assert_eq!(top.items, down.items);
        let all: Vec<_> = down.items.iter().map(|i| (i.at[1], i.inner)).collect();
        assert_eq!(all, [(10.0, None), (60.0, Some(0)), (910.0, Some(0))]);
        let seen = |p: &Page, n: usize| { let i = &p.items[n]; p.laid(i.at, cross(i.at, i.clip), [i.inner, i.sticky], p.scroll[1], |b| b.by) };
        assert_eq!(seen(&top, 1), ([10.0, 60.0, 50.0, 20.0], [10.0, 60.0, 50.0, 20.0]));
        assert_eq!((seen(&down, 1).1[3], seen(&down, 2).0[1]), (0.0, 610.0), "scrolled out, and further down");
    }

    #[test]
    fn what_is_typed_in_a_password_field_is_dots() {
        let drawn = |kind: &str, dots: &str| {
            let mut look = vec![0; STYLES.len()];
            for (name, at) in [("color", 4), ("font-size", 5), ("-webkit-text-security", 6)] {
                look[STYLES.iter().position(|s| *s == name).unwrap()] = at;
            }
            let shot = json!({ "strings": ["", "INPUT", "type", kind, "rgb(1, 2, 3)", "10px", dots, "owls"], "documents": [{ "contentWidth": 90, "contentHeight": 90,
                "nodes": { "backendNodeId": [44], "nodeType": [1], "nodeName": [1], "parentIndex": [-1], "attributes": [[2, 3]], "inputValue": { "index": [0], "value": [7] } },
                "layout": { "nodeIndex": [0], "bounds": [[5, 5, 80, 20]], "styles": [look], "paintOrders": [1] } }] });
            page(&shot, &Frames::new()).items.into_iter().find_map(|i| match i.what { What::Text(t) => Some(t.text.to_string()), _ => None }).unwrap()
        };
        let dots = "\u{2022}".repeat(4);
        assert_eq!([drawn("text", "none"), drawn("password", "none"), drawn("Password", "none"), drawn("text", "disc")], ["owls".to_string(), dots.clone(), dots.clone(), dots]);
    }

    #[test]
    fn a_field_says_what_the_picture_shows() {
        let told = |picture: Value| {
            let mut look = vec![0; STYLES.len()];
            for (name, at) in [("color", 3), ("font-size", 4)] {
                look[STYLES.iter().position(|s| *s == name).unwrap()] = at;
            }
            let shot = json!({ "strings": ["", "INPUT", "ow", "rgb(1, 2, 3)", "10px", "placeholder", "Search"], "documents": [{ "contentWidth": 90, "contentHeight": 90,
                "nodes": { "backendNodeId": [44], "nodeType": [1], "nodeName": [1], "parentIndex": [-1], "attributes": [[5, 6]], "inputValue": picture },
                "layout": { "nodeIndex": [0], "bounds": [[5, 5, 80, 20]], "styles": [look], "paintOrders": [1] } }],
                "marked": { "rows": [], "caret": null, "field": { "at": [5, 5, 80, 20], "text": "owl", "from": 3, "to": 3, "ink": "", "secret": false, "scrolled": false } } });
            page(&shot, &Frames::new()).field.unwrap().words.text.to_string()
        };
        assert_eq!([told(json!({ "index": [0], "value": [2] })), told(json!({ "index": [], "value": [] }))], ["ow", ""]);
    }

    #[test]
    fn controls_are_drawn_as_they_stand() {
        let at = [0.0, 0.0, 116.0, 16.0];
        let of = |kind: &str, on: bool, part: f32| control(kind, on, part, at, "auto").unwrap();
        assert!(of("checkbox", true, 0.0).contains("%230075ff") && !of("checkbox", false, 0.0).contains("%230075ff"));
        assert!(of("range", false, 0.7).contains(r#"cx="78""#), "{}", of("range", false, 0.7));
        assert!(of("range", false, f32::NAN).contains(r#"cx="8""#));
        assert!(control("radio", true, 0.0, at, "rgb(0, 170, 119)").unwrap().contains("%2300aa77"));
        assert_eq!((control("text", true, 0.0, at, "auto"), hex("#e11d48"), hex("red")), (None, Some(0xe11d48ff), None));
    }
}
