use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::sync::OnceLock;

use icu_segmenter::{LineSegmenter, LineSegmenterBorrowed};
use icu_segmenter::options::{LineBreakOptions, LineBreakWordOption};
use servo_arc::Arc;
use style::computed_values::text_wrap_mode::T as Wrap;
use style::computed_values::white_space_collapse::T as Collapse;
use style::properties::ComputedValues;
use style::values::computed::{LineHeight, Length, OverflowWrap, WordBreak};
use style::values::generics::box_::{BaselineShiftKeyword, GenericBaselineShift};
use style::values::specified::box_::AlignmentBaseline;
use style::values::specified::text::{TextTransform, TextWrapStyle};

use crate::letters::{Letters, Metrics};
use crate::page::At;

// A part of the page that's written in lines, and what it's in.
#[derive(Clone)]
pub struct Span {
    pub node: Option<At>,
    pub style: Arc<ComputedValues>,
    pub inside: Option<usize>,
    pub(crate) font: usize,
    pub(crate) m: Metrics,
    // Above and below the line its letters stand on, with the room that line-height gives.
    pub(crate) up: f32,
    pub(crate) down: f32,
}

pub enum Piece {
    Open(usize),
    Close(usize),
    Text { from: usize, to: usize, span: usize, node: Option<At> },
    // A box in the line, by its number among the boxes.
    Box { span: usize, at: usize },
    NewLine(usize),
}

#[derive(Default)]
pub struct Inline {
    pub text: String,
    pub spans: Vec<Span>,
    pub pieces: Vec<Piece>,
    // How many lines a box around it lets it show. 0 for all.
    pub most: i32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Letter,
    // Hangs out at the end of a line.
    Space,
    Open,
    Close,
    Box,
    NewLine,
}

#[derive(Clone, Copy, Debug)]
struct Item {
    kind: Kind,
    wide: f32,
    span: usize,
    // Which piece it's from.
    piece: usize,
    at: usize,
    end: usize,
    // A new line can start with it.
    cut: bool,
    // Or in the middle of a word, when nothing else helps.
    force: bool,
}

// Words that were measured, for when nothing but the page around them changed.
#[derive(Default)]
pub struct Memory {
    now: RefCell<HashMap<u128, Rc<Known>>>,
    // From the change before. What isn't used for two is forgotten.
    before: HashMap<u128, Rc<Known>>,
}

struct Known {
    items: Vec<Item>,
    // Kept, so no other look can have the same address.
    _looks: Vec<Arc<ComputedValues>>,
}

impl Memory {
    pub fn next(self) -> Memory {
        Memory { now: RefCell::default(), before: self.now.into_inner() }
    }

    fn get(&self, key: u128) -> Option<Rc<Known>> {
        let mut now = self.now.borrow_mut();
        if !now.contains_key(&key) {
            now.insert(key, self.before.get(&key)?.clone());
        }
        now.get(&key).cloned()
    }
}

// Where a line can end in some words, by what their style says about breaking inside one.
fn segmenter(word: WordBreak) -> &'static LineSegmenterBorrowed<'static> {
    static ALL: [OnceLock<LineSegmenterBorrowed<'static>>; 3] = [const { OnceLock::new() }; 3];
    let (i, option) = match word {
        WordBreak::BreakAll => (0, LineBreakWordOption::BreakAll),
        WordBreak::KeepAll => (1, LineBreakWordOption::KeepAll),
        _ => (2, LineBreakWordOption::Normal),
    };
    ALL[i].get_or_init(|| {
        let mut options = LineBreakOptions::default();
        options.word_option = Some(option);
        LineSegmenter::new_auto(options)
    })
}

// How big a box in a line is, and how far down its words stand.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sized {
    pub wide: f32,
    pub tall: f32,
    pub base: f32,
}

// Words on one line that look the same.
#[derive(Clone, Debug)]
pub struct Words {
    // None for those a style made up.
    pub node: Option<At>,
    pub at: [f32; 4],
    pub text: String,
    pub look: Arc<ComputedValues>,
}

const DOTS: &str = "\u{2026}";

#[derive(Debug, Default)]
pub struct Laid {
    pub wide: f32,
    pub tall: f32,
    pub first: Option<f32>,
    pub last: Option<f32>,
    pub lines: usize,
    // Where the text cursor stands in a field, and the other end of what's marked.
    pub caret: Option<[[f32; 4]; 2]>,
    // Left, top, width and height, from where the lines start.
    pub words: Vec<Words>,
    pub spans: Vec<(At, [f32; 4])>,
    pub boxes: Vec<(usize, [f32; 2])>,
}

