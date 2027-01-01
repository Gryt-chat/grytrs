use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{Bounds, Pixels, canvas, div, point, prelude::*, px};
use gryt_core::cursor_look::{self, CursorLook, Doing, Shape};
use gryt_core::page_list::Point;
use gryt_core::spring::{Preset, Spring};

// What people's cursors are over: a page, a document, a board. Places are in the units it sends them in, and it knows where those are on this screen.
pub trait Ground: 'static {
    // Whether a cursor sent to this one, by this person, belongs here.
    fn holds(&self, who: u32, to: u32, doing: Doing) -> bool;

    // The part of its tile that it's drawn in.
    fn area(&self, tile: Bounds<Pixels>) -> Bounds<Pixels> {
        tile
    }

    // Pixels from the corner of that part.
    fn on_screen(&self, who: u32, at: (f32, f32), size: (f32, f32)) -> (f32, f32);

    // What somebody points at. The spot is where that is in the app's window.
    fn under(&self, _who: u32, _at: (f32, f32), _spot: gpui::Point<Pixels>) -> Point {
        Point::Nothing
    }

    // Where they are now, and whether they're holding the button down.
    fn rests(&self, _who: u32, _at: (f32, f32), _down: bool) {}

    // How to get to somebody out of view. Without a way they aren't shown at the edge.
    fn way_to(&self, _who: u32) -> Option<Box<dyn Fn()>> {
        None
    }
}

const GONE_AFTER: Duration = Duration::from_secs(5);
const FADE: Duration = Duration::from_millis(400);
static FADING_SOON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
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
    painted: Option<Instant>,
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
        Cursor { look, to, at, motion: Motion::new(at), heard, painted: None, stamp, doing: Doing::default(), pressed: None, drawn: Drawn::Own(look.shape), push: Spring::new(0.0, PRESS), swap: Spring::new(PARTS, PRESS) }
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
pub enum Drawn {
    Own(Shape),
    Hand,
    Write,
}

#[derive(Clone, Copy)]
pub struct Touched {
    drawn: Drawn,
    scale: f32,
    // From 0 to 1 while they fly.
    sparks: Option<f32>,
}

impl Touched {
    pub fn still(shape: Shape) -> Touched {
        Touched { drawn: Drawn::Own(shape), scale: 1.0, sparks: None }
    }
}

static ALL: Mutex<Option<HashMap<u32, Cursor>>> = Mutex::new(None);

fn all<T>(f: impl FnOnce(&mut HashMap<u32, Cursor>) -> T) -> T {
    f(ALL.lock().unwrap().get_or_insert_with(Default::default))
}

// The time since the last one, or nothing for one that came too late.
pub fn heard(sender: u32, to: u32, at: (f32, f32), stamp: u32, body: &[u8]) -> Option<Duration> {
    let (now, look, doing) = (Instant::now(), CursorLook::from_bytes(body), Doing::read(body));
    all(|all| {
        let c = all.entry(sender).or_insert_with(|| Cursor { doing, ..Cursor::new(to, at, now, stamp.wrapping_sub(1)) });
        let gap = now.duration_since(c.heard);
        if (stamp.wrapping_sub(c.stamp) as i32) <= 0 && gap < GONE_AFTER {
            return None;
        }
        if gap > GONE_AFTER || doing.new_tab != c.doing.new_tab {
            c.motion = Motion::new(at);
        }
        if doing.presses != c.doing.presses {
            c.pressed = Some(now);
        }
        (c.to, c.at, c.heard, c.stamp, c.look, c.doing) = (to, at, now, stamp, look, doing);
        Some(gap)
    })
}

pub fn forget(sender: u32) {
    all(|all| all.remove(&sender));
}

pub fn clear() {
    all(HashMap::clear);
}

// For the debug socket: who, where, and how long ago.
pub fn known() -> Vec<(u32, (f32, f32), Duration)> {
    all(|all| all.iter().map(|(id, c)| (*id, c.at, c.heard.elapsed())).collect())
}

#[derive(Clone)]
pub struct Person {
    pub name: String,
    pub worn: Option<String>,
    pub picture: Option<std::sync::Arc<gpui::Image>>,
}

