use style::computed_values::visibility::T::Visible;
use style::color::{AbsoluteColor, ColorSpace};
use style::properties::ComputedValues;
use style::values::computed::{Image, Length as Px, LengthPercentage};
use style::values::generics::background::BackgroundSize;
use style::values::generics::length::GenericLengthPercentageOrAuto as OrAuto;
use style::values::generics::position::GenericZIndex;
use style::values::specified::box_::DisplayInside;
use style::values::specified::text::TextDecorationLine;

use gryt_core::page_tree::Id;
use gryt_core::page_list::{Field, Fit, Held, Item, Length, Rect, Scroller, Sticky, Text, What, cross};

use crate::boxes::{Boxes, What as Inside};
use crate::lines::{Piece, Words};
use crate::looks::Looks;
use crate::page::{At, Kind};
use crate::scrolls::Scrolls;
use crate::sizes::edges;

// Where a point goes: a, b, c, d, and how far it's moved.
pub(crate) type Move = [f32; 6];
pub(crate) const STILL: Move = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

// First `b`, and then `a`.
fn then(a: Move, b: Move) -> Move {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn go(m: Move, p: [f32; 2]) -> [f32; 2] {
    [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
}

// The straight box around where this one goes.
pub(crate) fn around(m: Move, r: Rect) -> Rect {
    if m == STILL {
        return r;
    }
    let p = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|[x, y]| go(m, [r[0] + x * r[2], r[1] + y * r[3]]));
    let (x, y) = (p.iter().map(|p| p[0]).fold(f32::MAX, f32::min), p.iter().map(|p| p[1]).fold(f32::MAX, f32::min));
    [x, y, p.iter().map(|p| p[0]).fold(f32::MIN, f32::max) - x, p.iter().map(|p| p[1]).fold(f32::MIN, f32::max) - y]
}

const EVERYWHERE: Rect = [-1e6, -1e6, 2e6, 2e6];

// Red, green, blue and how solid it is, a byte each.
pub(crate) fn rgba(c: AbsoluteColor) -> u32 {
    let c = c.to_color_space(ColorSpace::Srgb);
    c.raw_components().iter().fold(0, |n, v| n << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32)
}

fn long(v: &LengthPercentage) -> Length {
    match (v.to_length(), v.to_percentage()) {
        (Some(l), _) => Length::Px(l.px()),
        (_, Some(p)) => Length::Part(p.0),
        _ => Length::Auto,
    }
}

fn fit_of(size: &style::values::computed::BackgroundSize, x: &LengthPercentage, y: &LengthPercentage, repeat: &style::values::computed::BackgroundRepeat, room: [f32; 2]) -> Fit {
    use style::values::specified::background::BackgroundRepeatKeyword as K;
    let one = |v: &OrAuto<style::values::computed::NonNegativeLengthPercentage>| match v {
        OrAuto::LengthPercentage(v) => long(&v.0),
        OrAuto::Auto => Length::Auto,
    };
    // Like "right, but 2 pixels in", which the list can't say. It can say where that is, when the size is known.
    let place = |at: &LengthPercentage, size: Length, room: f32| match (long(at), size) {
        (Length::Auto, Length::Px(own)) => Length::Px(at.resolve(Px::new(room - own)).px()),
        (Length::Auto, Length::Part(part)) => Length::Px(at.resolve(Px::new(room * (1.0 - part))).px()),
        // shortcut: as if the picture took no room, when only the picture knows its size.
        (Length::Auto, Length::Auto) => Length::Px(at.resolve(Px::new(room)).px()),
        (plain, _) => plain,
    };
    match size {
        BackgroundSize::Cover => Fit::Cover,
        BackgroundSize::Contain => Fit::Contain,
        BackgroundSize::ExplicitSize { width, height } => Fit::Tile { size: [one(width), one(height)], place: [place(x, one(width), room[0]), place(y, one(height), room[1])], repeat: repeat.0 != K::NoRepeat || repeat.1 != K::NoRepeat },
    }
}

// One that fills a corner of the round box it's in gets that corner too.
fn rounded(own: [f32; 4], at: Rect, (by, round): (Rect, [f32; 4])) -> [f32; 4] {
    let near = |a: f32, b: f32| (a - b).abs() < 1.5;
    let [left, top, right, bottom] = [near(at[0], by[0]), near(at[1], by[1]), near(at[0] + at[2], by[0] + by[2]), near(at[1] + at[3], by[1] + by[3])];
    let there = [left && top, right && top, right && bottom, left && bottom];
    [0, 1, 2, 3].map(|i| if there[i] { own[i].max(round[i]).min(at[2].min(at[3]) / 2.0) } else { own[i] })
}

// shortcut: the longest of them counts for everything about it, until the list can say one for each.
fn lasts(s: &ComputedValues) -> u16 {
    s.get_ui().transition_duration.0.iter().map(|t| (t.seconds() * 1000.0).clamp(0.0, 10_000.0) as u16).max().unwrap_or(0)
}

// Zero when it only changes its own looks, like a colour.
fn carries(s: &ComputedValues) -> u16 {
    let ms = lasts(s);
    let what = if ms > 0 { style_traits::ToCss::to_css_string(&s.get_ui().transition_property) } else { String::new() };
    if ["all", "opacity", "transform", "translate", "scale", "rotate"].iter().any(|p| what.split(", ").any(|w| w == *p)) { ms } else { 0 }
}

// How words of this look are written.
pub(crate) fn said(s: &ComputedValues, color: u32) -> Text {
    let f = s.get_font();
    Text {
        text: String::new(),
        family: crate::letters::families(f),
        size: f.font_size.computed_size().px(),
        weight: f.font_weight.value() as u16,
        italic: f.font_style != style::values::computed::font::FontStyle::NORMAL,
        color,
        under: None,
        cut: false,
        loose: false,
    }
}

pub(crate) struct Draw<'a, 'b> {
    pub(crate) b: &'a Boxes<'b>,
    pub(crate) looks: &'a Looks,
    pub(crate) out: Vec<Item>,
    lasts: Vec<u16>,
    // The same for what a box does to all that's in it, as when it fades or moves, and that of the box that's being drawn.
    carried: Vec<u16>,
    carries: u16,
    // The boxes that are in each one, in the order they're written.
    within: Vec<Vec<usize>>,
    spots: Vec<[f32; 2]>,
    pub(crate) clips: Vec<Rect>,
    pub(crate) moves: Vec<Move>,
    // The round box around each that cuts off its corners, and that of the one that's being drawn.
    curves: Vec<Option<(Rect, [f32; 4])>>,
    curve: Option<(Rect, [f32; 4])>,
    // How the box that's being drawn is moved.
    pub(crate) now: Move,
    // Those that stay where they are in the window, and if this one does.
    pub(crate) fixed: Vec<bool>,
    pub(crate) stays: bool,
    // The field that's written in.
    pub(crate) writing: Option<Field>,
    // Its cursor, which goes on top of everything.
    pub(crate) cursor: Option<Item>,
    // For one that goes over many lines: how much of it came before this line, and how long it is in all.
    sliced: Option<[f32; 2]>,
    pub(crate) scrolls: Scrolls,
    // What the box that's being drawn scrolls and sticks with.
    pub(crate) with: Held,
}

#[derive(Debug, Default)]
pub struct Drawn {
    // From the back to the front.
    pub items: Vec<Item>,
    // How many milliseconds each of them takes to another look, when its style asks for that.
    pub lasts: Vec<u16>,
    // The field that's written in, when it has one line.
    pub field: Option<Field>,
    pub boxes: Vec<Scroller>,
    pub sticky: Vec<Sticky>,
}

// Where an element is before anything has scrolled, and if it stays there when the page scrolls.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub of: Id,
    pub at: Rect,
    pub fixed: bool,
    pub held: Held,
}