// The margin on one side of a span, and its padding and border there.
fn side(s: &ComputedValues, left: bool, around: f32) -> (f32, f32) {
    let (m, pad, line) = (s.get_margin(), s.get_padding(), crate::sizes::edges(s));
    let (m, pad, line) = if left { (&m.margin_left, &pad.padding_left, line[3]) } else { (&m.margin_right, &pad.padding_right, line[1]) };
    let m = match m {
        style::values::generics::length::GenericMargin::LengthPercentage(v) => v.resolve(Length::new(around)).px(),
        _ => 0.0,
    };
    (m, pad.0.resolve(Length::new(around)).px() + line)
}

pub fn span(node: Option<At>, style: Arc<ComputedValues>, inside: Option<usize>, letters: &mut dyn Letters) -> Span {
    let f = style.get_font();
    let font = letters.font(f);
    let m = letters.metrics(font);
    let tall = match f.line_height {
        LineHeight::Normal => m.up + m.down + m.gap,
        LineHeight::Number(n) => f.font_size.computed_size().px() * n.0,
        LineHeight::Length(l) => l.0.px(),
    };
    let above = ((tall - m.up - m.down) / 2.0).floor();
    Span { node, inside, font, m, up: m.up + above, down: tall - m.up - above, style }
}

impl Inline {
    pub fn add_text(&mut self, text: &str, span: usize, node: Option<At>) {
        let style = self.spans[span].style.clone();
        let t = style.get_inherited_text();
        let case = t.text_transform;
        let from = self.text.len();
        let keep = t.white_space_collapse;
        // What's before it on the line, and not only the end of a link around that.
        let before = self.pieces.iter().rev().find(|p| !matches!(p, Piece::Open(_) | Piece::Close(_)));
        let mut last = self.text.chars().last().is_none_or(|c| c == ' ' || c == '\n') && !matches!(before, Some(Piece::Box { .. }));
        if matches!(self.pieces.last(), Some(Piece::NewLine(_))) {
            last = true;
        }
        let mut start = true;
        let mut cut = from;
        for c in text.chars() {
            match (keep, c) {
                (Collapse::Collapse, ' ' | '\t' | '\n' | '\r' | '\x0c') => {
                    if !last {
                        self.text.push(' ');
                    }
                    (last, start) = (true, true);
                    continue;
                }
                (Collapse::PreserveBreaks, ' ' | '\t') => {
                    if !last {
                        self.text.push(' ');
                    }
                    (last, start) = (true, true);
                    continue;
                }
                (_, '\r') => continue,
                (_, '\n') => {
                    if keep == Collapse::PreserveBreaks && self.text[cut..].ends_with(' ') {
                        self.text.pop();
                    }
                    self.piece(cut, span, node);
                    self.pieces.push(Piece::NewLine(span));
                    cut = self.text.len();
                    (last, start) = (true, true);
                    continue;
                }
                _ => {}
            }
            last = false;
            if case.contains(TextTransform::UPPERCASE) || (start && case.contains(TextTransform::CAPITALIZE) && c.is_alphanumeric()) {
                self.text.extend(c.to_uppercase());
            } else if case.contains(TextTransform::LOWERCASE) {
                self.text.extend(c.to_lowercase());
            } else {
                self.text.push(c);
            }
            start = start && !c.is_alphanumeric();
        }
        self.piece(cut, span, node);
    }

    fn piece(&mut self, from: usize, span: usize, node: Option<At>) {
        if self.text.len() > from {
            self.pieces.push(Piece::Text { from, to: self.text.len(), span, node });
        }
    }

    // Nothing in it that takes any room.
    pub fn is_blank(&self) -> bool {
        self.text.trim_matches(' ').is_empty() && !self.pieces.iter().any(|p| matches!(p, Piece::Box { .. } | Piece::NewLine(_) | Piece::Open(_)))
    }

    fn measure(&self, letters: &mut dyn Letters, memory: &Memory, around: f32) -> Rc<Known> {
        let key = [0u8, 1].map(|half| {
            let mut h = DefaultHasher::new();
            (half, &self.text).hash(&mut h);
            for p in &self.pieces {
                match p {
                    Piece::Open(s) => (0, *s, 0, 0),
                    Piece::Close(s) => (1, *s, 0, 0),
                    Piece::Text { from, to, span, .. } => (2, *from, *to, *span),
                    Piece::Box { span, .. } => (3, *span, 0, 0),
                    Piece::NewLine(s) => (4, *s, 0, 0),
                }.hash(&mut h);
            }
            self.spans.iter().for_each(|s| (std::ptr::from_ref(&*s.style) as usize, s.font, s.inside).hash(&mut h));
            // Only the edges of what's in the lines can be a part of the room around.
            (self.spans.len() > 1).then_some(around.to_bits()).hash(&mut h);
            u128::from(h.finish())
        });
        let key = key[0] << 64 | key[1];
        if let Some(known) = memory.get(key) {
            return known;
        }
        let known = Rc::new(Known { items: self.measured(letters, around), _looks: self.spans.iter().map(|s| s.style.clone()).collect() });
        memory.now.borrow_mut().insert(key, known.clone());
        known
    }

