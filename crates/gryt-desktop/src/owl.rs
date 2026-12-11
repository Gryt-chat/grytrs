use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{px, Bounds, Pixels, Window};
use gryt_core::guide_owl::{self as go, Mood, Pose};
use gryt_core::tour::{self as tr, Home, Rect};
use serde_json::Value;

const VIEWBOX: f32 = go::VIEWBOX as f32;
const CENTRE: f32 = 634.5;
const CLIP_R: f32 = 604.0;
const CURVE_STEPS: usize = 10;
const CLIP_SIDES: usize = 96;

type Poly = Vec<(f32, f32)>;

#[derive(Clone, Copy)]
enum Ease {
    InOut,
    Out,
    In,
    Spring,
}

fn ease(e: Ease, t: f32) -> f32 {
    match e {
        Ease::InOut if t < 0.5 => 4.0 * t * t * t,
        Ease::InOut => 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0,
        Ease::Out => 1.0 - (1.0 - t).powi(4),
        Ease::In => t * t * t,
        Ease::Spring if t >= 1.0 => 1.0,
        Ease::Spring => 1.0 - (-6.5 * t).exp() * (8.5 * t).cos(),
    }
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: i64,
    dur: i64,
    e: Ease,
}

#[derive(Default)]
struct Tweens {
    values: HashMap<&'static str, f32>,
    running: HashMap<&'static str, Tween>,
}

impl Tweens {
    fn get(&mut self, key: &'static str, now: i64) -> f32 {
        let Some(tw) = self.running.get(key).copied() else { return self.values.get(key).copied().unwrap_or(0.0) };
        let p = ((now - tw.start) as f32 / tw.dur as f32).clamp(0.0, 1.0);
        if p >= 1.0 {
            self.values.insert(key, tw.to);
            self.running.remove(key);
        }
        tw.from + (tw.to - tw.from) * ease(tw.e, p)
    }