// Every element, with one for each line of those that go over many.
pub fn spots(b: &Boxes, looks: &Looks, size: [f32; 2]) -> Vec<Spot> {
    let d = Draw::new(b, looks, size);
    let id = |at: At| looks.page.nodes[at as usize].id;
    let mut all = vec![];
    for (i, x) in b.all.iter().enumerate() {
        let (r, m) = (d.rect(i), d.moves[i]);
        let spot = |n: At, at: Rect, held: Held| Spot { of: id(n), at: around(m, at), fixed: d.fixed[i], held };
        all.extend(x.node.map(|at| spot(at, r, d.scrolls.held[i])));
        all.extend(x.laid.iter().flat_map(|l| &l.spans).map(|(at, s)| spot(*at, [s[0] + r[0], s[1] + r[1], s[2], s[3]], d.scrolls.within(i))));
    }
    all
}

pub fn page(b: &Boxes, looks: &Looks, size: [f32; 2]) -> Drawn {
    let n = b.all.len();
    let of_node: std::collections::HashMap<At, usize> = b.all.iter().enumerate().filter_map(|(i, x)| Some((x.node?, i))).collect();
    let mut d = Draw::new(b, looks, size);
    let Some(root) = n.checked_sub(1) else { return Drawn::default() };
    // The page's own colour comes from its body when the page has none, and fills everything.
    let body = looks.page.nodes.iter().position(|n| matches!(&n.kind, Kind::Element(e) if e.is("body"))).and_then(|at| of_node.get(&(at as At))).copied();
    let fill = |i: usize| rgba(b.all[i].look.resolve_color(&b.all[i].look.get_background().background_color));
    let back = if fill(root) & 0xff == 0 { body.unwrap_or(root) } else { root };
    // What's in a box that scrolls by itself doesn't make the page longer, and neither does what nobody sees.
    let down = |i: usize| (d.spots[i][1] + b.all[i].layout.size.height).min(d.clips[i][1] + d.clips[i][3]);
    let tall = (0..n).filter(|i| d.scrolls.held[*i][0].is_none() && !d.fixed[*i]).map(down).fold(size[1], f32::max);
    d.push([0.0, 0.0, size[0], tall], EVERYWHERE, 1.0, What::Box { round: [0.0; 4], fill: if fill(back) & 0xff == 0 { 0xffff_ffff } else { fill(back) } });
    d.stack(root, 1.0, true);
    d.out.extend(d.cursor);
    d.lasts.resize(d.out.len(), 0);
    Drawn { items: d.out, lasts: d.lasts, field: d.writing, boxes: d.scrolls.boxes, sticky: d.scrolls.sticky }
}

impl<'a, 'b> Draw<'a, 'b> {
    fn new(b: &'a Boxes<'b>, looks: &'a Looks, size: [f32; 2]) -> Draw<'a, 'b> {
        let n = b.all.len();
        let mut within = vec![vec![]; n];
        for (i, x) in b.all.iter().enumerate() {
            let own = x.kids.iter().map(|k| usize::from(*k));
            let lines = match &x.what {
                Inside::Lines(l) => l.pieces.iter().filter_map(|p| if let Piece::Box { at, .. } = p { Some(*at) } else { None }).collect(),
                Inside::Table(t) => t.captions.iter().copied().chain(t.cells.iter().map(|c| c.at)).collect(),
                _ => vec![],
            };
            within[i].extend(own.chain(lines));
        }
        let spots = (0..n).map(|i| b.place(i)).collect();
        let mut d = Draw { b, looks, out: vec![], lasts: vec![], carried: vec![0; n], carries: 0, within, spots, clips: vec![EVERYWHERE; n], curves: vec![None; n], curve: None, moves: vec![STILL; n], now: STILL, fixed: vec![false; n], stays: false, writing: None, cursor: None, sliced: None, scrolls: Scrolls::new(n), with: [None; 2] };
        for i in (0..n).rev() {
            // What a box is in comes after it in the list.
            let up = b.all[i].up;
            let out = up.map_or(STILL, |u| d.moves[u]);
            d.moves[i] = d.moved(i).map_or(out, |m| then(out, m));
            d.fixed[i] = d.is_fixed(i) || up.is_some_and(|u| d.fixed[u]);
            d.hold(i, size);
            d.curves[i] = up.filter(|_| !d.is_fixed(i)).and_then(|u| d.curved(u).or(d.curves[u]));
            d.carried[i] = up.map_or(0, |u| d.carried[u]).max(carries(&b.all[i].look));
        }
        d
    }