    fn measured(&self, letters: &mut dyn Letters, around: f32) -> Vec<Item> {
        // Boxes count as a letter of their own when it's decided where lines can break.
        let mut whole = String::new();
        let mut starts: Vec<usize> = vec![];
        for p in &self.pieces {
            starts.push(whole.len());
            match p {
                Piece::Text { from, to, .. } => whole.push_str(&self.text[*from..*to]),
                Piece::Box { .. } => whole.push('\u{fffc}'),
                Piece::NewLine(_) => whole.push('\n'),
                _ => {}
            }
        }
        let cuts: std::collections::HashSet<usize> = segmenter(self.spans[0].style.get_inherited_text().word_break).segment_str(&whole).collect();
        let mut items: Vec<Item> = vec![];
        let may = |span: usize| self.spans[span].style.get_inherited_text().text_wrap_mode == Wrap::Wrap;
        // The spans it's in now, how many of them were around what came before too, and the last of those if that was a space.
        let (mut inside, mut shared, mut blank_in) = (vec![0], 1, None);
        for (piece, (p, base)) in self.pieces.iter().zip(starts).enumerate() {
            // After a space it's the space that says if the line may end, and otherwise what's around both.
            let ends = may(blank_in.unwrap_or(inside[shared - 1]));
            match p {
                Piece::Open(s) | Piece::Close(s) => {
                    let open = matches!(p, Piece::Open(_));
                    let (m, edge) = side(&self.spans[*s].style, open, around);
                    items.push(Item { kind: if open { Kind::Open } else { Kind::Close }, wide: m + edge, span: *s, piece, at: 0, end: 0, cut: false, force: false });
                    if open {
                        inside.push(*s);
                    } else {
                        inside.truncate((inside.len() - 1).max(1));
                        shared = shared.min(inside.len());
                    }
                    continue;
                }
                // How wide it is depends on the lines it's in.
                Piece::Box { span, .. } => items.push(Item { kind: Kind::Box, wide: 0.0, span: *span, piece, at: 0, end: 0, cut: ends, force: false }),
                Piece::NewLine(s) => items.push(Item { kind: Kind::NewLine, wide: 0.0, span: *s, piece, at: 0, end: 0, cut: false, force: false }),
                Piece::Text { from, to, span, .. } => {
                    let text = &self.text[*from..*to];
                    let s = &self.spans[*span];
                    let t = s.style.get_inherited_text();
                    let size = s.style.get_font().font_size.computed_size();
                    let (letter, space) = (t.letter_spacing.0.resolve(size).px(), t.word_spacing.resolve(size).px());
                    let wraps = may(*span);
                    let force = wraps && (t.overflow_wrap != OverflowWrap::Normal || t.word_break == WordBreak::BreakWord);
                    let shaped = letters.shape(s.font, text);
                    for (k, (i, w)) in shaped.iter().copied().enumerate() {
                        let end = from + shaped.get(k + 1).map_or(text.len(), |(n, _)| *n);
                        let c = text[i..].chars().next().unwrap_or(' ');
                        let (blank, tab) = (c == ' ', c == '\t');
                        let hangs = blank && t.white_space_collapse != Collapse::BreakSpaces;
                        let wide = if c == '\u{ad}' { 0.0 } else if tab { letters.shape(s.font, " ").first().map_or(0.0, |(_, w)| *w) * 8.0 } else { w } + letter + if blank || c == '\u{a0}' { space } else { 0.0 };
                        items.push(Item { kind: if hangs { Kind::Space } else { Kind::Letter }, wide, span: *span, piece, at: from + i, end, cut: if i == 0 { ends } else { wraps } && base + i > 0 && cuts.contains(&(base + i)), force });
                    }
                }
            }
            shared = inside.len();
            blank_in = items.last().filter(|i| i.kind == Kind::Space || (i.kind == Kind::Letter && self.text[i.at..].starts_with(' '))).map(|i| i.span);
        }
        // A cut before a word is one before the start of what the word is in.
        for i in (1..items.len()).rev() {
            if items[i].cut && items[i - 1].kind == Kind::Open {
                items[i].cut = false;
                items[i - 1].cut = true;
            }
        }
        items
    }