    fn to(&mut self, key: &'static str, v: f32, dur: i64, e: Ease, still: bool, now: i64) {
        if still {
            self.running.remove(key);
            self.values.insert(key, v);
            return;
        }
        let from = self.get(key, now);
        self.running.insert(key, Tween { from, to: v, start: now, dur, e });
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub id: String,
    pub title: String,
    pub body: Option<String>,
}

pub struct Props {
    pub target: Option<Rect>,
    pub line: Option<Line>,
    pub mood: Mood,
    pub waving: bool,
    pub point: bool,
    pub focusing: bool,
    pub gone: bool,
    pub hiding: bool,
}

#[derive(Clone, Copy)]
enum Event {
    Peek,
    Sit,
    Face(Mood),
    Tuck,
}

struct Wander {
    looks: [(f32, f32); 3],
    from: i64,
    until: i64,
    next: i64,
}

struct Owl {
    pos: (f32, f32),
    vel: (f32, f32),
    look: (f32, f32),
    lean: f32,
    last: i64,
    cursor: Option<(f32, f32)>,
    moved_at: i64,
    settled: f32,
    wander: Wander,
    tw: Tweens,
    home: Home,
    said: Option<Line>,
    face: Mood,
    talk_until: i64,
    last_aim: f32,
    events: Vec<(i64, Event, bool)>,
    line_id: Option<String>,
    focusing: bool,
    waving: bool,
    gone: bool,
    seed: u32,
}

impl Owl {
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10_000) as f32 / 10_000.0
    }

    fn spot(&mut self) -> (f32, f32) {
        let angle = self.random() * std::f32::consts::TAU;
        let reach = 0.5 + self.random() * 0.5;
        (angle.cos() * reach, angle.sin() * reach)
    }

    // Either it watches your cursor, or for 5-6s it looks around at things of its own, a few seconds each.
    fn next_wander(&mut self, now: i64, idle: bool) -> Wander {
        let until = now + 5000 + (self.random() * 1500.0) as i64;
        let pause = if idle { 3000.0 + self.random() * 2000.0 } else { 7000.0 + self.random() * 5000.0 };
        Wander { looks: [self.spot(), self.spot(), self.spot()], from: now, until, next: until + pause as i64 }
    }

    fn tuck(&mut self, still: bool, now: i64) {
        self.tw.to("arm", 0.0, 380, Ease::InOut, still, now);
        self.tw.to("rise", 0.0, 420, Ease::InOut, still, now);
    }

    fn said(&mut self, p: &Props, still: bool, now: i64) {
        self.events.retain(|(_, _, of_line)| !of_line);
        let Some(line) = p.line.clone() else {
            self.tw.to("pop", 0.0, 280, Ease::In, still, now);
            if !p.waving {
                self.tuck(still, now);
            }
            return;
        };
        let talking = tr::talking_ms(&line.title, line.body.as_deref());
        self.talk_until = now + talking;
        self.face = Mood::Open;
        self.events.push((now + talking, Event::Face(p.mood), true));
        if p.mood == Mood::Wink {
            self.events.push((now + talking + 700, Event::Face(Mood::Open), true));
        }
        self.tw.to("pop", 0.0, 1, Ease::Out, true, now);
        self.tw.to("pop", 1.0, 520, Ease::Spring, still, now);
        if p.point || p.waving {
            self.tw.to("rise", 1.0, 450, Ease::Out, still, now);
            self.tw.to("arm", 1.0, 520, Ease::Spring, still, now);
        } else {
            self.tuck(still, now);
        }
        if !p.waving {
            let chars = line.title.chars().count() + line.body.as_deref().map_or(0, |b| b.chars().count());
            self.events.push((now + 700 + chars as i64 * 38, Event::Tuck, true));
        }
        self.said = Some(line);
    }

    fn focus(&mut self, focusing: bool, still: bool, now: i64) {
        if focusing {
            self.tw.to("arm", 0.0, 300, Ease::InOut, still, now);
        }
        self.tw.to("rise", if focusing { 0.35 } else { 0.0 }, 500, Ease::InOut, still, now);
        self.tw.to("aura", if focusing { 1.0 } else { 0.0 }, if focusing { 500 } else { 400 }, Ease::InOut, still, now);
    }

    fn leave(&mut self, still: bool, now: i64) {
        self.tw.to("scale", 0.0, 400, Ease::In, still, now);
        self.tw.to("o", 0.0, 400, Ease::In, false, now);
        self.tw.to("pop", 0.0, 280, Ease::In, still, now);
    }

    fn new(p: &Props, size: (f32, f32), still: bool, now: i64) -> Owl {
        let mut tw = Tweens::default();
        for (k, v) in [("scale", 0.0), ("rise", -1.0), ("paws", 0.0), ("arm", 0.0), ("pop", 0.0), ("o", 0.0), ("aura", 0.0)] {
            tw.values.insert(k, v);
        }
        let mut owl = Owl {
            pos: (size.0 / 2.0, size.1 / 2.0),
            vel: (0.0, 0.0),
            look: (0.0, 0.0),
            lean: 0.0,
            last: now,
            cursor: None,
            moved_at: 0,
            settled: 1.0,
            wander: Wander { looks: [(0.0, 0.0); 3], from: 0, until: 0, next: now + 6000 },
            tw,
            home: tr::home_for(None, size.0, size.1),
            said: None,
            face: Mood::Open,
            talk_until: 0,
            last_aim: 0.0,
            events: Vec::new(),
            line_id: p.line.as_ref().map(|l| l.id.clone()),
            focusing: p.focusing,
            waving: p.waving,
            gone: p.gone,
            seed: (now as u32) | 1,
        };
        owl.wander.looks[0] = owl.spot();
        // The entrance, as in the video: the ring pops, the owl peeks over the rim, then comes up with its paws.
        owl.tw.to("o", 1.0, 300, Ease::Out, false, now);
        owl.tw.to("scale", 1.0, 700, Ease::Spring, still, now);
        owl.events.push((now + if still { 0 } else { 250 }, Event::Peek, false));
        owl.events.push((now + if still { 0 } else { 850 }, Event::Sit, false));
        // React runs these effects on mount in this order, and the last two read props that start false.
        owl.said(p, still, now);
        if p.gone {
            owl.leave(still, now);
        }
        owl.focus(p.focusing, still, now);
        if !p.waving {
            owl.tuck(still, now);
        }
        owl
    }

    fn update(&mut self, p: &Props, size: (f32, f32), cursor: (f32, f32), still: bool, now: i64) {
        if self.cursor != Some(cursor) {
            if self.cursor.is_some() {
                self.moved_at = now;
            }
            self.cursor = Some(cursor);
        }
        let id = p.line.as_ref().map(|l| l.id.clone());
        if id != self.line_id {
            self.line_id = id;
            self.said(p, still, now);
        }
        if p.gone && !self.gone {
            self.leave(still, now);
        }
        self.gone = p.gone;
        if p.focusing != self.focusing {
            self.focusing = p.focusing;
            self.focus(p.focusing, still, now);
        }
        if p.waving != self.waving {
            self.waving = p.waving;
            if !p.waving {
                self.tuck(still, now);
            }
        }
        let due: Vec<Event> = self.events.iter().filter(|(at, _, _)| *at <= now).map(|(_, e, _)| *e).collect();
        self.events.retain(|(at, _, _)| *at > now);
        for e in due {
            match e {
                Event::Peek => self.tw.to("rise", -0.55, 600, Ease::Out, still, now),
                Event::Sit => {
                    self.tw.to("rise", 0.0, 420, Ease::Spring, still, now);
                    self.tw.to("paws", 1.0, 420, Ease::Out, still, now);
                }
                Event::Face(m) => self.face = m,
                Event::Tuck => self.tuck(still, now),
            }
        }
        if let Some(t) = p.target {
            self.home = tr::home_for(Some(t), size.0, size.1);
        }
        self.step(p, still, now);
    }

    fn step(&mut self, p: &Props, still: bool, now: i64) {
        // Slow frames step the spring several times, so the flight keeps real time.
        let dt = ((now - self.last) as f32 / 1000.0).clamp(0.0, 0.25);
        self.last = now;
        let h = self.home;
        if still {
            self.pos = (h.x, h.y);
            self.vel = (0.0, 0.0);
        } else {
            // A critically damped spring that leans into its travel, with a kick from the acceleration.
            let k: f32 = 5.0;
            let c = 2.0 * k.sqrt();
            let mut left = dt;
            while left > 0.0 {
                let step = left.min(1.0 / 60.0);
                let ax = k * (h.x - self.pos.0) - c * self.vel.0;
                let ay = k * (h.y - self.pos.1) - c * self.vel.1;
                self.vel.0 += ax * step;
                self.vel.1 += ay * step;
                self.pos.0 += self.vel.0 * step;
                self.pos.1 += self.vel.1 * step;
                self.lean += ((self.vel.0 * 0.012 + ax * 0.004).clamp(-18.0, 18.0) - self.lean) * (step * 10.0).min(1.0);
                left -= 1.0 / 60.0;
            }
        }
        let mut want = (0.0, 0.0);
        if let (false, Some(c)) = (still, self.cursor) {
            want = tr::gaze(c.0 - self.pos.0, c.1 - self.pos.1);
        } else if let Some(t) = p.target {
            let (cx, cy) = t.centre();
            want = tr::gaze(cx - self.pos.0, cy - self.pos.1);
        }
        if now > self.wander.next {
            let idle = now - self.moved_at > 2000;
            self.wander = self.next_wander(now, idle);
        }
        if !still && now < self.wander.until {
            want = self.wander.looks[(((now - self.wander.from) / 2200) as usize).min(2)];
        }
        if p.waving {
            want = (0.98, -0.2);
        }
        let speed = self.vel.0.hypot(self.vel.1);
        let m = (speed / 300.0).min(1.0);
        let dir = if speed > 0.0 { (self.vel.0 / speed, self.vel.1 / speed) } else { (0.0, 0.0) };
        self.settled = if still { 1.0 } else { self.settled + ((if speed < 25.0 { 1.0 } else { 0.0 }) - self.settled) * (1.0 - (-8.0 * dt).exp()) };
        let follow = 1.0 - (-2.2 * dt).exp();
        self.look.0 += (want.0 * (1.0 - m) + dir.0 * m - self.look.0) * follow;
        self.look.1 += (want.1 * (1.0 - m) + dir.1 * m - self.look.1) * follow;
        if let Some(t) = p.target {
            let (cx, cy) = t.centre();
            self.last_aim = (cy - self.pos.1).atan2(cx - self.pos.0).to_degrees();
        }
    }
}