    // Its own corners, when it cuts off what's in it.
    fn curved(&self, i: usize) -> Option<(Rect, [f32; 4])> {
        let x = &self.b.all[i];
        x.node.filter(|_| x.look.get_box().overflow_x != style::values::computed::Overflow::Visible)?;
        let (r, round) = (self.rect(i), self.round(&x.look, self.rect(i)));
        round.iter().any(|r| *r > 0.0).then(|| (around(self.moves[i], r), round))
    }

    // What a style of its own leaves to be seen of it, like "clip" and "clip-path: inset()".
    fn cut_to(&self, i: usize) -> Option<Rect> {
        use style::values::generics::basic_shape::{GenericBasicShape as Shape, GenericClipPath as Path};
        use style::values::generics::{GenericClipRectOrAuto as Clip, length::GenericLengthPercentageOrAuto as Or};
        let x = &self.b.all[i];
        x.is_own().then_some(())?;
        let (r, s) = (self.rect(i), &x.look);
        let old = match &s.get_effects().clip {
            Clip::Rect(c) if x.style.position.is_out_of_flow() => {
                let side = |v: &style::values::computed::LengthOrAuto, or: f32| if let Or::LengthPercentage(l) = v { l.px() } else { or };
                let (left, top) = (side(&c.left, 0.0), side(&c.top, 0.0));
                Some([r[0] + left, r[1] + top, (side(&c.right, r[2]) - left).max(0.0), (side(&c.bottom, r[3]) - top).max(0.0)])
            }
            _ => None,
        };
        // shortcut: other shapes aren't cut.
        let new = match &s.get_svg().clip_path {
            Path::Shape(shape, _) => match &**shape {
                Shape::Rect(c) => {
                    let (w, h) = (|v: &LengthPercentage| v.resolve(Px::new(r[2])).px(), |v: &LengthPercentage| v.resolve(Px::new(r[3])).px());
                    let (left, top) = (w(&c.rect.3), h(&c.rect.0));
                    Some([r[0] + left, r[1] + top, (r[2] - left - w(&c.rect.1)).max(0.0), (r[3] - top - h(&c.rect.2)).max(0.0)])
                }
                _ => None,
            },
            _ => None,
        };
        let both = match (old, new) {
            (Some(a), Some(b)) => Some(cross(a, b)),
            (a, b) => a.or(b),
        };
        both.map(|c| around(self.moves[i], c))
    }

    pub(crate) fn is_fixed(&self, i: usize) -> bool {
        let x = &self.b.all[i];
        x.is_own() && x.look.get_box().position == style::values::computed::PositionProperty::Fixed
    }

    // How it's moved, turned or made bigger by itself. Only what stays flat.
    fn moved(&self, i: usize) -> Option<Move> {
        let x = &self.b.all[i];
        x.is_own().then_some(())?;
        moved(&x.look, self.rect(i))
    }

    pub(crate) fn push(&mut self, at: Rect, clip: Rect, fade: f32, mut what: What) {
        if let (Some(by), What::Box { round, .. } | What::Picture { round, .. } | What::Gradient { round, .. } | What::Border { round, .. }) = (self.curve, &mut what) {
            *round = rounded(*round, around(self.now, at), by);
        }
        self.out.extend(self.placed(at, clip, fade, what).filter(|i| cross(i.at, clip)[2] > 0.0 && cross(i.at, clip)[3] > 0.0));
    }

    // Moved and turned as the box it's in.
    pub(crate) fn placed(&self, mut at: Rect, clip: Rect, fade: f32, mut what: What) -> Option<Item> {
        let m = self.now;
        let mut turn = None;
        if m != STILL {
            // The list keeps a turn by itself, and everything else as another place and size.
            let (x, y) = (m[0].hypot(m[1]), m[2].hypot(m[3]));
            if x < 0.001 || y < 0.001 {
                return None;
            }
            let mid = go(m, [at[0] + at[2] / 2.0, at[1] + at[3] / 2.0]);
            let size = [at[2] * x, at[3] * y];
            at = [mid[0] - size[0] / 2.0, mid[1] - size[1] / 2.0, size[0], size[1]];
            let t = [m[0] / x, m[1] / x, m[2] / y, m[3] / y];
            turn = Some(t).filter(|t| (t[0] - 1.0).abs() > 0.001 || (t[3] - 1.0).abs() > 0.001);
            if let What::Text(t) = &mut what {
                t.size *= y;
            }
            if let What::Box { round, .. } | What::Picture { round, .. } | What::Border { round, .. } | What::Gradient { round, .. } = &mut what {
                round.iter_mut().for_each(|r| *r *= x.min(y));
            }
            if let What::Border { wide, .. } = &mut what {
                wide.iter_mut().for_each(|w| *w *= x.min(y));
            }
        }
        Some(Item { at, clip, fade, fixed: self.stays, sticky: self.with[1], turn, inner: self.with[0], thing: None, what })
    }

    pub(crate) fn rect(&self, i: usize) -> Rect {
        let (s, p) = (self.b.all[i].layout.size, self.spots[i]);
        [p[0], p[1], s.width, s.height]
    }