    fn is_soft(&self, i: &Item) -> bool {
        i.kind == Kind::Letter && self.text[i.at..].starts_with('\u{ad}')
    }

    fn hyphen(&self, letters: &mut dyn Letters, i: &Item) -> f32 {
        self.wide_of(letters, i, "-")
    }

    fn wide_of(&self, letters: &mut dyn Letters, i: &Item, text: &str) -> f32 {
        letters.shape(self.spans[i.span].font, text).iter().map(|g| g.1).sum()
    }

    // Which box it is, for one that stands among the words.
    fn box_at(&self, i: &Item) -> Option<usize> {
        if let (Kind::Box, Piece::Box { at, .. }) = (i.kind, &self.pieces[i.piece]) { Some(*at) } else { None }
    }

    // The widest word, and everything on one line.
    pub fn widths(&self, letters: &mut dyn Letters, memory: &Memory, sized: &dyn Fn(usize) -> Sized, small: bool) -> f32 {
        let known = self.measure(letters, memory, 0.0);
        let wide = |i: &Item| self.box_at(i).map_or(i.wide, |b| sized(b).wide);
        let anywhere = self.spans.first().is_some_and(|s| s.style.get_inherited_text().overflow_wrap == OverflowWrap::Anywhere);
        let (mut best, mut now, mut hang) = (0.0f32, 0.0f32, 0.0f32);
        for i in &known.items {
            if i.kind == Kind::NewLine || (small && (i.cut || (anywhere && i.force))) {
                best = best.max(now);
                (now, hang) = (0.0, 0.0);
            }
            if i.kind == Kind::Space {
                hang += i.wide;
            } else if matches!(i.kind, Kind::Open | Kind::Close) {
                now += i.wide;
            } else {
                now += hang + wide(i);
                hang = 0.0;
            }
        }
        best.max(now)
    }

    // `room` says from where and how wide a line can be that starts this far down.
    pub fn lay(&self, letters: &mut dyn Letters, memory: &Memory, sized: &dyn Fn(usize) -> Sized, room: &mut dyn FnMut(f32, f32) -> (f32, f32, f32), around: f32) -> Laid {
        let out = self.lay_under(f32::INFINITY, letters, memory, sized, room, around);
        // Chromium evens out six lines at most.
        if self.spans[0].style.get_inherited_text().text_wrap_style != TextWrapStyle::Balance || !(2..=6).contains(&out.lines) {
            return out;
        }
        // The narrowest that still gives as many lines.
        let (mut low, mut high) = (0.0, out.wide);
        while high - low > 1.0 {
            let half = (low + high) / 2.0;
            let fits = self.lay_under(half, letters, memory, sized, room, around).lines <= out.lines;
            if fits { high = half } else { low = half }
        }
        Laid { wide: out.wide, ..self.lay_under(high, letters, memory, sized, room, around) }
    }