thread_local! {
    static OWL: RefCell<Option<Owl>> = const { RefCell::new(None) };
    static PATHS: HashMap<String, Vec<Poly>> = match go::paths() {
        Value::Object(m) => m.into_iter().map(|(k, v)| (k, flatten(v.as_array().map_or(&[][..], Vec::as_slice)))).collect(),
        _ => HashMap::new(),
    };
}

pub fn reset() {
    OWL.with_borrow_mut(|o| *o = None);
}

fn flatten(segs: &[Value]) -> Vec<Poly> {
    let n = |s: &Value, i: usize| s[i].as_f64().unwrap_or(0.0) as f32;
    let mut out = Vec::new();
    let mut cur: Poly = Vec::new();
    let mut at = (0.0, 0.0);
    for s in segs {
        match s[0].as_str() {
            Some("M") => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                at = (n(s, 1), n(s, 2));
                cur.push(at);
            }
            Some("L") => {
                at = (n(s, 1), n(s, 2));
                cur.push(at);
            }
            Some("C") => {
                let (a, b, c) = ((n(s, 1), n(s, 2)), (n(s, 3), n(s, 4)), (n(s, 5), n(s, 6)));
                for i in 1..=CURVE_STEPS {
                    let t = i as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    cur.push((w[0] * at.0 + w[1] * a.0 + w[2] * b.0 + w[3] * c.0, w[0] * at.1 + w[1] * a.1 + w[2] * b.1 + w[3] * c.1));
                }
                at = c;
            }
            Some("Q") => {
                let (a, b) = ((n(s, 1), n(s, 2)), (n(s, 3), n(s, 4)));
                for i in 1..=CURVE_STEPS {
                    let t = i as f32 / CURVE_STEPS as f32;
                    let u = 1.0 - t;
                    cur.push((u * u * at.0 + 2.0 * u * t * a.0 + t * t * b.0, u * u * at.1 + 2.0 * u * t * a.1 + t * t * b.1));
                }
                at = b;
            }
            Some("Z") if cur.len() > 1 => out.push(std::mem::take(&mut cur)),
            _ => {}
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

// Sutherland-Hodgman against the ring's inside: GPUI only clips to rectangles, and the owl sits in a circle.
fn clip(poly: &Poly) -> Poly {
    let corner = |i: usize| {
        let a = i as f32 / CLIP_SIDES as f32 * std::f32::consts::TAU;
        (CENTRE + CLIP_R * a.cos(), CENTRE + CLIP_R * a.sin())
    };
    let mut out = poly.clone();
    for i in 0..CLIP_SIDES {
        let (a, b) = (corner(i), corner(i + 1));
        let inside = |p: (f32, f32)| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= 0.0;
        let cross = |s: (f32, f32), e: (f32, f32)| {
            let (dx, dy) = (e.0 - s.0, e.1 - s.1);
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let den = dx * ey - dy * ex;
            let t = if den == 0.0 { 0.0 } else { ((a.0 - s.0) * ey - (a.1 - s.1) * ex) / den };
            (s.0 + dx * t, s.1 + dy * t)
        };
        let input = std::mem::take(&mut out);
        let Some(&last) = input.last() else { break };
        let mut s = last;
        for &e in &input {
            match (inside(e), inside(s)) {
                (true, true) => out.push(e),
                (true, false) => {
                    out.push(cross(s, e));
                    out.push(e);
                }
                (false, true) => out.push(cross(s, e)),
                _ => {}
            }
            s = e;
        }
    }
    out
}

fn colour(hex: &str, alpha: f32) -> gpui::Rgba {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    gpui::Rgba { r: ((v >> 16) & 0xff) as f32 / 255.0, g: ((v >> 8) & 0xff) as f32 / 255.0, b: (v & 0xff) as f32 / 255.0, a: alpha.clamp(0.0, 1.0) }
}

struct Place {
    centre: (f32, f32),
    k: f32,
    lean: f32,
}

impl Place {
    fn at(&self, p: (f32, f32)) -> gpui::Point<Pixels> {
        let (x, y) = ((p.0 - CENTRE) * self.k, (p.1 - CENTRE) * self.k);
        let (s, c) = self.lean.to_radians().sin_cos();
        gpui::point(px(self.centre.0 + x * c - y * s), px(self.centre.1 + x * s + y * c))
    }
}

fn paint_shape(shape: &Value, place: &Place, o: f32, window: &mut Window) {
    let polys = match &shape["path"] {
        Value::String(name) => PATHS.with(|p| p.get(name).cloned().unwrap_or_default()),
        Value::Array(segs) => flatten(segs),
        _ => return,
    };
    let m: Vec<f32> = shape["t"].as_array().map_or(vec![], |a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect());
    let Ok(m) = <[f32; 6]>::try_from(m.as_slice()) else { return };
    let tf = |(x, y): (f32, f32)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    let opacity = shape["opacity"].as_f64().unwrap_or(1.0) as f32 * o;
    if opacity <= 0.005 {
        return;
    }
    if let Some(hex) = shape["stroke"].as_str() {
        let width = shape["width"].as_f64().unwrap_or(1.0) as f32 * place.k;
        let closed = shape["path"] == "ring";
        let mut b = gpui::PathBuilder::stroke(px(width));
        for poly in &polys {
            let pts: Vec<_> = poly.iter().map(|p| place.at(tf(*p))).collect();
            b.add_polygon(&pts, closed);
        }
        if let Ok(path) = b.build() {
            window.paint_path(path, colour(hex, opacity));
        }
        return;
    }
    let hex = shape["fill"].as_str().unwrap_or("#000000");
    let clipped = shape["clip"].as_bool().unwrap_or(false);
    let mut b = gpui::PathBuilder::fill();
    let mut any = false;
    for poly in &polys {
        let moved: Poly = poly.iter().map(|p| tf(*p)).collect();
        let moved = if clipped { clip(&moved) } else { moved };
        if moved.len() < 3 {
            continue;
        }
        let pts: Vec<_> = moved.iter().map(|p| place.at(*p)).collect();
        b.add_polygon(&pts, true);
        any = true;
    }
    if let (true, Ok(path)) = (any, b.build()) {
        window.paint_path(path, colour(hex, opacity));
    }
}

// The radial glow while it uses the force: discs stacked so their alpha adds up to a straight fall-off.
fn paint_aura(centre: (f32, f32), radius: f32, alpha: f32, window: &mut Window) {
    const RINGS: usize = 16;
    let accent = crate::theme::rgb(crate::theme::ACCENT_9);
    let target = |i: usize| alpha * (1.0 - (i as f32 - 0.5) / RINGS as f32);
    let mut outer = 0.0;
    for i in (1..=RINGS).rev() {
        let want = target(i);
        let a = 1.0 - (1.0 - want) / (1.0 - outer);
        outer = want;
        let r = radius * i as f32 / RINGS as f32;
        let pts: Vec<_> = (0..48).map(|j| {
            let t = j as f32 / 48.0 * std::f32::consts::TAU;
            gpui::point(px(centre.0 + r * t.cos()), px(centre.1 + r * t.sin()))
        }).collect();
        let mut b = gpui::PathBuilder::fill();
        b.add_polygon(&pts, true);
        if let Ok(path) = b.build() {
            window.paint_path(path, gpui::Rgba { a: a.clamp(0.0, 1.0), ..accent });
        }
    }
}

pub struct Frame {
    pub pos: (f32, f32),
    pub home: Home,
    pub said: Option<Line>,
    pub pop: f32,
}

// Moves the owl on a frame and says where it is; `paint` draws it from the same state.
pub fn frame(p: &Props, size: (f32, f32), cursor: (f32, f32), now: i64) -> Frame {
    let still = gryt_core::spring::reduced();
    OWL.with_borrow_mut(|slot| {
        let owl = slot.get_or_insert_with(|| Owl::new(p, size, still, now));
        owl.update(p, size, cursor, still, now);
        let pop = if p.hiding { 0.0 } else { owl.tw.get("pop", now) };
        Frame { pos: owl.pos, home: owl.home, said: owl.said.clone(), pop }
    })
}

pub fn paint(p: &Props, bounds: Bounds<Pixels>, now: i64, window: &mut Window) {
    let still = gryt_core::spring::reduced();
    OWL.with_borrow_mut(|slot| {
        let Some(owl) = slot.as_mut() else { return };
        let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let centre = (origin.0 + owl.pos.0, origin.1 + owl.pos.1);
        let scale = owl.tw.get("scale", now);
        let o = owl.tw.get("o", now);
        let aura = owl.tw.get("aura", now);
        if aura > 0.01 {
            let pulse = (0.85 + 0.08 * (now as f32 / 420.0).sin()) * scale;
            paint_aura(centre, tr::OWL_SIZE * std::f32::consts::SQRT_2 * 0.62 * pulse, aura * 0.9 * 0.45 * o, window);
        }
        let aim = if p.waving { -40.0 + 22.0 * (now as f32 / 140.0).sin() } else { owl.last_aim };
        let pose = Pose {
            look_x: owl.look.0 as f64,
            look_y: owl.look.1 as f64,
            rise: if p.hiding { -1.0 } else { owl.tw.get("rise", now) as f64 },
            arm: if p.hiding { 0.0 } else { (owl.tw.get("arm", now) * owl.settled) as f64 },
            aim: aim as f64,
            left: !p.waving && owl.home.mirrored,
            shift: (owl.vel.0 / 500.0).clamp(-1.0, 1.0) as f64,
            paws: owl.tw.get("paws", now) as f64,
            mood: if p.focusing { Mood::Focus } else { owl.face },
            now: now as f64,
            talking: now < owl.talk_until,
            still,
            px: tr::OWL_SIZE as f64,
        };
        let place = Place { centre, k: tr::OWL_SIZE / VIEWBOX * scale, lean: owl.lean };
        for shape in go::scene(&pose) {
            paint_shape(&shape, &place, o, window);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(line: Option<&str>, waving: bool) -> Props {
        Props { target: None, line: line.map(|t| Line { id: t.into(), title: t.into(), body: None }), mood: Mood::Happy, waving, point: true, focusing: false, gone: false, hiding: false }
    }

    #[test]
    fn it_pops_up_peeks_over_the_rim_then_sits_with_its_paws_out() {
        let p = props(None, false);
        let mut owl = Owl::new(&p, (800.0, 600.0), false, 0);
        for t in (16..=800).step_by(16) {
            owl.update(&p, (800.0, 600.0), (0.0, 0.0), false, t);
        }
        assert!(owl.tw.get("rise", 800) < -0.3, "still peeking at 800ms");
        for t in (816..=2000).step_by(16) {
            owl.update(&p, (800.0, 600.0), (0.0, 0.0), false, t);
        }
        assert_eq!((owl.tw.get("rise", 2000), owl.tw.get("paws", 2000), owl.tw.get("scale", 2000)), (0.0, 1.0, 1.0));
    }

    #[test]
    fn a_line_makes_its_face_once_it_has_been_said() {
        let p = props(Some("Hi there"), true);
        let mut owl = Owl::new(&p, (800.0, 600.0), false, 0);
        assert_eq!(owl.face, Mood::Open);
        owl.update(&p, (800.0, 600.0), (0.0, 0.0), false, 2 * 260 + 1);
        assert_eq!(owl.face, Mood::Happy);
        assert_eq!(owl.tw.get("arm", 2000), 1.0, "waving keeps the arm out");
    }

    #[test]
    fn it_flies_to_its_target_and_settles() {
        let mut p = props(None, false);
        let mut owl = Owl::new(&p, (800.0, 600.0), false, 0);
        p.target = Some(Rect { left: 600.0, top: 100.0, width: 100.0, height: 40.0 });
        for t in 1..=300 {
            owl.update(&p, (800.0, 600.0), (0.0, 0.0), false, t * 16);
        }
        let h = tr::home_for(p.target, 800.0, 600.0);
        assert!((owl.pos.0 - h.x).abs() < 1.0 && (owl.pos.1 - h.y).abs() < 1.0);
        assert!(owl.settled > 0.99);
    }

    #[test]
    fn the_clip_keeps_what_is_inside_the_ring() {
        let square = vec![(0.0, 0.0), (1269.0, 0.0), (1269.0, 1269.0), (0.0, 1269.0)];
        let c = clip(&square);
        assert!(c.iter().all(|p| (p.0 - CENTRE).hypot(p.1 - CENTRE) <= CLIP_R + 0.5));
        let inner = vec![(600.0, 600.0), (700.0, 600.0), (700.0, 700.0)];
        assert_eq!(clip(&inner).len(), 3);
    }
}