    // What the boxes around it leave to be seen.
    pub(crate) fn clip(&self, i: usize) -> Rect {
        let mut clip = self.cut_to(i).unwrap_or(EVERYWHERE);
        let (mut at, mut up) = (i, self.b.all[i].up);
        // Nothing around it cuts off one that stays in the window.
        while let Some(u) = up.filter(|_| !self.is_fixed(at)) {
            if let Some(c) = self.cut_to(u) {
                clip = cross(clip, c);
            }
            if let Some(s) = self.scrolls.own[u] {
                return cross(clip, self.scrolls.rooms[usize::from(s)]);
            }
            let (x, r) = (&self.b.all[u], self.rect(u));
            let [t, rt, bt, l] = edges(&x.look);
            let inner = around(self.moves[u], [r[0] + l, r[1] + t, r[2] - l - rt, r[3] - t - bt]);
            let b = x.look.get_box();
            let seen = style::values::computed::Overflow::Visible;
            // What the page itself cuts off can be scrolled to.
            if x.up.is_some() && x.node.is_some() && !self.looks.page.element(x.node.unwrap()).is_some_and(|e| e.is("body")) {
                if b.overflow_x != seen {
                    let c = cross(clip, [inner[0], -1e6, inner[2], 2e6]);
                    clip = [c[0], clip[1], c[2], clip[3]];
                }
                if b.overflow_y != seen {
                    let c = cross(clip, [-1e6, inner[1], 2e6, inner[3]]);
                    clip = [clip[0], c[1], clip[2], c[3]];
                }
            }
            (at, up) = (u, x.up);
        }
        clip
    }

    // None when it isn't placed on its own, and its order when it makes a layer.
    fn layer(&self, i: usize) -> Option<(i32, bool)> {
        let s = &self.b.all[i].look;
        if self.b.all[i].node.is_none() && matches!(self.b.all[i].what, Inside::Lines(_)) && self.b.all[i].style.position == taffy::style::Position::Static {
            return None;
        }
        let b = s.get_box();
        let z = match s.get_position().z_index {
            GenericZIndex::Integer(z) => Some(z),
            GenericZIndex::Auto => None,
        };
        let placed = b.position != style::values::computed::PositionProperty::Static;
        let item = self.b.all[i].up.is_some_and(|u| matches!(self.b.all[u].look.get_box().display.inside(), DisplayInside::Flex | DisplayInside::Grid));
        let see_through = s.get_effects().opacity < 1.0 || self.moved(i).is_some();
        if placed || (item && z.is_some()) {
            return Some((z.unwrap_or(0), z.is_some() || see_through));
        }
        see_through.then_some((0, true))
    }

    // One layer, with everything in it. One that isn't `whole` has no order of its own, so the layers in it are drawn with those around it.
    fn stack(&mut self, i: usize, fade: f32, whole: bool) {
        let fade = fade * self.b.all[i].look.get_effects().opacity;
        let (mut layers, mut flow) = (vec![], vec![]);
        self.sort(i, &mut layers, &mut flow);
        if !whole {
            layers.clear();
        }
        layers.sort_by_key(|(z, ..)| *z);
        self.back(i, fade);
        for (_, k, whole) in layers.iter().filter(|(z, ..)| *z < 0).copied().collect::<Vec<_>>() {
            self.stack(k, fade, whole);
        }
        // Blocks' own looks first, then what floats, then the words.
        for (k, floats) in &flow {
            if !floats && !self.in_line(*k) {
                self.back(*k, fade);
            }
        }
        for (k, floats) in &flow {
            if *floats {
                self.stack(*k, fade, false);
            }
        }
        self.front(i, fade);
        for (k, floats) in &flow {
            if !floats {
                if self.in_line(*k) {
                    self.back(*k, fade);
                }
                self.front(*k, fade);
            }
        }
        for (_, k, whole) in layers.into_iter().filter(|(z, ..)| *z >= 0) {
            self.stack(k, fade, whole);
        }
    }

    fn in_line(&self, k: usize) -> bool {
        self.b.all[k].up.is_some_and(|u| matches!(self.b.all[u].what, Inside::Lines(_)))
    }

    fn sort(&self, i: usize, layers: &mut Vec<(i32, usize, bool)>, flow: &mut Vec<(usize, bool)>) {
        // What floats draws its own.
        let mut aside = vec![];
        for k in &self.within[i] {
            if let Some((z, whole)) = self.layer(*k) {
                layers.push((z, *k, whole));
                if !whole {
                    self.sort(*k, layers, &mut vec![]);
                }
                continue;
            }
            let floats = self.b.all[*k].style.float != taffy::style::Float::None;
            flow.push((*k, floats));
            self.sort(*k, layers, if floats { &mut aside } else { flow });
        }
    }

    pub(crate) fn round(&self, s: &ComputedValues, r: Rect) -> [f32; 4] {
        let b = s.get_border();
        let all = [&b.border_top_left_radius, &b.border_top_right_radius, &b.border_bottom_right_radius, &b.border_bottom_left_radius];
        let most = r[2].min(r[3]) / 2.0;
        all.map(|c| c.0.width.0.resolve(Px::new(r[2])).px().min(most).max(0.0))
    }

    // Its shadow, colour, picture and border.
    fn back(&mut self, i: usize, fade: f32) {
        (self.now, self.stays, self.with, self.carries, self.curve) = (self.moves[i], self.fixed[i], self.scrolls.held[i], self.carried[i], self.curves[i]);
        let x = &self.b.all[i];
        if x.node.is_none() && matches!(x.what, Inside::Lines(_)) && x.style.position == taffy::style::Position::Static {
            return;
        }
        let (look, r, clip) = (x.look.clone(), self.rect(i), self.clips[i]);
        self.look(&look, r, clip, fade);
        // Rows and parts of a table lie between it and its cells.
        if matches!(self.b.all[i].what, Inside::Table(_)) {
            let rows: Vec<(At, Rect)> = self.b.all[i].laid.iter().flat_map(|l| l.spans.clone()).collect();
            for (n, s) in rows {
                if let Some(l) = self.looks.look(n) {
                    self.look(&l, [s[0] + r[0], s[1] + r[1], s[2], s[3]], clip, fade);
                }
            }
        }
    }