    // No line goes on past `cap`, and the words still stand in all the room there is.
    fn lay_under(&self, cap: f32, letters: &mut dyn Letters, memory: &Memory, sized: &dyn Fn(usize) -> Sized, room: &mut dyn FnMut(f32, f32) -> (f32, f32, f32), around: f32) -> Laid {
        let known = self.measure(letters, memory, around);
        let items = &known.items;
        let width = |i: &Item| self.box_at(i).map_or(i.wide, |b| sized(b).wide);
        let shifts: Vec<f32> = (0..self.spans.len()).map(|s| self.shift(s)).collect();
        let mut out = Laid::default();
        let root = &self.spans[0];
        let t = root.style.get_inherited_text();
        let indent = t.text_indent.length.resolve(Length::new(around)).px();
        let (mut from, mut y, mut first) = (0, 0.0f32, true);
        let mut ends_at: Vec<f32> = vec![];
        let most = self.most.max(most_lines(&root.style));
        let mut going: Vec<usize> = vec![];
        while from < items.len() {
            // It goes below what floats when there isn't room beside it for all that comes before the first place it can break.
            let whole = items[from..].iter().enumerate().take_while(|(n, i)| *n == 0 || !(i.cut || i.force || matches!(i.kind, Kind::NewLine | Kind::Space)));
            let (x, top, wide) = room(y, whole.map(|(_, i)| width(i)).sum());
            y = top;
            let until = wide.min(cap);
            // How far this line goes.
            let (mut to, mut used, mut hang, mut cut, mut forced) = (from, if first { indent } else { 0.0 }, 0.0f32, None, None);
            let mut ended = false;
            while to < items.len() {
                let i = &items[to];
                if i.kind == Kind::NewLine {
                    to += 1;
                    ended = true;
                    break;
                }
                if to > from && i.cut && (!self.is_soft(&items[to - 1]) || used + self.hyphen(letters, &items[to - 1]) <= until + 0.01) {
                    cut = Some(to);
                }
                if to > from && i.force {
                    forced = Some(to);
                }
                if i.kind == Kind::Space {
                    hang += i.wide;
                // A space at the end of a line hangs out, also when something ends right after it.
                } else if used + width(i) + if matches!(i.kind, Kind::Open | Kind::Close) { 0.0 } else { hang } > until + 0.01 && (cut.is_some() || forced.is_some()) {
                    to = cut.or(forced).unwrap_or(to);
                    break;
                } else if matches!(i.kind, Kind::Open | Kind::Close) {
                    used += i.wide;
                } else {
                    used += hang + width(i);
                    hang = 0.0;
                }
                to += 1;
            }
            let last = to >= items.len();
            let mut line = &items[from..to];
            // The last line that shows ends with dots when there's more, and lets go of the letters they need.
            let mut dots = 0.0;
            if !last && most > 0 && ends_at.len() + 1 == most as usize
                && let Some(i) = line.iter().rev().find(|i| i.kind == Kind::Letter)
            {
                dots = self.wide_of(letters, i, DOTS);
                let mut sum = if first { indent } else { 0.0 };
                let fits = line.iter().take_while(|i| { sum += width(i); sum + dots <= wide + 0.01 }).count();
                let end = line[..fits].iter().rposition(|i| i.kind != Kind::Space && i.kind != Kind::NewLine).map_or(0, |n| n + 1);
                line = &line[..end.max(1)];
            }
            // The spaces at the end hang out, and take no room.
            let used: f32 = {
                let n = line.iter().rposition(|i| matches!(i.kind, Kind::Letter | Kind::Box)).map_or(0, |n| n + 1);
                line.iter().enumerate().filter(|(k, i)| *k < n || i.kind != Kind::Space).map(|(_, i)| width(i)).sum::<f32>() + dots + if first { indent } else { 0.0 }
            };
            let empty = !ended && line.iter().all(|i| matches!(i.kind, Kind::Space) || (matches!(i.kind, Kind::Open | Kind::Close) && i.wide == 0.0));
            if empty {
                line = &[];
            }
            use style::values::specified::text::TextAlignKeyword as A;
            let free = (wide - used).max(0.0);
            let rtl = root.style.writing_mode.contains(style::logical_geometry::WritingMode::RTL);
            let start = match t.text_align {
                A::Center | A::MozCenter => free / 2.0,
                A::Right | A::MozRight => free,
                A::End if !rtl => free,
                A::Start | A::Justify if rtl => free,
                _ => 0.0,
            };
            let gaps = line.iter().rposition(|i| matches!(i.kind, Kind::Letter | Kind::Box)).map_or(0, |n| line[..n].iter().filter(|i| i.kind == Kind::Space).count());
            let stretch = if t.text_align == A::Justify && !last && !ended && dots == 0.0 && gaps > 0 { free / gaps as f32 } else { 0.0 };
            if empty {
                break;
            }
            // How tall it is: the block's own letters, and everything in it.
            let (mut up, mut down) = (root.up, root.down);
            let mut ends: Vec<(usize, bool)> = vec![];
            let shift = |s: usize| shifts[s];
            for i in line {
                match i.kind {
                    Kind::Box => {
                        let Some(b) = self.box_at(i) else { continue };
                        let z = sized(b);
                        let v = self.stand(i.span, z);
                        match v {
                            Stand::At(d) => (up, down) = (up.max(z.base - d), down.max(z.tall - z.base + d)),
                            Stand::Top => ends.push((b, true)),
                            Stand::Bottom => ends.push((b, false)),
                        }
                    }
                    Kind::NewLine => {}
                    _ => {
                        let s = &self.spans[i.span];
                        let d = shift(i.span);
                        (up, down) = (up.max(s.up - d), down.max(s.down + d));
                    }
                }
            }
            for (b, top) in &ends {
                let z = sized(*b);
                if z.tall > up + down {
                    if *top { down = z.tall - up } else { up = z.tall - down }
                }
            }
            let base = y + up;
            let mut at = x + start + if first { indent } else { 0.0 };
            // What was opened on a line before goes on here.
            let mut open: Vec<(usize, f32)> = going.iter().map(|s| (*s, at)).collect();
            let close = |s: usize, a: f32, b: f32, out: &mut Laid| {
                let sp = &self.spans[s];
                if let Some(n) = sp.node {
                    let (pad, line) = (sp.style.get_padding(), crate::sizes::edges(&sp.style));
                    let over = pad.padding_top.0.resolve(Length::new(around)).px() + line[0];
                    let under = pad.padding_bottom.0.resolve(Length::new(around)).px() + line[2];
                    let d = shift(s);
                    out.spans.push((n, [a, base + d - sp.m.up - over, b - a, sp.m.up + sp.m.down + over + under]));
                }
            };
            let end = line.iter().rposition(|i| matches!(i.kind, Kind::Letter | Kind::Box)).map_or(0, |n| n + 1);
            let mut word: Option<(usize, usize, f32, f32, usize, usize)> = None;
            for (k, i) in line.iter().enumerate() {
                let wide = match i.kind {
                    Kind::Space if k >= end => 0.0,
                    Kind::Space => i.wide + stretch,
                    _ => width(i),
                };
                let text = matches!(i.kind, Kind::Letter | Kind::Space).then_some(i.piece);
                if let Some(w) = word.take_if(|w| text != Some(w.0) || i.span != w.1) {
                    self.word(w, base, &mut out);
                }
                if let Some(n) = text {
                    let w = word.get_or_insert((n, i.span, at, at, i.at, i.at));
                    // Spaces that hang out at the end aren't drawn.
                    if k < end {
                        (w.3, w.5) = (at + wide, i.end);
                    }
                }
                match i.kind {
                    Kind::Open => open.push((i.span, at + side(&self.spans[i.span].style, true, around).0)),
                    Kind::Close => {
                        if let Some((s, a)) = open.pop() {
                            close(s, a, at + wide - side(&self.spans[s].style, false, around).0, &mut out);
                        }
                    }
                    Kind::Box => {
                        let Some(b) = self.box_at(i) else { continue };
                        let z = sized(b);
                        let top = match self.stand(i.span, z) {
                            Stand::At(d) => base + d - z.base,
                            Stand::Top => y,
                            Stand::Bottom => y + up + down - z.tall,
                        };
                        out.boxes.push((b, [at, top]));
                    }
                    _ => {}
                }
                at += wide;
            }
            if let Some(w) = word {
                self.word(w, base, &mut out);
                // A word that's broken where its writer said it may be gets a hyphen there.
                if let (false, Some(i), Some(w)) = (last, line[..end].last().filter(|i| self.is_soft(i)), out.words.last_mut()) {
                    w.text = format!("{}-", w.text.trim_end_matches('\u{ad}')).into();
                    w.at[2] += self.hyphen(letters, i);
                }
                if let (true, Some(w)) = (dots > 0.0, out.words.last_mut()) {
                    w.text = format!("{}{DOTS}", w.text).into();
                    w.at[2] += dots;
                }
            }
            going = open.iter().map(|(s, _)| *s).collect();
            open.into_iter().rev().for_each(|(s, a)| close(s, a, at, &mut out));
            out.first.get_or_insert(base);
            out.last = Some(base);
            out.wide = out.wide.max(used);
            y += up + down;
            ends_at.push(y);
            (from, first) = (to, false);
        }
        // The lines after the last one that's wanted are still there, and take no room.
        out.lines = ends_at.len();
        out.tall = if most > 0 { ends_at.get(most as usize - 1).copied().unwrap_or(y) } else { y };
        self.trim(&mut out);
        out
    }