impl Person {
    pub fn color(&self, look: &CursorLook) -> [u8; 3] {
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

pub fn paint_of([r, g, b]: [u8; 3]) -> gpui::Rgba {
    gpui::rgb(u32::from_be_bytes([0, r, g, b]))
}

pub static HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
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

pub const SIDES: [f32; cursor_look::SIZES as usize] = [22.0, 28.0, 36.0, 46.0, 58.0];

pub fn side_of(look: &CursorLook) -> f32 {
    SIDES[usize::from(look.size.min(cursor_look::SIZES - 1))]
}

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

pub fn shape_art(what: Drawn, side: f32, color: gpui::Rgba, lean: f32, scale: f32) -> gpui::Div {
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

pub fn pointer(who: &Person, look: &CursorLook, touched: Touched, lean: f32, drift: (f32, f32)) -> gpui::Div {
    use crate::theme as t;
    let side = side_of(look);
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

struct Seen {
    who: u32,
    pose: Pose,
    look: CursorLook,
    touched: Touched,
    // Until it's gone, if it stays where it is.
    left: Duration,
    alpha: f32,
}

// Everyone's cursor that belongs here, and whether any of them is still moving.
fn step(ground: &impl Ground, people: &HashMap<u32, Person>, area: Bounds<Pixels>, size: (f32, f32)) -> (Vec<Seen>, bool) {
    let now = Instant::now();
    all(|all| {
        let (mut seen, mut moving) = (vec![], false);
        for (&who, c) in all.iter_mut().filter(|(who, c)| people.contains_key(who) && ground.holds(**who, c.to, c.doing)) {
            let quiet = now.duration_since(c.heard);
            if quiet >= GONE_AFTER {
                continue;
            }
            let dt = c.painted.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
            let going = c.motion.step(c.at, dt);
            let left = GONE_AFTER - quiet;
            let mut pose = c.motion.pose();
            let tag = ground.on_screen(who, (pose.at.0 + pose.drift.0, pose.at.1 + pose.drift.1), size);
            let (x, y) = ground.on_screen(who, pose.at, size);
            ground.rests(who, pose.at, c.doing.held || c.pressed.is_some_and(|p| now.duration_since(p) < PRESSED_FOR));
            let (touched, changing) = c.touch(ground.under(who, pose.at, area.origin + point(px(x), px(y))), now, dt);
            moving |= going || changing || left < FADE;
            (pose.at, pose.drift) = ((x, y), (tag.0 - x, tag.1 - y));
            seen.push(Seen { who, pose, look: c.look, touched, left, alpha: (left.as_secs_f32() / FADE.as_secs_f32()).min(1.0) });
        }
        seen.sort_by_key(|s| s.who);
        (seen, moving)
    })
}

pub fn layer(ground: impl Ground, people: HashMap<u32, Person>) -> impl IntoElement {
    canvas(
        move |tile, window, cx| {
            if HIDDEN.load(std::sync::atomic::Ordering::Relaxed) {
                return vec![];
            }
            let area = ground.area(tile);
            let size = (f32::from(area.size.width), f32::from(area.size.height));
            let (seen, moving) = step(&ground, &people, area, size);
            if moving {
                window.request_animation_frame();
            } else if let Some(left) = seen.iter().map(|s| s.left).min().filter(|_| !FADING_SOON.swap(true, std::sync::atomic::Ordering::Relaxed)) {
                // Nothing else draws the screen when all of them stand still.
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(left.saturating_sub(FADE)).await;
                    FADING_SOON.store(false, std::sync::atomic::Ordering::Relaxed);
                    crate::wake();
                })
                .detach();
            }
            let (here, out): (Vec<_>, Vec<_>) = seen.into_iter().partition(|s| (0.0..=size.0).contains(&s.pose.at.0) && (0.0..=size.1).contains(&s.pose.at.1));
            let mut spots: Vec<_> = out.iter().map(|s| edge(s.pose.at, size)).collect();
            spread(&mut spots, size);
            let mut put = |drawing: gpui::AnyElement, (x, y): (f32, f32)| {
                let mut drawing = drawing;
                drawing.prepaint_as_root(area.origin + point(px(x), px(y)), gpui::size(gpui::AvailableSpace::MinContent, gpui::AvailableSpace::MinContent), window, cx);
                drawing
            };
            let mut drawings = vec![];
            let mine = crate::shared_browser::my_look();
            for s in here {
                let Some(person) = people.get(&s.who) else { continue };
                // How large they are and whether they're named is up to whoever looks at them.
                let look = CursorLook { size: mine.size, named: mine.named, ..s.look };
                let (dx, dy) = tip_of(s.touched.drawn, side_of(&look));
                drawings.push(put(pointer(person, &look, s.touched, s.pose.lean, s.pose.drift).opacity(s.alpha).into_any_element(), (s.pose.at.0 - dx, s.pose.at.1 - dy)));
            }
            for (s, ((x, y), angle)) in out.into_iter().zip(spots) {
                let (Some(person), Some(go)) = (people.get(&s.who), ground.way_to(s.who)) else { continue };
                let drawing = out_of_view(person, &s.look, angle).opacity(s.alpha).on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    go();
                    window.refresh();
                });
                drawings.push(put(drawing.into_any_element(), (x - 18.0, y - 18.0)));
            }
            drawings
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

#[cfg(test)]
mod tests {
    use super::*;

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

    struct Board(u32);

    impl Ground for Board {
        fn holds(&self, _: u32, to: u32, _: Doing) -> bool {
            to == self.0
        }

        // Twice as big, and moved a little.
        fn on_screen(&self, _: u32, at: (f32, f32), _: (f32, f32)) -> (f32, f32) {
            (at.0 * 2.0 + 10.0, at.1 * 2.0)
        }

        fn under(&self, _: u32, at: (f32, f32), _: gpui::Point<Pixels>) -> Point {
            if at.0 > 50.0 { Point::Press } else { Point::Nothing }
        }
    }

    #[test]
    fn two_boards_at_once_each_show_their_own_and_both_keep_moving() {
        let people: HashMap<u32, Person> = [901, 902].map(|id| (id, Person { name: "Kim".into(), worn: None, picture: None })).into();
        let (area, size) = (Bounds::default(), (500.0, 500.0));
        for (who, to) in [(901, 71), (902, 72)] {
            heard(who, to, (0.0, 0.0), 1, &[]);
        }
        let both = || [71, 72].map(|to| step(&Board(to), &people, area, size));
        both();
        for (who, to) in [(901, 71), (902, 72)] {
            heard(who, to, (100.0, 100.0), 2, &[]);
        }
        assert!(heard(901, 71, (0.0, 0.0), 1, &[]).is_none(), "one that comes too late");
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(50));
            both();
        }
        for (seen, _) in both() {
            assert_eq!(seen.len(), 1);
            let at = seen[0].pose.at;
            assert!((at.0 - 210.0).abs() < 1.0 && (at.1 - 200.0).abs() < 1.0 && seen[0].touched.drawn == Drawn::Hand, "{at:?}");
        }
        [901, 902].into_iter().for_each(forget);
    }
}