    fn look(&mut self, s: &ComputedValues, r: Rect, clip: Rect, fade: f32) {
        self.lasts.resize(self.out.len(), 0);
        self.faces(s, r, clip, fade);
        self.lasts.resize(self.out.len(), lasts(s).max(self.carries));
    }

    fn faces(&mut self, s: &ComputedValues, r: Rect, clip: Rect, fade: f32) {
        if s.get_inherited_box().visibility != Visible {
            return;
        }
        let round = self.round(s, r);
        for w in s.get_effects().box_shadow.0.iter().rev().filter(|w| !w.inset) {
            let color = rgba(s.resolve_color(&w.base.color));
            let (x, y, blur, spread) = (w.base.horizontal.px(), w.base.vertical.px(), w.base.blur.px(), w.spread.px());
            if color & 0xff > 0 {
                let grow = blur + spread.max(0.0) + x.abs().max(y.abs());
                let near = cross(clip, [r[0] - grow, r[1] - grow, r[2] + 2.0 * grow, r[3] + 2.0 * grow]);
                let what = What::Shadow { round, color, x, y, blur, spread };
                // It's never seen through the box itself.
                if rgba(s.resolve_color(&s.get_background().background_color)) & 0xff == 0xff {
                    self.push(r, near, fade, what);
                    continue;
                }
                let own = around(self.now, r);
                let (right, bottom) = (own[0] + own[2], own[1] + own[3]);
                let sides = [[-1e6, -1e6, 2e6, 1e6 + own[1]], [-1e6, bottom, 2e6, 1e6], [-1e6, own[1], 1e6 + own[0], own[3]], [right, own[1], 1e6, own[3]]];
                for side in sides.map(|o| cross(near, o)).into_iter().filter(|c| c[2] > 0.0 && c[3] > 0.0) {
                    self.out.extend(self.placed(r, side, fade, what.clone()));
                }
            }
        }
        let b = s.get_background();
        let fill = rgba(s.resolve_color(&b.background_color));
        if let Some(Image::Url(u)) = s.get_svg().mask_image.0.first() {
            // shortcut: a stencil cuts its colour only, and not a picture or what's in the box.
            if let Some(u) = u.url().filter(|_| fill & 0xff > 0) {
                let m = s.get_svg();
                let fit = fit_of(&m.mask_size.0[0], &m.mask_position_x.0[0], &m.mask_position_y.0[0], &m.mask_repeat.0[0], [r[2], r[3]]);
                self.push(r, clip, fade, What::Stencil { picture: u.as_str().into(), color: fill, fit });
            }
            return;
        }
        // One that can fade to a colour is there without one too.
        let slow = lasts(s) > 0;
        if fill & 0xff > 0 || slow {
            self.push(r, clip, fade, What::Box { round, fill });
        }
        // A picture lies on all of it as if it was one line, and each line shows its own part.
        let (own, r) = (r, self.sliced.map_or(r, |[before, all]| [r[0] - before, r[1], all, r[3]]));
        let clip = if self.sliced.is_some() { cross(clip, around(self.now, own)) } else { clip };
        for (n, image) in b.background_image.0.iter().enumerate().rev() {
            if let Image::Gradient(g) = image {
                let (size, x, y, again) = (&b.background_size.0, &b.background_position_x.0, &b.background_position_y.0, &b.background_repeat.0);
                let fit = fit_of(&size[n % size.len()], &x[n % x.len()], &y[n % y.len()], &again[n % again.len()], [r[2], r[3]]);
                for (part, what) in crate::gradients::gradient(s, g, fit, round, r) {
                    self.push(r, cross(clip, around(self.now, part)), fade, what);
                }
            }
            if let Some(what) = self.image(s, image, n, round, [r[2], r[3]]) {
                self.push(r, clip, fade, what);
            }
        }
        let r = own;
        let wide = edges(s);
        if wide.iter().any(|w| *w > 0.0) {
            let l = s.get_border();
            let color = [&l.border_top_color, &l.border_right_color, &l.border_bottom_color, &l.border_left_color].map(|c| rgba(s.resolve_color(c)));
            if color.iter().zip(wide).any(|(c, w)| (c & 0xff > 0 || slow) && w > 0.0) {
                self.push(r, clip, fade, What::Border { round, wide, color });
            }
        }
    }

    fn image(&self, s: &ComputedValues, image: &Image, n: usize, round: [f32; 4], room: [f32; 2]) -> Option<What> {
        let b = s.get_background();
        match image {
            Image::Url(u) => {
                let (size, x, y, repeat) = (&b.background_size.0, &b.background_position_x.0, &b.background_position_y.0, &b.background_repeat.0);
                let fit = fit_of(&size[n % size.len()], &x[n % x.len()], &y[n % y.len()], &repeat[n % repeat.len()], room);
                Some(What::Picture { round, picture: u.url()?.as_str().to_string(), fit })
            }
            _ => None,
        }
    }