    // `text-box-trim` cuts the room above the first line's letters and below the last one's.
    fn trim(&self, out: &mut Laid) {
        use style::values::specified::text::{TextBoxEdge, TextBoxTrim, TextEdgeKeyword as K};
        let root = &self.spans[0];
        let how = root.style.get_text().text_box_trim;
        let TextBoxEdge::TextEdge(edge) = &root.style.get_inherited_text().text_box_edge else { return };
        let (Some(first), Some(last)) = (out.first, out.last) else { return };
        if how.contains(TextBoxTrim::TRIM_END) {
            out.tall = last + if edge.under == K::Alphabetic { 0.0 } else { root.m.down };
        }
        if how.contains(TextBoxTrim::TRIM_START) {
            let up = match edge.over {
                K::Cap => root.m.cap,
                K::Ex => root.m.x,
                _ => root.m.up,
            };
            let by = first - up;
            out.tall -= by;
            (out.first, out.last) = (Some(up), Some(last - by));
            out.words.iter_mut().for_each(|w| w.at[1] -= by);
            out.spans.iter_mut().for_each(|(_, r)| r[1] -= by);
            out.boxes.iter_mut().for_each(|(_, p)| p[1] -= by);
        }
    }

    fn word(&self, (piece, s, a, b, from, to): (usize, usize, f32, f32, usize, usize), base: f32, out: &mut Laid) {
        let node = if let Piece::Text { node, .. } = &self.pieces[piece] { *node } else { None };
        let sp = &self.spans[s];
        let at = [a, base + self.shift(s) - sp.m.up, b - a, sp.m.up + sp.m.down];
        out.words.push(Words { node, at, text: self.text[from..to].into(), look: sp.style.clone() });
    }

    // How far below the line's own base this one's letters stand.
    fn shift(&self, s: usize) -> f32 {
        let Some(p) = self.spans[s].inside else { return 0.0 };
        let (own, out) = (&self.spans[s], &self.spans[p]);
        let size = out.style.get_font().font_size.computed_size().px();
        let b = own.style.get_box();
        let by = match &b.baseline_shift {
            GenericBaselineShift::Keyword(BaselineShiftKeyword::Sub) => size / 5.0 + 1.0,
            GenericBaselineShift::Keyword(BaselineShiftKeyword::Super) => -(size / 3.0 + 1.0),
            GenericBaselineShift::Keyword(_) => 0.0,
            GenericBaselineShift::Length(v) => -v.resolve(Length::new(own.up + own.down)).px(),
        };
        let to = match b.alignment_baseline {
            AlignmentBaseline::Middle => -out.m.x / 2.0 + (own.up - own.down) / 2.0,
            AlignmentBaseline::TextTop => own.up - out.m.up,
            AlignmentBaseline::TextBottom => out.m.down - own.down,
            _ => 0.0,
        };
        self.shift(p) + by + to
    }

    fn stand(&self, s: usize, z: Sized) -> Stand {
        // `s` is the span made for the box itself, so what it's in is one out.
        let own = &self.spans[s];
        let Some(p) = own.inside else { return Stand::At(0.0) };
        let out = &self.spans[p];
        let b = own.style.get_box();
        let size = out.style.get_font().font_size.computed_size().px();
        let by = match &b.baseline_shift {
            GenericBaselineShift::Keyword(BaselineShiftKeyword::Top) => return Stand::Top,
            GenericBaselineShift::Keyword(BaselineShiftKeyword::Bottom) => return Stand::Bottom,
            GenericBaselineShift::Keyword(BaselineShiftKeyword::Sub) => size / 5.0 + 1.0,
            GenericBaselineShift::Keyword(BaselineShiftKeyword::Super) => -(size / 3.0 + 1.0),
            GenericBaselineShift::Keyword(_) => 0.0,
            GenericBaselineShift::Length(v) => -v.resolve(Length::new(own.up + own.down)).px(),
        };
        let to = match b.alignment_baseline {
            AlignmentBaseline::Middle => -out.m.x / 2.0 - z.tall / 2.0 + z.base,
            AlignmentBaseline::TextTop => z.base - out.m.up,
            AlignmentBaseline::TextBottom => out.m.down - z.tall + z.base,
            _ => 0.0,
        };
        Stand::At(self.shift(p) + by + to)
    }
}

enum Stand {
    At(f32),
    Top,
    Bottom,
}