    // Its words, or the picture that it is.
    fn front(&mut self, i: usize, fade: f32) {
        (self.now, self.stays, self.with, self.carries, self.curve) = (self.moves[i], self.fixed[i], self.scrolls.held[i], self.carried[i], self.curves[i]);
        let x = &self.b.all[i];
        let (r, mut clip) = (self.rect(i), self.clips[i]);
        let look = x.look.clone();
        if let Inside::Thing(_) = x.what {
            return self.thing(i, fade);
        }
        if let Some(w) = x.marker.clone() {
            self.words(&w, [w.at[0] + r[0], w.at[1] + r[1], w.at[2], w.at[3]], clip, fade, false);
        }
        let Some(laid) = &x.laid else { return };
        if matches!(x.what, Inside::Table(_)) {
            return;
        }
        let b = look.get_box();
        if let Some(s) = self.scrolls.own[i] {
            (self.with, clip) = (self.scrolls.within(i), self.scrolls.rooms[usize::from(s)]);
        } else if b.overflow_x != style::values::computed::Overflow::Visible && x.node.is_some() {
            clip = cross(clip, around(self.now, r));
        }
        let ends = look.get_text().text_overflow.second == style::values::specified::text::TextOverflowSide::Ellipsis || look.get_text().text_overflow.first == style::values::specified::text::TextOverflowSide::Ellipsis;
        let most = crate::lines::most_lines(&look) > 0 || matches!(&x.what, crate::boxes::What::Lines(l) if l.most > 0);
        let (spans, words) = (laid.spans.clone(), laid.words.clone());
        for (i, (n, s)) in spans.iter().enumerate().rev() {
            if let Some(l) = self.looks.look(*n) {
                let long = |all: &[(At, Rect)]| all.iter().filter(|(k, _)| k == n).map(|(_, s)| s[2]).sum::<f32>();
                let (before, all) = (long(&spans[..i]), long(&spans));
                self.sliced = (all > s[2]).then_some([before, all]);
                self.look(&l, [s[0] + r[0], s[1] + r[1], s[2], s[3]], clip, fade);
            }
        }
        self.sliced = None;
        let bottom = r[1] + r[3];
        for w in words {
            let at = [w.at[0] + r[0], w.at[1] + r[1], w.at[2], w.at[3]];
            if most && at[1] + at[3] / 2.0 > bottom {
                continue;
            }
            self.words(&w, at, clip, fade, ends && x.node.is_some());
        }
    }

    pub(crate) fn words(&mut self, w: &Words, at: Rect, clip: Rect, fade: f32, ends: bool) {
        let s = &w.look;
        if w.text.trim().is_empty() || s.get_inherited_box().visibility != Visible {
            return;
        }
        let at_now = around(self.now, at);
        let over = at_now[0] + at_now[2] - clip[0] - clip[2];
        let cut = ends && over > 1.0 && at_now[0] < clip[0] + clip[2];
        let color = rgba(s.resolve_color(&s.get_inherited_text()._webkit_text_fill_color));
        // A line under words goes for everything inside what it was said about.
        let under = self.under(w).map(|c| if c & 0xff == 0 { color } else { c });
        if color & 0xff == 0 {
            return;
        }
        let text = Text { text: w.text.clone(), under, cut, ..said(s, color) };
        self.lasts.resize(self.out.len(), 0);
        self.push(at, clip, fade, What::Text(text));
        self.lasts.resize(self.out.len(), lasts(s).max(self.carries));
    }

    fn under(&self, w: &Words) -> Option<u32> {
        let own = |s: &ComputedValues| s.get_text().text_decoration_line.contains(TextDecorationLine::UNDERLINE).then(|| rgba(s.resolve_color(&s.get_text().text_decoration_color)));
        let mut at = w.node.and_then(|n| self.looks.page.shown_in(n).or(self.looks.page.nodes[n as usize].parent));
        while let Some(n) = at {
            let s = self.looks.look(n)?;
            if let Some(c) = own(&s) {
                return Some(c);
            }
            // It doesn't go into a box of its own in the line.
            if s.get_box().display.outside() != style::values::specified::box_::DisplayOutside::Inline || s.get_box().display.inside() != DisplayInside::Flow {
                return None;
            }
            at = self.looks.page.shown_in(n);
        }
        None
    }
}

// How a look moves a box that's here.
pub(crate) fn moved(look: &ComputedValues, r: Rect) -> Option<Move> {
    use style::values::generics::transform::{Rotate, Scale, Translate};
    let s = look.get_box();
    if s.transform.0.is_empty() && matches!(s.translate, Translate::None) && matches!(s.scale, Scale::None) && matches!(s.rotate, Rotate::None) {
        return None;
    }
    let size = euclid::Rect::new(euclid::Point2D::new(Px::new(0.0), Px::new(0.0)), euclid::Size2D::new(Px::new(r[2]), Px::new(r[3])));
    let mut m = STILL;
    if let Translate::Translate(a, b, _) = &s.translate {
        m = then(m, [1.0, 0.0, 0.0, 1.0, a.resolve(Px::new(r[2])).px(), b.resolve(Px::new(r[3])).px()]);
    }
    if let Rotate::Rotate(a) = &s.rotate {
        let (sin, cos) = a.radians().sin_cos();
        m = then(m, [cos, sin, -sin, cos, 0.0, 0.0]);
    }
    if let Scale::Scale(a, b, _) = &s.scale {
        m = then(m, [*a, 0.0, 0.0, *b, 0.0, 0.0]);
    }
    if let Ok((t, _)) = s.transform.to_transform_3d_matrix(Some(&size)) {
        m = then(m, [t.m11, t.m12, t.m21, t.m22, t.m41, t.m42]);
    }
    let o = &s.transform_origin;
    let at = [r[0] + o.horizontal.resolve(Px::new(r[2])).px(), r[1] + o.vertical.resolve(Px::new(r[3])).px()];
    Some(then([1.0, 0.0, 0.0, 1.0, at[0], at[1]], then(m, [1.0, 0.0, 0.0, 1.0, -at[0], -at[1]])))
}

#[cfg(test)]
pub(crate) mod tests {
    use gryt_core::page_tree::Branch;

    use super::*;
    use crate::boxes::tests::{el, laid, words};