// How many lines a box shows at most, in the old way that every browser knows. 0 for all.
pub fn most_lines(look: &ComputedValues) -> i32 {
    let b = look.get_box();
    match &b.line_clamp.max_lines.lines {
        style::values::generics::Optional::Some(n) if b.display.inside() == style::values::specified::box_::DisplayInside::WebkitBox => n.0,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::letters::Square;
    use crate::looks::tests::look_of;

    // Every letter is 5 wide, and a line is 10 tall.
    const FONT: &str = "font:10px/1 x;";

    struct Text {
        lines: Inline,
        letters: Square,
    }

    fn text(css: &str) -> Text {
        let mut letters = Square::new();
        let root = span(None, look_of(&format!("{FONT}{css}")), None, &mut letters);
        Text { lines: Inline { spans: vec![root], ..Default::default() }, letters }
    }

    impl Text {
        fn say(mut self, t: &str) -> Text {
            self.lines.add_text(t, 0, Some(0));
            self
        }

        fn within(mut self, css: &str, t: &str) -> Text {
            self.lines.spans.push(span(Some(1), look_of(&format!("{FONT}{css}")), Some(0), &mut self.letters));
            let me = self.lines.spans.len() - 1;
            self.lines.pieces.push(Piece::Open(me));
            self.lines.add_text(t, me, Some(1));
            self.lines.pieces.push(Piece::Close(me));
            self
        }

        fn lay(&mut self, wide: f32) -> Laid {
            self.lines.lay(&mut self.letters, &Memory::default(), &|_| Sized::default(), &mut |y, _| (0.0, y, wide), wide)
        }
    }

    // What's on each line, and where it starts.
    fn said(l: &Laid) -> Vec<(&str, f32, f32)> {
        l.words.iter().map(|w| (w.text.as_str(), w.at[0], w.at[1])).collect()
    }

    #[test]
    fn a_line_breaks_between_words_and_drops_the_space() {
        let l = text("").say("  two \n  small   owls ").lay(50.0);
        assert_eq!(said(&l), [("two small", 0.0, 0.0), ("owls", 0.0, 10.0)]);
        assert_eq!((l.wide, l.tall, l.first, l.last), (45.0, 20.0, Some(7.5), Some(17.5)));
        assert_eq!(text("white-space:nowrap").say("two small owls").lay(50.0).words.len(), 1);
        assert_eq!(said(&text("white-space:pre").say("a\n  b").lay(50.0)), [("a", 0.0, 0.0), ("  b", 0.0, 10.0)]);
    }

    #[test]
    fn a_word_that_is_too_long_only_breaks_when_it_may() {
        assert_eq!(text("").say("feathers").lay(20.0).words.len(), 1);
        assert_eq!(said(&text("overflow-wrap:anywhere").say("feathers").lay(20.0)), [("feat", 0.0, 0.0), ("hers", 0.0, 10.0)]);
    }

    #[test]
    fn words_stand_where_the_site_wants_them() {
        assert_eq!(said(&text("text-align:center").say("owl").lay(55.0)), [("owl", 20.0, 0.0)]);
        assert_eq!(said(&text("text-align:right;text-indent:10px").say("owl").lay(55.0)), [("owl", 40.0, 0.0)]);
        let l = text("text-align:justify").say("a b c dddd").lay(35.0);
        assert_eq!((l.words[0].at[2], l.words[1].at[2]), (35.0, 20.0));
    }

    #[test]
    fn a_part_of_a_line_has_room_around_it_and_can_stand_higher() {
        let l = text("").say("ab").within("margin-left:3px;padding:0 2px;border-left:1px solid", "cd").say("e").lay(100.0);
        assert_eq!((said(&l), l.spans[0]), (vec![("ab", 0.0, 0.0), ("cd", 16.0, 0.0), ("e", 28.0, 0.0)], (1, [13.0, 0.0, 15.0, 10.0])));
        let l = text("").say("x").within("vertical-align:4px", "2").lay(100.0);
        assert_eq!((said(&l), l.tall), (vec![("x", 0.0, 4.0), ("2", 5.0, 0.0)], 14.0));
    }

    #[test]
    fn a_word_broken_where_it_may_be_gets_a_hyphen() {
        assert_eq!(said(&text("").say("lær\u{ad}produkter").lay(50.0)), [("lær-", 0.0, 0.0), ("produkter", 0.0, 10.0)]);
        assert_eq!(said(&text("").say("a owl\u{ad}let").lay(25.0)), [("a", 0.0, 0.0), ("owl-", 0.0, 10.0), ("let", 0.0, 20.0)], "the hyphen has to fit too");
        assert_eq!(text("").say("owl\u{ad}").lay(50.0).words[0].at[2], 15.0);
    }

    #[test]
    fn balanced_lines_are_about_as_long() {
        let css = "text-wrap:balance";
        assert_eq!(said(&text("").say("one two six ten a").lay(75.0)), [("one two six ten", 0.0, 0.0), ("a", 0.0, 10.0)]);
        assert_eq!(said(&text(css).say("one two six ten a").lay(75.0)), [("one two", 0.0, 0.0), ("six ten a", 0.0, 10.0)]);
        assert_eq!(said(&text(&format!("{css};text-align:center")).say("owls owl").lay(30.0)), [("owls", 5.0, 0.0), ("owl", 7.5, 10.0)]);
        assert_eq!(said(&text(css).say("one line").lay(75.0)), [("one line", 0.0, 0.0)]);
    }

    #[test]
    fn the_last_line_that_shows_ends_with_dots() {
        let css = "display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2";
        let l = text(css).say("one two six ten owl").lay(35.0);
        assert_eq!((said(&l)[1].0, l.words[1].at[2], l.tall), ("six te\u{2026}", 35.0, 20.0));
        assert_eq!(said(&text(css).say("one two six").lay(35.0))[1].0, "six", "nothing is hidden");
    }

    #[test]
    fn it_knows_how_narrow_and_how_wide_it_can_be() {
        let mut t = text("").say("two small owls");
        let mut widths = |small| t.lines.widths(&mut t.letters, &Memory::default(), &|_| Sized::default(), small);
        assert_eq!((widths(true), widths(false)), (25.0, 70.0));
    }

    #[test]
    fn room_above_the_letters_can_be_cut_off() {
        let l = text("line-height:30px;text-box:trim-both cap alphabetic").say("owl").lay(100.0);
        assert_eq!((l.tall, l.words[0].at[1], l.first), (6.25, -1.25, Some(6.25)));
    }
}