    pub(crate) fn drawn(css: &str, kids: Vec<Branch>) -> Vec<Item> {
        laid(css, kids, |b, looks| page(b, looks, [200.0, 100.0]).items)
    }

    // The colours of the boxes, from the back to the front.
    fn fills(all: &[Item]) -> Vec<u32> {
        all.iter().filter_map(|i| if let What::Box { fill, .. } = i.what { Some(fill) } else { None }).collect()
    }

    fn box_of(id: i64, class: &str, kids: Vec<Branch>) -> Branch {
        el(id as _, "div", class, kids)
    }

    #[test]
    fn the_body_gives_the_whole_page_its_colour() {
        let all = drawn("body{background:#123456}", vec![]);
        assert_eq!((all[0].at, fills(&all)[0]), ([0.0, 0.0, 200.0, 100.0], 0x1234_56ff));
        assert_eq!(fills(&drawn("", vec![])), [0xffff_ffff]);
    }

    #[test]
    fn layers_are_drawn_in_their_order() {
        let css = "div{height:10px} .a{background:#00000a;position:relative;z-index:2} .b{background:#00000b;position:relative} .c{background:#00000c} .d{background:#00000d;position:relative;z-index:-1}";
        let all = drawn(css, vec![box_of(2, "a", vec![]), box_of(3, "b", vec![]), box_of(4, "c", vec![]), box_of(5, "d", vec![])]);
        assert_eq!(fills(&all)[1..], [0xdff, 0xcff, 0xbff, 0xaff]);
    }

    #[test]
    fn a_layer_keeps_what_is_in_it() {
        let css = "div{height:10px} .a{position:relative;z-index:1} .in{background:#00000a;position:relative;z-index:9} .b{background:#00000b;position:relative;z-index:2}";
        let all = drawn(css, vec![box_of(2, "a", vec![box_of(3, "in", vec![])]), box_of(4, "b", vec![])]);
        assert_eq!(fills(&all)[1..], [0xaff, 0xbff]);
    }

    #[test]
    fn what_sticks_out_is_cut_off_unless_it_is_placed_further_out() {
        let css = ".o{overflow:hidden;width:50px;height:20px} .i{background:#00000a;width:90px;height:90px}";
        let all = drawn(css, vec![box_of(2, "o", vec![box_of(3, "i", vec![])])]);
        let seen = cross(all[1].at, all[1].clip);
        assert_eq!(seen, [0.0, 0.0, 50.0, 20.0]);
    }

    #[test]
    fn a_slanted_box_is_slanted() {
        let all = drawn("div{position:relative;width:60px;height:20px} div::before{content:'';position:absolute;top:0;left:0;width:60px;height:20px;background:#d00;transform:skew(-45deg,0)}", vec![el(2, "div", "", vec![])]);
        assert!(all[1].turn.is_some());
    }

    #[test]
    fn a_turn_is_kept_and_a_size_is_a_bigger_box() {
        let css = "div{width:20px;height:10px;background:#00000a} .s{transform:scale(2)} .t{transform:rotate(90deg)} .m{translate:5px 50%}";
        let all = drawn(css, vec![box_of(2, "s", vec![]), box_of(3, "t", vec![]), box_of(4, "m", vec![])]);
        assert_eq!((all[1].at, all[1].turn), ([-10.0, -5.0, 40.0, 20.0], None));
        let t = all[2].turn.unwrap();
        assert!(all[2].at == [0.0, 10.0, 20.0, 10.0] && (t[1] - 1.0).abs() < 1e-5 && t[0].abs() < 1e-5, "{:?}", all[2]);
        assert_eq!((all[3].at, all[3].turn), ([5.0, 25.0, 20.0, 10.0], None));
    }

    #[test]
    fn words_say_how_they_look_and_end_in_dots_when_they_dont_fit() {
        let css = "a{color:#ff0000;text-decoration:underline;font-weight:700} .e{width:20px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}";
        let all = drawn(css, vec![el(2, "p", "", vec![el(3, "a", "", vec![words(4, "owl")])]), box_of(5, "e", vec![words(6, "feathers")])]);
        let said: Vec<&Text> = all.iter().filter_map(|i| if let What::Text(t) = &i.what { Some(t) } else { None }).collect();
        assert_eq!((said[0].text.as_str(), said[0].color, said[0].under, said[0].weight, said[0].cut), ("owl", 0xff00_00ff, Some(0xff00_00ff), 700, false));
        assert_eq!((said[1].text.as_str(), said[1].cut, all.last().unwrap().at[2]), ("feathers", true, 40.0));
    }

    #[test]
    fn a_box_has_its_shadow_colour_gradient_and_border_in_that_order() {
        let css = "div{width:20px;height:10px;border-radius:50%;box-shadow:1px 2px 3px #000;border:1px solid #f00;background:linear-gradient(to right,#000,#fff) #0f0}";
        let all = drawn(css, vec![box_of(2, "", vec![])]);
        let [What::Shadow { x, y, blur, .. }, What::Box { round, fill }, What::Gradient { angle, .. }, What::Border { wide, .. }] = &all[1..].iter().map(|i| i.what.clone()).collect::<Vec<_>>()[..] else { panic!("{all:?}") };
        assert_eq!(([*x, *y, *blur], *fill, *angle, *wide), ([1.0, 2.0, 3.0], 0x00ff_00ff, 90.0, [1.0; 4]));
        assert_eq!(*round, [6.0; 4]);
    }

    #[test]
    fn a_shadow_isnt_seen_through_its_own_box() {
        let all = drawn("div{width:20px;height:10px;box-shadow:0 1px #000}", vec![box_of(2, "", vec![])]);
        let seen: Vec<Rect> = all[1..].iter().map(|i| i.clip).collect();
        assert!(!seen.is_empty() && seen.iter().map(|c| cross(*c, [0.0, 0.0, 20.0, 10.0])).all(|c| c[2] <= 0.0 || c[3] <= 0.0), "{seen:?}");
        assert!(seen.iter().any(|c| cross(*c, [0.0, 10.0, 20.0, 1.0])[3] == 1.0));
    }

    #[test]
    fn nothing_is_drawn_for_what_is_hidden_or_see_through() {
        let css = "div{height:10px;background:#00000a} .h{visibility:hidden} .o{opacity:.5}";
        let all = drawn(css, vec![box_of(2, "h", vec![]), box_of(3, "o", vec![])]);
        assert_eq!((all.len(), all[1].fade), (2, 0.5));
    }

    #[test]
    fn one_that_stays_in_the_window_says_so_and_isnt_cut_off() {
        let css = ".o{overflow:hidden;width:10px;height:10px} .f{position:fixed;top:5px;left:5px;width:50px;height:20px;background:#00000a} .i{background:#00000b;height:5px}";
        let kids = || vec![box_of(2, "o", vec![box_of(3, "f", vec![box_of(4, "i", vec![])])])];
        let all = drawn(css, kids());
        assert_eq!(all[1..].iter().map(|i| (i.at, i.fixed, cross(i.at, i.clip) == i.at)).collect::<Vec<_>>(), [([5.0, 5.0, 50.0, 20.0], true, true), ([5.0, 5.0, 50.0, 5.0], true, true)]);
        let spots = laid(css, kids(), |b, l| spots(b, l, [200.0, 100.0]));
        let of = |id| spots.iter().filter(|s| s.of == id).map(|s| (s.at, s.fixed)).collect::<Vec<_>>();
        assert_eq!((of(2), of(4)), (vec![([0.0, 0.0, 10.0, 10.0], false)], vec![([5.0, 5.0, 50.0, 5.0], true)]));
    }

    #[test]
    fn a_cursor_on_something_changes_it_and_its_style_says_how_slowly() {
        let css = "div{height:10px;transition:background .2s} div:hover{background:#00000a} .k{transition:none} .k:active{background:#00000b} .c{transition:opacity 50ms}";
        let on = |id: i64, class: &str, names: &[&str], kids: Vec<Branch>| {
            let mut b = box_of(id, class, kids);
            if let gryt_core::page_tree::What::Element { attrs, .. } = &mut b.what {
                attrs.extend(names.iter().map(|n| (n.to_string(), String::new())));
            }
            b
        };
        let kids = vec![on(2, "", &[" hover"], vec![]), on(3, "", &[], vec![]), on(4, "k", &[" hover", " active"], vec![]), on(5, "c", &[], vec![el(6, "p", "", vec![words(7, "owl")])])];
        let d = laid(css, kids, |b, l| page(b, l, [200.0, 100.0]));
        assert_eq!(fills(&d.items)[1..], [0xaff, 0, 0xbff, 0], "one that can get a colour is there before it has one");
        assert_eq!(d.lasts, [0, 200, 200, 0, 50, 50], "words go with the box that fades");
    }

    #[test]
    fn a_picture_lies_once_on_a_link_that_goes_over_lines() {
        let css = ".w{width:40px} a{background:url(data:x) right no-repeat}";
        let all = drawn(css, vec![box_of(2, "w", vec![el(3, "a", "", vec![words(4, "owls and crows")])])]);
        let on: Vec<(Rect, Rect)> = all.iter().filter(|i| matches!(i.what, What::Picture { .. })).map(|i| (i.at, cross(i.at, i.clip))).collect();
        // Two lines, and the picture stands at the right end of both together.
        assert_eq!(on.len(), 2, "{on:?}");
        assert!(on.iter().all(|(at, _)| at[2] == on[0].1[2] + on[1].1[2]), "{on:?}");
        assert!(on.iter().any(|(at, seen)| at[0] < 0.0 && seen[0] == 0.0 && at[0] + at[2] == seen[2]), "{on:?}");
    }

    #[test]
    fn a_picture_can_stand_a_bit_in_from_the_right() {
        let all = drawn("div{width:100px;height:20px;background:url(data:x) right 5px center/10px no-repeat}", vec![box_of(2, "", vec![])]);
        let What::Picture { fit, .. } = &all[1].what else { panic!("{all:?}") };
        assert_eq!(fit.lay([0.0, 0.0, 100.0, 20.0], (10.0, 10.0)), [85.0, 5.0, 10.0, 10.0]);
    }

    #[test]
    fn a_round_box_gives_its_corners_to_what_fills_it() {
        let css = ".r{overflow:hidden;border-radius:50%;width:20px;height:20px} .i{height:20px;background:#00000a} .s{height:10px;background:#00000b}";
        let all = drawn(css, vec![box_of(2, "r", vec![box_of(3, "i", vec![])]), box_of(4, "r", vec![box_of(5, "s", vec![]), box_of(6, "", vec![])])]);
        let round = |f: u32| all.iter().find_map(|i| if let What::Box { round, fill } = i.what { (fill == f).then_some(round) } else { None }).unwrap();
        assert_eq!((round(0xaff), round(0xbff)), ([10.0; 4], [5.0, 5.0, 0.0, 0.0]));
    }

    #[test]
    fn what_a_style_cuts_away_is_not_seen() {
        let css = "div{width:50px;height:20px;background:#00000a} .a{position:absolute;clip:rect(1px,1px,1px,1px)} .b{clip-path:inset(5px 10px 0 20%)}";
        let all = drawn(css, vec![box_of(2, "a", vec![words(3, "owl")]), box_of(4, "b", vec![])]);
        assert_eq!(all[1..].iter().map(|i| cross(i.at, i.clip)).collect::<Vec<_>>(), [[10.0, 5.0, 30.0, 15.0]]);
    }
}
