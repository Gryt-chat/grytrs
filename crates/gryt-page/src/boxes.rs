use std::collections::HashMap;

use gryt_core::page_tree::{Id, Space};
use servo_arc::Arc;
use style::properties::ComputedValues;
use style::selector_parser::PseudoElement;
use style::values::computed::Float;
use style::values::specified::box_::{ContainerType, DisplayInside, DisplayOutside};
use taffy::prelude::*;
use taffy::{MaybeResolve, ResolveOrZero};
use taffy::style::{BoxGenerationMode, Contain, ContainingBlockClaims, CoreStyle, Direction, FlexboxItemStyle, Overflow};
use taffy::tree::{Cache, OofCandidates, OofPositioningArea, Layout, LayoutInput, LayoutOutput, RunMode, SizingMode};
use taffy::{BlockContext, CacheTree, LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer, compute_block_layout, compute_cached_layout, compute_flexbox_layout, compute_grid_layout, compute_hidden_layout, compute_leaf_layout, compute_oof_layout, compute_root_layout};

use crate::letters::Letters;
use crate::lines::{Inline, Laid, Piece, Sized, Span, span, Words};
use crate::looks::Looks;
use crate::page::{At, Kind};
use crate::sizes;
use crate::table::{Cell, Row, Table};

const THINGS: [&str; 12] = ["audio", "canvas", "embed", "iframe", "img", "input", "meter", "object", "progress", "select", "textarea", "video"];

pub enum What {
    Box,
    Lines(Box<Inline>),
    Table(Box<Table>),
    // Something with a size of its own, like a picture.
    Thing([f32; 2]),
}

pub struct Bx {
    pub node: Option<At>,
    pub what: What,
    pub laid: Option<Laid>,
    // The dot or number in front of an item in a list.
    pub marker: Option<Words>,
    // Where its first line stands, for a flex or a grid.
    first: Option<f32>,
    pub layout: Layout,
    // How far it's moved from there, by a box that has scrolled or that has columns.
    pub shift: [f32; 2],
    // The box its place is counted from.
    pub up: Option<usize>,
    pub look: Arc<ComputedValues>,
    pub style: Style,
    pub kids: Vec<NodeId>,
    cache: Cache,
}

impl Bx {
    // Not one made for loose words, which has the look of the box around it.
    pub fn is_own(&self) -> bool {
        self.node.is_some() || self.look.is_pseudo_style()
    }
}

pub struct Boxes<'a> {
    pub all: Vec<Bx>,
    pub(crate) looks: &'a Looks,
    pub(crate) letters: &'a mut dyn Letters,
    pub(crate) natural: &'a HashMap<Id, [f32; 2]>,
    // Made-up words that count something, known before anything is laid out.
    numbers: crate::counters::Said,
}

// SAFETY: as in `sizes::calc`. Every box keeps its look for as long as it's there.
pub(crate) fn calc(p: *const (), around: f32) -> f32 {
    unsafe { sizes::calc(p, around) }
}

// The boxes of a block while they're being made: lines become one each time a block comes between.
struct Flow {
    out: Vec<usize>,
    now: Inline,
    before: Vec<usize>,
    after: Vec<usize>,
    open: usize,
}

impl Flow {
    fn new(root: Span) -> Flow {
        Flow { out: vec![], now: Inline { spans: vec![root], ..Default::default() }, before: vec![], after: vec![], open: 0 }
    }
}

impl<'a> Boxes<'a> {
    pub fn new(looks: &'a Looks, letters: &'a mut dyn Letters, natural: &'a HashMap<Id, [f32; 2]>) -> Boxes<'a> {
        let mut b = Boxes { all: vec![], looks, letters, natural, numbers: Default::default() };
        if let Some(root) = looks.page.kids(0).find(|k| looks.page.element(*k).is_some()) {
            b.numbers = crate::counters::all(looks, root);
            b.make(root);
        }
        b
    }

    fn push(&mut self, node: Option<At>, look: Arc<ComputedValues>, style: Style, what: What, kids: Vec<usize>) -> usize {
        let me = self.all.len();
        kids.iter().for_each(|k| self.all[*k].up = Some(me));
        if let What::Lines(l) = &what {
            l.pieces.iter().for_each(|p| if let Piece::Box { at, .. } = p { self.all[*at].up = Some(me) });
        }
        self.all.push(Bx { node, look, style, what, laid: None, marker: None, first: None, layout: Layout::new(), shift: [0.0; 2], up: None, kids: kids.into_iter().map(NodeId::from).collect(), cache: Cache::new() });
        me
    }

    fn make(&mut self, at: At) -> Option<usize> {
        let look = self.looks.look(at)?;
        let e = self.looks.page.element(at)?;
        let mut style = sizes::of(&look);
        let thing = (e.what == Space::Html && THINGS.contains(&&**e.name)) || (e.what == Space::Svg && &*e.name == "svg");
        if thing {
            let (size, ratio) = self.own_size(at, &look);
            style.item_is_replaced = true;
            if style.aspect_ratio.is_none() {
                style.aspect_ratio = ratio;
            }
            // Taffy takes the shape into account for a limit too, so one that says nothing new would limit the other side.
            let p = look.get_position();
            let part = |w: &style::values::computed::Size| if let style::values::computed::Size::LengthPercentage(l) = w { l.0.to_percentage().map(|p| p.0) } else { None };
            let most = |w: &style::values::computed::MaxSize| if let style::values::computed::MaxSize::LengthPercentage(l) = w { l.0.to_percentage().map(|p| p.0) } else { None };
            if part(&p.width).zip(most(&p.max_width)).is_some_and(|(w, m)| w <= m) {
                style.max_size.width = LengthPercentageAuto::auto();
            }
            if part(&p.height).zip(most(&p.max_height)).is_some_and(|(h, m)| h <= m) {
                style.max_size.height = LengthPercentageAuto::auto();
            }
            if style.position.is_out_of_flow() && !style.size.width.is_auto() && !style.size.height.is_auto() {
                style.aspect_ratio = None;
            }
            // A drawing that only says its shape is as wide as there's room for.
            if e.what == Space::Svg && ratio.is_some() && style.size.width.is_auto() && style.size.height.is_auto() {
                style.size.width = percent(1.0);
            }
            return Some(self.push(Some(at), look, style, What::Thing(size), vec![]));
        }
        Some(match look.get_box().display.inside() {
            DisplayInside::Flex | DisplayInside::Grid => {
                let mut kids = vec![];
                self.items(at, &look, &mut kids);
                let order = |b: &Self, k: usize| b.all[k].look.get_position().order;
                if kids.iter().any(|k| order(self, *k) != 0) {
                    kids.sort_by_key(|k| if self.all[*k].node.is_some() { order(self, *k) } else { 0 });
                }
                self.push(Some(at), look, style, What::Box, kids)
            }
            DisplayInside::Table => self.table(at, look, style),
            _ => {
                // What's on a button stands in the middle of it.
                if e.what == Space::Html && e.is("button") {
                    style.align_content = taffy::style::AlignContent::CENTER;
                }
                self.block(at, look, style)
            }
        })
    }

    fn pseudo(&self, at: At, which: PseudoElement) -> Option<(Arc<ComputedValues>, String)> {
        let look = self.looks.pseudo(at, which)?;
        let said = self.numbers.get(&(at, which == PseudoElement::After)).cloned();
        let text = said.or_else(|| crate::counters::text(&look, &|_| vec![]))?;
        (look.get_box().display.inside() != DisplayInside::None).then_some((look, text))
    }

    // A ::before or an ::after as a box of its own.
    fn made_up(&mut self, look: Arc<ComputedValues>, text: &str) -> usize {
        let mut lines = Inline { spans: vec![span(None, look.clone(), None, self.letters)], ..Default::default() };
        lines.add_text(text, 0, None);
        let mut style = sizes::of(&look);
        // An empty table is how many sites get under what floats, and it does that as any other block.
        let blank = text.trim().is_empty() && look.get_box().display.inside() == DisplayInside::Table;
        if blank {
            (style.display, style.item_is_table) = (Display::Block, false);
        }
        let what = if blank || text.is_empty() { What::Box } else { What::Lines(Box::new(lines)) };
        self.push(None, look, style, what, vec![])
    }

    // Each child of a flex or a grid, with words on their own in a box without a name.
    fn items(&mut self, host: At, look: &Arc<ComputedValues>, out: &mut Vec<usize>) {
        if let Some((l, t)) = self.pseudo(host, PseudoElement::Before) {
            out.push(self.made_up(l, &t));
        }
        for kid in self.looks.page.shows(host) {
            match &self.looks.page.nodes[kid as usize].kind {
                Kind::Text(t) if !t.trim().is_empty() => {
                    let mut lines = Inline { spans: vec![span(None, look.clone(), None, self.letters)], ..Default::default() };
                    lines.add_text(t, 0, Some(kid));
                    out.push(self.nameless(look.clone(), lines));
                }
                Kind::Element(_) => match self.looks.look(kid) {
                    Some(l) if l.get_box().display.is_contents() => self.items(kid, &l, out),
                    Some(l) if !l.get_box().display.is_none() => out.extend(self.make(kid)),
                    _ => {}
                },
                _ => {}
            }
        }
        if let Some((l, t)) = self.pseudo(host, PseudoElement::After) {
            out.push(self.made_up(l, &t));
        }
    }

    fn nameless(&mut self, look: Arc<ComputedValues>, lines: Inline) -> usize {
        let style = Style { display: Display::Block, ..Style::DEFAULT };
        self.push(None, look, style, What::Lines(Box::new(lines)), vec![])
    }

    fn block(&mut self, at: At, look: Arc<ComputedValues>, style: Style) -> usize {
        let root = span(None, look.clone(), None, self.letters);
        let mut flow = Flow::new(root);
        self.gather(at, &mut flow, 0);
        if flow.out.is_empty() && flow.before.is_empty() && flow.after.is_empty() {
            let what = if flow.now.is_blank() { What::Box } else { What::Lines(Box::new(flow.now)) };
            return self.push(Some(at), look, style, what, vec![]);
        }
        self.finish(&mut flow, &look);
        // shortcut: the limit goes for the words of an only child, until lines are counted over many.
        let most = crate::lines::most_lines(&look);
        if most > 0 && let [k] = flow.out[..] && let What::Lines(l) = &mut self.all[k].what {
            l.most = most;
        }
        self.push(Some(at), look, style, What::Box, flow.out)
    }

    fn finish(&mut self, flow: &mut Flow, look: &Arc<ComputedValues>) {
        flow.out.append(&mut flow.before);
        let keep = if flow.open == 0 { vec![flow.now.spans[0].clone()] } else { flow.now.spans.clone() };
        let lines = std::mem::replace(&mut flow.now, Inline { spans: keep, ..Default::default() });
        if !lines.is_blank() {
            let b = self.nameless(look.clone(), lines);
            flow.out.push(b);
        }
        flow.out.append(&mut flow.after);
    }

    fn gather(&mut self, host: At, flow: &mut Flow, inside: usize) {
        let look = self.looks.look(host).filter(|l| l.get_box().display.is_list_item());
        if let Some(t) = look.and_then(|l| self.marker(host, &l, style::computed_values::list_style_position::T::Inside)) {
            flow.now.add_text(&format!("{t} "), inside, None);
        }
        if let Some((l, t)) = self.pseudo(host, PseudoElement::Before) {
            self.gather_made_up(l, &t, flow, inside);
        }
        let mut loose: Vec<At> = vec![];
        for kid in self.looks.page.shows(host) {
            let part = self.looks.look(kid).filter(|l| is_table_part(l));
            if part.is_some() {
                loose.push(kid);
                continue;
            }
            if !loose.is_empty() && !matches!(&self.looks.page.nodes[kid as usize].kind, Kind::Hidden) && !matches!(&self.looks.page.nodes[kid as usize].kind, Kind::Text(t) if t.trim().is_empty()) {
                self.gather_loose(&mut loose, flow);
            }
            match &self.looks.page.nodes[kid as usize].kind {
                Kind::Text(t) => flow.now.add_text(t, inside, Some(kid)),
                Kind::Element(e) => {
                    let Some(l) = self.looks.look(kid) else { continue };
                    let b = l.get_box();
                    if b.display.is_none() {
                        continue;
                    }
                    if e.is("br") {
                        flow.now.pieces.push(Piece::NewLine(inside));
                        continue;
                    }
                    if b.display.is_contents() {
                        flow.now.spans.push(span(None, l.clone(), Some(inside), self.letters));
                        let me = flow.now.spans.len() - 1;
                        flow.open += 1;
                        self.gather(kid, flow, me);
                        flow.open -= 1;
                        continue;
                    }
                    let out_of_flow = b.position.is_absolutely_positioned();
                    if out_of_flow || b.float != Float::None {
                        if let Some(k) = self.make(kid) {
                            if out_of_flow { flow.after.push(k) } else { flow.before.push(k) }
                        }
                        continue;
                    }
                    let svg = e.what == Space::Svg;
                    let plain = b.display.outside() == DisplayOutside::Inline && b.display.inside() == DisplayInside::Flow && !svg;
                    let thing = e.what == Space::Html && (THINGS.contains(&&**e.name) || e.is("button"));
                    if plain && !thing {
                        flow.now.spans.push(span(Some(kid), l.clone(), Some(inside), self.letters));
                        let me = flow.now.spans.len() - 1;
                        flow.now.pieces.push(Piece::Open(me));
                        flow.open += 1;
                        self.gather(kid, flow, me);
                        flow.open -= 1;
                        flow.now.pieces.push(Piece::Close(me));
                    } else if b.display.outside() == DisplayOutside::Inline {
                        let Some(k) = self.make(kid) else { continue };
                        flow.now.spans.push(span(None, l.clone(), Some(inside), self.letters));
                        let me = flow.now.spans.len() - 1;
                        flow.now.pieces.push(Piece::Box { span: me, at: k });
                    } else {
                        let root = flow.now.spans[0].style.clone();
                        self.finish(flow, &root);
                        let Some(k) = self.make(kid) else { continue };
                        // A button doesn't take all the room there is, as other boxes do.
                        if thing && e.is("button") && self.all[k].style.size.width.is_auto() {
                            self.all[k].style.size.width = Dimension::fit_content();
                        }
                        flow.out.push(k);
                    }
                }
                _ => {}
            }
        }
        self.gather_loose(&mut loose, flow);
        if let Some((l, t)) = self.pseudo(host, PseudoElement::After) {
            self.gather_made_up(l, &t, flow, inside);
        }
    }

    fn gather_loose(&mut self, loose: &mut Vec<At>, flow: &mut Flow) {
        if loose.is_empty() {
            return;
        }
        let root = flow.now.spans[0].style.clone();
        self.finish(flow, &root);
        let t = self.loose(loose, &root);
        flow.out.push(t);
        loose.clear();
    }

    fn gather_made_up(&mut self, l: Arc<ComputedValues>, text: &str, flow: &mut Flow, inside: usize) {
        let b = l.get_box();
        if b.position.is_absolutely_positioned() {
            let k = self.made_up(l, text);
            flow.after.push(k);
        } else if b.float != Float::None {
            let k = self.made_up(l, text);
            flow.before.push(k);
        } else if b.display.outside() != DisplayOutside::Inline {
            let root = flow.now.spans[0].style.clone();
            self.finish(flow, &root);
            let k = self.made_up(l, text);
            flow.out.push(k);
        } else if b.display.inside() == DisplayInside::Flow {
            flow.now.spans.push(span(None, l, Some(inside), self.letters));
            let me = flow.now.spans.len() - 1;
            flow.now.pieces.push(Piece::Open(me));
            flow.now.add_text(text, me, None);
            flow.now.pieces.push(Piece::Close(me));
        } else {
            let k = self.made_up(l.clone(), text);
            flow.now.spans.push(span(None, l, Some(inside), self.letters));
            let me = flow.now.spans.len() - 1;
            flow.now.pieces.push(Piece::Box { span: me, at: k });
        }
    }

    fn table(&mut self, at: At, look: Arc<ComputedValues>, mut style: Style) -> usize {
        let t = look.get_inherited_table();
        let apart = t.border_collapse == style::computed_values::border_collapse::T::Separate;
        let gap = if apart { [t.border_spacing.0.width().px(), t.border_spacing.0.height().px()] } else { [0.0, 0.0] };
        let fixed = look.get_table().table_layout == style::computed_values::table_layout::T::Fixed && !style.size.width.is_auto();
        let mut table = Table { gap, fixed, ..Default::default() };
        let kids = self.looks.page.shows(at);
        self.fill(&mut table, &kids);
        if !apart {
            self.collapse(&mut table, &mut style);
            style.padding = Rect { left: length(0.0), right: length(0.0), top: length(0.0), bottom: length(0.0) };
        }
        style.item_is_table = true;
        self.close_table(Some(at), look, style, table)
    }

    fn close_table(&mut self, at: Option<At>, look: Arc<ComputedValues>, style: Style, table: Table) -> usize {
        let parts: Vec<usize> = table.cells.iter().map(|c| c.at).chain(table.captions.iter().copied()).collect();
        let me = self.push(at, look, style, What::Table(Box::new(table)), vec![]);
        parts.iter().for_each(|k| self.all[*k].up = Some(me));
        me
    }

    // Rows or cells that aren't in a table get one around them.
    fn loose(&mut self, kids: &[At], look: &Arc<ComputedValues>) -> usize {
        let t = look.get_inherited_table();
        let apart = t.border_collapse == style::computed_values::border_collapse::T::Separate;
        let gap = if apart { [t.border_spacing.0.width().px(), t.border_spacing.0.height().px()] } else { [0.0, 0.0] };
        let mut table = Table { gap, ..Default::default() };
        self.fill(&mut table, kids);
        let style = Style { display: Display::Block, item_is_table: true, ..Style::DEFAULT };
        self.close_table(None, look.clone(), style, table)
    }

    fn fill(&mut self, table: &mut Table, kids: &[At]) {
        // Heads come first and feet last, wherever they're written.
        let mut rows: Vec<(u8, Option<At>, Option<At>, Vec<At>)> = vec![];
        let mut bare: Vec<At> = vec![];
        for n in kids {
            let Some(l) = self.looks.look(*n) else { continue };
            let d = l.get_box().display;
            if d.is_none() {
                continue;
            }
            match (d.outside(), d.inside()) {
                (DisplayOutside::TableCaption, _) => table.captions.extend(self.make(*n)),
                (_, DisplayInside::TableRow) => rows.push((1, Some(*n), None, self.looks.page.shows(*n))),
                (_, i @ (DisplayInside::TableRowGroup | DisplayInside::TableHeaderGroup | DisplayInside::TableFooterGroup)) => {
                    let when = match i { DisplayInside::TableHeaderGroup => 0, DisplayInside::TableFooterGroup => 2, _ => 1 };
                    let mut other = vec![];
                    for r in self.looks.page.shows(*n) {
                        let Some(l) = self.looks.look(r) else { continue };
                        match l.get_box().display.inside() {
                            DisplayInside::None => {}
                            DisplayInside::TableRow => rows.push((when, Some(r), Some(*n), self.looks.page.shows(r))),
                            _ => other.push(r),
                        }
                    }
                    if !other.is_empty() {
                        rows.push((when, None, Some(*n), other));
                    }
                }
                (_, DisplayInside::TableColumn | DisplayInside::TableColumnGroup) => {}
                _ => bare.push(*n),
            }
        }
        if !bare.is_empty() {
            rows.push((1, None, None, bare));
        }
        rows.sort_by_key(|r| r.0);
        let count = rows.len();
        let mut taken: std::collections::HashSet<(usize, usize)> = Default::default();
        for (r, (_, node, group, cells)) in rows.into_iter().enumerate() {
            let tall = node.and_then(|n| self.looks.look(n)).and_then(|l| sizes::of(&l).size.height.into_option()).unwrap_or(0.0);
            table.rows.push(Row { node, group, tall });
            let mut c = 0;
            for cell in cells {
                let Some(l) = self.looks.look(cell) else { continue };
                if l.get_box().display.is_none() {
                    continue;
                }
                while taken.contains(&(r, c)) {
                    c += 1;
                }
                let e = self.looks.page.element(cell).unwrap();
                let n = |name| e.attr(name).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                let real = l.get_box().display.inside() == DisplayInside::TableCell;
                let (cs, rs) = if real { (n("colspan").clamp(1, 1000), match n("rowspan") { 0 => count - r, n => n.min(count - r) }) } else { (1, 1) };
                for a in r..r + rs {
                    taken.extend((c..c + cs).map(|b| (a, b)));
                }
                use style::values::generics::box_::{BaselineShiftKeyword as S, GenericBaselineShift as G};
                use style::values::specified::box_::AlignmentBaseline as A;
                let b = l.get_box();
                let stand = match (&b.baseline_shift, b.alignment_baseline) {
                    (G::Keyword(S::Bottom), _) => 2,
                    (_, A::Middle) => 1,
                    _ => 0,
                };
                let k = if real {
                    let mut style = sizes::of(&l);
                    style.display = Display::FlowRoot;
                    style.margin = Rect { left: length(0.0), right: length(0.0), top: length(0.0), bottom: length(0.0) };
                    self.block(cell, l, style)
                } else {
                    let Some(k) = self.make(cell) else { continue };
                    k
                };
                table.cells.push(Cell { at: k, row: r, col: c, rows: rs, cols: cs, stand });
                c += cs;
                table.cols = table.cols.max(c);
            }
        }
    }

    // Two borders that meet are one, as thick as the thickest. Each side has half of it.
    fn collapse(&mut self, table: &mut Table, style: &mut Style) {
        let px = |v: taffy::style::LengthPercentage| Dimension::from(v).into_option().unwrap_or(0.0);
        let own: Vec<[f32; 4]> = table.cells.iter().map(|c| { let b = &self.all[c.at].style.border; [b.top, b.right, b.bottom, b.left].map(px) }).collect();
        let round = [style.border.top, style.border.right, style.border.bottom, style.border.left].map(px);
        let mut place = std::collections::HashMap::new();
        for (i, c) in table.cells.iter().enumerate() {
            for r in c.row..c.row + c.rows {
                for k in c.col..c.col + c.cols {
                    place.insert((r, k), i);
                }
            }
        }
        let mut outer = round;
        for (i, c) in table.cells.iter().enumerate() {
            let near = |r: Option<usize>, k: Option<usize>, side: usize| r.zip(k).and_then(|at| place.get(&at)).map(|j| own[*j][side]);
            let rows = c.row..c.row + c.rows;
            let cols = c.col..c.col + c.cols;
            let most = |it: &mut dyn Iterator<Item = Option<f32>>, edge: bool, own: f32, round: f32| it.flatten().fold(own, f32::max).max(if edge { round } else { 0.0 });
            let top = most(&mut cols.clone().map(|k| near(c.row.checked_sub(1), Some(k), 2)), c.row == 0, own[i][0], round[0]);
            let bottom = most(&mut cols.clone().map(|k| near(Some(rows.end), Some(k), 0)), rows.end >= table.rows.len(), own[i][2], round[2]);
            let left = most(&mut rows.clone().map(|r| near(Some(r), c.col.checked_sub(1), 1)), c.col == 0, own[i][3], round[3]);
            let right = most(&mut rows.clone().map(|r| near(Some(r), Some(cols.end), 3)), cols.end >= table.cols, own[i][1], round[1]);
            if c.row == 0 { outer[0] = outer[0].max(top) }
            if rows.end >= table.rows.len() { outer[2] = outer[2].max(bottom) }
            if c.col == 0 { outer[3] = outer[3].max(left) }
            if cols.end >= table.cols { outer[1] = outer[1].max(right) }
            self.all[c.at].style.border = Rect { left: length(left / 2.0), right: length(right / 2.0), top: length(top / 2.0), bottom: length(bottom / 2.0) };
        }
        style.border = Rect { left: length(outer[3] / 2.0), right: length(outer[1] / 2.0), top: length(outer[0] / 2.0), bottom: length(outer[2] / 2.0) };
    }

    // How much room Chromium has given the scrollbars of some boxes: below, and beside.
    pub fn give_bars(&mut self, all: &HashMap<Id, [f32; 2]>) {
        for b in self.all.iter_mut().filter(|_| !all.is_empty()) {
            let Some([below, beside]) = b.node.and_then(|n| all.get(&self.looks.page.nodes[n as usize].id)) else { continue };
            b.style.scrollbar_width = below.max(*beside);
            // A way that has none is still cut off there.
            let way = |room: &f32, o: Overflow| if *room <= 0.0 && o == Overflow::Scroll { Overflow::Hidden } else { o };
            b.style.overflow = taffy::geometry::Point { x: way(below, b.style.overflow.x), y: way(beside, b.style.overflow.y) };
        }
    }

    // Something taken out of a line stands where the line would have had it, so in the middle when the words do.
    fn lean(&mut self) {
        // shortcut: goes by what it is, as a style's first display isn't kept.
        const IN_LINES: [&str; 16] = ["a", "b", "button", "canvas", "em", "i", "iframe", "img", "input", "label", "select", "small", "span", "strong", "svg", "video"];
        let page = &self.looks.page;
        let of_node: HashMap<At, usize> = self.all.iter().enumerate().filter_map(|(i, b)| Some((b.node?, i))).collect();
        let mut all = vec![];
        for (i, b) in self.all.iter().enumerate().filter(|(_, b)| b.style.position.is_out_of_flow() && b.style.inset.left.is_auto() && b.style.inset.right.is_auto()) {
            let Some(at) = b.node.filter(|n| page.element(*n).is_some_and(|e| IN_LINES.contains(&&**e.name))) else { continue };
            let Some(home) = page.shown_in(at).and_then(|p| of_node.get(&p)).map(|u| &self.all[*u]) else { continue };
            if !matches!(home.style.display, Display::Block | Display::FlowRoot) {
                continue;
            }
            use style::values::specified::text::TextAlignKeyword as T;
            let part = match home.look.get_inherited_text().text_align {
                T::Center | T::MozCenter => 0.5,
                T::Right | T::End | T::MozRight => 1.0,
                _ => continue,
            };
            all.push((i, home.layout.content_box_width() * part));
        }
        all.into_iter().for_each(|(i, x)| self.all[i].shift[0] += x);
    }

    // Boxes that the site's own code has scrolled, once everything is laid out.
    pub fn slide(&mut self, all: &HashMap<Id, [f32; 2]>) {
        if all.is_empty() {
            return;
        }
        for i in 0..self.all.len() {
            let on = |u: usize| self.all[u].node.and_then(|n| all.get(&self.looks.page.nodes[n as usize].id)).copied();
            let (up, own) = (self.all[i].up.and_then(on), on(i));
            if let Some([x, y]) = up {
                let s = &mut self.all[i].shift;
                *s = [s[0] - x, s[1] - y];
            }
            // Words right in it, and not in a box of their own.
            if let Some([x, y]) = own && let Some(l) = &mut self.all[i].laid {
                l.words.iter_mut().map(|w| &mut w.at).chain(l.spans.iter_mut().map(|s| &mut s.1)).for_each(|r| (r[0], r[1]) = (r[0] - x, r[1] - y));
            }
        }
    }

    pub fn lay_out(&mut self, size: [f32; 2]) {
        let Some(root) = self.all.len().checked_sub(1) else { return };
        compute_root_layout(self, NodeId::from(root), Size { width: AvailableSpace::Definite(size[0]), height: AvailableSpace::Definite(size[1]) });
        (0..=root).for_each(|i| self.fill_field(i));
        (0..=root).for_each(|i| self.mark(i));
        self.lean();
    }

    // The words a field shows when nothing is written in it, the ones on a button, and the one that's chosen.
    fn fill_field(&mut self, i: usize) {
        let Some(at) = self.all[i].node else { return };
        let page = &self.looks.page;
        let Some(e) = page.element(at).filter(|e| e.what == Space::Html && matches!(self.all[i].what, What::Thing(_))) else { return };
        let kind = Self::kind_of(e);
        let (text, look) = match &**e.name {
            "input" if ["submit", "reset", "button"].contains(&&*kind) => (self.said(at, e), Some(self.all[i].look.clone())),
            "input" if ["checkbox", "radio", "range", "color", "image", "file", "hidden"].contains(&&*kind) => return,
            "input" | "textarea" => match e.attr(" value").filter(|v| !v.is_empty()) {
                // Spaces count in a field, also two after each other.
                Some(v) => (if e.is("input") { v.replace(' ', "\u{a0}") } else { v.to_string() }, Some(self.all[i].look.clone())),
                None => (e.attr("placeholder").unwrap_or_default().to_string(), self.looks.placeholder(at)),
            },
            "select" => (self.said(at, e), Some(self.all[i].look.clone())),
            _ => return,
        };
        // A cursor can stand where there are no words.
        let Some(look) = look.filter(|_| !text.trim().is_empty() || e.attr(" caret").is_some()) else { return };
        let mut lines = Inline { spans: vec![span(None, look.clone(), None, self.letters)], ..Default::default() };
        lines.add_text(&text, 0, Some(at));
        let l = self.all[i].layout;
        let wide = l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right;
        let many = e.is("textarea");
        let laid = lines.lay(self.letters, &self.looks.lines, &|_| Sized::default(), &mut |y, _| (0.0, y, if many { wide } else { 1e6 }), wide);
        let tall = l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom;
        let down = l.padding.top + l.border.top + if many { 0.0 } else { (tall - laid.tall) / 2.0 };
        let button = e.is("input") && ["submit", "reset", "button"].contains(&&*kind);
        let gone: Vec<f32> = e.attr(" gone").unwrap_or_default().split(' ').filter_map(|n| n.parse().ok()).collect();
        let (left, mut up) = (gone.first().copied().unwrap_or(0.0), gone.get(1).copied().unwrap_or(0.0));
        let marked = e.attr(" caret").filter(|_| !button).map(|c| { let mut n = c.split(' ').map(|n| n.parse::<usize>().unwrap_or(0)); let from = n.next().unwrap_or(0); [n.next().unwrap_or(from), from] });
        // What's typed before the page has it is kept in sight, as the browser will do.
        if let Some(ends) = marked.filter(|_| many && e.attr(" typed").is_some()) {
            let at = self.caret(&text, ends[0], &laid.words, [0.0, 0.0], &look);
            up = up.min(at[1]).max(at[1] + at[3] - tall).max(0.0);
        }
        let (from_left, from_top) = (l.padding.left + l.border.left - left, down - up);
        let words: Vec<_> = laid.words.into_iter().map(|mut w| {
            let over = if button { ((wide - w.at[2]) / 2.0).max(0.0) } else { 0.0 };
            w.at[0] = from_left + over;
            w.at[1] += from_top;
            w
        }).collect();
        let caret = marked.map(|ends| ends.map(|n| self.caret(&text, n, &words, [from_left, from_top], &look)));
        self.all[i].laid = Some(Laid { words, caret, ..Default::default() });
    }

    // Before letter number `n`, in words that are laid out in lines.
    fn caret(&mut self, text: &str, n: usize, words: &[crate::lines::Words], start: [f32; 2], look: &Arc<ComputedValues>) -> [f32; 4] {
        let s = span(None, look.clone(), None, self.letters);
        let tall = s.up + s.down;
        let upto = text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
        let (mut seen, mut at) = (0, [start[0], start[1], 1.5, tall]);
        for w in words {
            let Some(from) = text[seen..].find(&*w.text).map(|i| seen + i).filter(|f| *f <= upto) else { break };
            seen = from + w.text.len();
            let part = &w.text[..upto.min(seen) - from];
            at = [w.at[0] + self.letters.shape(s.font, part).iter().map(|(_, w)| w).sum::<f32>(), w.at[1], 1.5, w.at[3]];
        }
        // Each new line that has no words yet.
        let empty = text[seen.min(upto)..upto].matches('\n').count();
        if empty > 0 { [start[0], at[1] + tall * empty as f32, 1.5, at[3]] } else { at }
    }

    // The insides of the boxes that a style can ask the size of.
    pub fn rooms(&self) -> Vec<(At, [f32; 2])> {
        let asked = self.all.iter().filter(|b| b.look.get_box().container_type.intersects(ContainerType::SIZE | ContainerType::INLINE_SIZE));
        asked.filter_map(|b| {
            let (l, s) = (&b.layout, |a: f32, c: f32, d: f32| (a - c - d).max(0.0));
            let (x, y) = (l.padding.left + l.padding.right, l.padding.top + l.padding.bottom);
            Some((b.node?, [s(l.size.width, x, l.border.left + l.border.right), s(l.size.height, y, l.border.top + l.border.bottom)]))
        })
        .collect()
    }

    // Where a box is on the page.
    pub fn place(&self, mut i: usize) -> [f32; 2] {
        let mut at = [0.0, 0.0];
        loop {
            let b = &self.all[i];
            at = [at[0] + b.layout.location.x + b.shift[0], at[1] + b.layout.location.y + b.shift[1]];
            match b.up {
                Some(up) => i = up,
                None => return at,
            }
        }
    }

    fn lines(&mut self, me: usize, lines: Box<Inline>, inputs: LayoutInput, mut floats: Option<&mut BlockContext<'_>>) -> (LayoutOutput, Box<Inline>) {
        let style = std::mem::replace(&mut self.all[me].style, Style::DEFAULT);
        let around = inputs.parent_size.width;
        let fix = |v: taffy::style::LengthPercentage| -> f32 { Dimension::from(v).maybe_resolve(around, calc).unwrap_or(0.0) };
        let (left, top) = (fix(style.padding.left) + fix(style.border.left), fix(style.padding.top) + fix(style.border.top));
        let right = fix(style.padding.right) + fix(style.border.right);
        let whole = inputs.run_mode == RunMode::PerformLayout;
        // How tall it is inside, when that's known, for what's as tall as a part of it.
        let nameless = self.all[me].node.is_none() && style.size.height.is_auto();
        let said = inputs.known_dimensions.height.or(inputs.parent_size.height.filter(|_| nameless)).or_else(|| style.size.height.maybe_resolve(inputs.parent_size.height, calc).map(|h| if style.box_sizing == BoxSizing::BorderBox { h } else { h + top + fix(style.padding.bottom) + fix(style.border.bottom) }));
        let tall = said.map(|h| (h - top - fix(style.padding.bottom) - fix(style.border.bottom)).max(0.0));
        let boxes: Vec<usize> = lines.pieces.iter().filter_map(|p| if let Piece::Box { at, .. } = p { Some(*at) } else { None }).collect();
        let mut done: Option<Laid> = None;
        let mut lost: HashMap<usize, OofCandidates> = HashMap::new();
        // Otherwise it's as wide as its words, when they fit.
        let exact = inputs.known_dimensions.width.is_some() || (inputs.sizing_mode == SizingMode::InherentSize && style.size.width.maybe_resolve(around, calc).is_some());
        // Words stand in all the room that a box takes, also when it has to be wider than they are.
        let least = style.min_size.width.maybe_resolve(around, calc).map_or(0.0, |w| if style.box_sizing == BoxSizing::BorderBox { w - left - right } else { w });
        let mut out = compute_leaf_layout(inputs, &style, calc, |_, room| {
            let mut sized: HashMap<usize, Sized> = HashMap::new();
            let mut fill = |b: &mut Self, sized: &mut HashMap<usize, Sized>, space: AvailableSpace, mode: RunMode| {
                for k in &boxes {
                    let (size, oof) = b.atom(*k, space, tall, mode);
                    sized.insert(*k, size);
                    if mode == RunMode::PerformLayout {
                        lost.insert(*k, oof);
                    }
                }
            };
            let wide = match room.width {
                AvailableSpace::MinContent => {
                    fill(self, &mut sized, AvailableSpace::MinContent, RunMode::ComputeSize);
                    lines.widths(self.letters, &self.looks.lines, &|k| sized[&k], true)
                }
                AvailableSpace::MaxContent => {
                    fill(self, &mut sized, AvailableSpace::MaxContent, RunMode::ComputeSize);
                    lines.widths(self.letters, &self.looks.lines, &|k| sized[&k], false)
                }
                AvailableSpace::Definite(w) if exact => w,
                AvailableSpace::Definite(w) => {
                    fill(self, &mut sized, AvailableSpace::MaxContent, RunMode::ComputeSize);
                    lines.widths(self.letters, &self.looks.lines, &|k| sized[&k], false).min(w)
                }
            };
            let wide = if exact { wide } else { wide.max(least) };
            fill(self, &mut sized, AvailableSpace::Definite(wide), RunMode::PerformLayout);
            let ctx = floats.as_deref_mut();
            let mut slot = |y: f32, need: f32| -> (f32, f32, f32) {
                let Some(c) = ctx.as_ref().filter(|c| c.has_active_floats(y + top)) else { return (0.0, y, wide) };
                let mut s = c.find_content_slot(y + top, taffy::style::Clear::None, None);
                while s.width - left - right < need && let Some(id) = s.segment_id {
                    let next = c.find_content_slot(y + top, taffy::style::Clear::None, Some(id));
                    if next.segment_id == s.segment_id {
                        break;
                    }
                    s = next;
                    // Taffy 0.15 doesn't say how far down it is to where nothing floats any more.
                    if s.segment_id.is_none() {
                        let (mut from, mut to) = (y + top, y + top + 1e6);
                        while to - from > 0.005 && (from + to) / 2.0 > from {
                            let mid = (from + to) / 2.0;
                            if c.has_active_floats(mid) { from = mid } else { to = mid }
                        }
                        s.y = to;
                    }
                }
                let x = (s.x - left).max(0.0);
                (x, s.y - top, (s.x + s.width - left).min(wide) - x)
            };
            let laid = lines.lay(self.letters, &self.looks.lines, &|k| sized[&k], &mut slot, wide);
            let size = Size { width: wide.max(laid.wide), height: laid.tall };
            done = Some(laid);
            size
        });
        if let Some(laid) = done {
            let free = out.size.height - top - fix(style.padding.bottom) - fix(style.border.bottom) - laid.tall;
            let top = if style.align_content == taffy::style::AlignContent::CENTER { top + free.max(0.0) / 2.0 } else { top };
            out.baselines = taffy::tree::Baselines { first: laid.first.map(|b| b + top), last: laid.last.map(|b| b + top) };
            if whole {
                for (k, [x, y]) in &laid.boxes {
                    let m = self.margins(*k, around);
                    let to = taffy::geometry::Point { x: left + x + m[3], y: top + y + m[0] };
                    self.all[*k].layout.location = to;
                    if let Some(mut l) = lost.remove(k) {
                        l.translate(to);
                        out.oof_candidates.append(&mut l);
                    }
                }
                self.all[me].laid = Some(Laid {
                    words: laid.words.into_iter().map(|w| crate::lines::Words { at: [w.at[0] + left, w.at[1] + top, w.at[2], w.at[3]], ..w }).collect(),
                    first: laid.first.map(|b| b + top),
                    last: laid.last.map(|b| b + top),
                    spans: laid.spans.into_iter().map(|(n, r)| (n, [r[0] + left, r[1] + top, r[2], r[3]])).collect(),
                    ..laid
                });
            }
        }
        self.all[me].style = style;
        (out, lines)
    }

    pub fn style(&self, k: usize) -> &Style {
        &self.all[k].style
    }

    pub fn put(&mut self, k: usize, at: [f32; 2], size: Size<f32>) {
        let l = &mut self.all[k].layout;
        (l.location, l.size) = (taffy::geometry::Point { x: at[0], y: at[1] }, size);
    }

    // Makes what's in a cell stand lower, by the room above it.
    pub fn push_down(&mut self, k: usize, by: f32, around: Option<f32>) {
        let pad = Dimension::from(sizes::padding_top(&self.all[k].look)).maybe_resolve(around, calc).unwrap_or(0.0);
        self.all[k].style.padding.top = length(pad + by);
    }

    // Top, right, bottom and left.
    pub fn margins(&self, k: usize, around: Option<f32>) -> [f32; 4] {
        let m = &self.all[k].style.margin;
        [m.top, m.right, m.bottom, m.left].map(|v| v.resolve_to_option(around.unwrap_or(0.0), calc).unwrap_or(0.0))
    }

    fn atom(&mut self, k: usize, space: AvailableSpace, tall: Option<f32>, mode: RunMode) -> (Sized, OofCandidates) {
        let around = space.into_option();
        let m = self.margins(k, around);
        let input = LayoutInput {
            run_mode: mode,
            sizing_mode: SizingMode::InherentSize,
            axis: taffy::tree::RequestedAxis::Both,
            known_dimensions: Size::NONE,
            known_dimensions_are_definite: Size { width: false, height: false },
            parent_size: Size { width: around, height: tall },
            available_space: Size { width: space.map_definite_value(|w| (w - m[1] - m[3]).max(0.0)), height: AvailableSpace::MaxContent },
            vertical_margins_are_collapsible: Line::FALSE,
        };
        let mut input = input;
        if mode == RunMode::PerformLayout && self.all[k].style.size.width.is_auto() && matches!(self.all[k].what, What::Box) {
            let fits = self.hugged(k, input, input.available_space.width.into_option());
            (input.known_dimensions.width, input.known_dimensions_are_definite.width) = (Some(fits), true);
        }
        let mut out = self.compute_child_layout(NodeId::from(k), input);
        if mode == RunMode::PerformLayout {
            self.all[k].layout.size = out.size;
            // Taffy only tells these to boxes that it places itself.
            let (s, all) = (&self.all[k].style, Size { width: around, height: around });
            let (padding, border) = (s.padding.resolve_or_zero(all, calc), s.border.resolve_or_zero(all, calc));
            (self.all[k].layout.padding, self.all[k].layout.border) = (padding, border);
        }
        let visible = self.all[k].style.overflow.y == Overflow::Visible;
        let b = &self.all[k];
        let inside = match b.style.display {
            Display::Flex | Display::Grid => out.baselines.first,
            _ if visible => self.last_base(k).or(out.baselines.first),
            _ => None,
        };
        let size = Sized { wide: out.size.width + m[1] + m[3], tall: out.size.height + m[0] + m[2], base: inside.map_or(out.size.height + m[2], |b| b) + m[0] };
        (size, out.oof_candidates.take())
    }

    // Where the last line in it stands, from its top. Only known once it's laid out.
    fn last_base(&self, k: usize) -> Option<f32> {
        let b = &self.all[k];
        if let Some(l) = b.laid.as_ref().and_then(|l| l.last) {
            return Some(l);
        }
        let kids = b.kids.iter().rev().map(|n| usize::from(*n)).filter(|n| !self.all[*n].style.position.is_out_of_flow() && self.all[*n].style.float == taffy::style::Float::None);
        match b.style.display {
            Display::Block | Display::FlowRoot => kids.filter_map(|n| Some(self.last_base(n)? + self.all[n].layout.location.y)).next(),
            _ => b.first,
        }
    }

    // How wide a box is with everything that floats in it side by side. Taffy only counts the widest of them.
    fn beside(&mut self, me: usize) -> f32 {
        use taffy::style::{Clear, Float as Side};
        let kids: Vec<usize> = self.all[me].kids.iter().map(|k| usize::from(*k)).filter(|k| !self.all[*k].style.position.is_out_of_flow()).collect();
        if !kids.iter().any(|k| self.all[*k].style.float != Side::None) {
            return 0.0;
        }
        let (mut most, mut now) = (0.0f32, 0.0);
        for k in kids {
            let (side, clear) = (self.all[k].style.float, self.all[k].style.clear);
            if clear != Clear::None {
                now = 0.0;
            }
            let wide = self.atom(k, AvailableSpace::MaxContent, None, RunMode::ComputeSize).0.wide;
            most = most.max(now + wide);
            now = if side == Side::None { 0.0 } else { now + wide };
        }
        let s = &self.all[me].style;
        let edge = |v: taffy::style::LengthPercentage| Dimension::from(v).into_option().unwrap_or(0.0);
        let own = match s.size.width.into_option() {
            Some(_) => return 0.0,
            None => [s.padding.left, s.padding.right, s.border.left, s.border.right].map(edge).iter().sum::<f32>(),
        };
        let limit = Dimension::from(s.max_size.width).into_option().unwrap_or(f32::INFINITY);
        (most + own).min(limit)
    }

    // As wide as what's in it, but no wider than there's room for, when that can be.
    fn hugged(&mut self, k: usize, input: LayoutInput, room: Option<f32>) -> f32 {
        let mut wide = |space| self.compute_child_layout(NodeId::from(k), LayoutInput { run_mode: RunMode::ComputeSize, axis: taffy::tree::RequestedAxis::Horizontal, available_space: Size { width: space, height: AvailableSpace::MaxContent }, ..input }).size.width;
        let most = wide(AvailableSpace::MaxContent);
        match room {
            Some(r) if most > r => wide(AvailableSpace::MinContent).max(r).min(most),
            _ => most,
        }
    }

    // A row is as wide as all that's in it, also when its items say they start from nothing and grow. Taffy goes by what they start from.
    fn row(&mut self, me: usize, mut inputs: LayoutInput) -> LayoutOutput {
        let id = NodeId::from(me);
        // Once it's known how wide it gets, a part of that is a real width for what's in it.
        let room = inputs.available_space.width.into_option();
        if inputs.known_dimensions.width.is_none() && (room.is_some() || inputs.run_mode == RunMode::PerformLayout) {
            inputs.known_dimensions.width = Some(self.hugged(me, inputs, room));
        }
        inputs.known_dimensions_are_definite.width = inputs.known_dimensions.width.is_some();
        let across = matches!(self.all[me].style.flex_direction, FlexDirection::Row | FlexDirection::RowReverse);
        let by_itself = inputs.known_dimensions.width.is_none();
        if !across || !by_itself {
            return compute_flexbox_layout(self, id, inputs);
        }
        let grows = |b: &Bx| b.style.flex_grow > 0.0 && b.style.size.width.is_auto() && !b.style.flex_basis.is_auto();
        let kids: Vec<usize> = self.all[me].kids.iter().map(|k| usize::from(*k)).filter(|k| grows(&self.all[*k])).collect();
        let was: Vec<Dimension> = kids.iter().map(|k| std::mem::replace(&mut self.all[*k].style.flex_basis, Dimension::auto())).collect();
        let out = compute_flexbox_layout(self, id, inputs);
        kids.iter().zip(was).for_each(|(k, b)| self.all[*k].style.flex_basis = b);
        out
    }

    // A box that has a shape and was given its width is as tall as that makes it, or as what's in it. Taffy only does this for a width of its own.
    fn shape(&mut self, me: usize, inputs: &mut LayoutInput) {
        if matches!(self.all[me].what, What::Thing(_)) {
            return self.shrink(me, inputs);
        }
        let s = &self.all[me].style;
        let (Some(ratio), Some(wide), None) = (s.aspect_ratio, inputs.known_dimensions.width, inputs.known_dimensions.height) else { return };
        if !s.size.height.is_auto() {
            return;
        }
        let all = Size { width: inputs.parent_size.width, height: inputs.parent_size.width };
        let edges = s.padding.resolve_or_zero(all, calc) + s.border.resolve_or_zero(all, calc);
        let (across, down) = if s.box_sizing == BoxSizing::BorderBox { (0.0, 0.0) } else { (edges.left + edges.right, edges.top + edges.bottom) };
        let tall = (wide - across).max(0.0) / ratio + down;
        let free = s.min_size.height.is_auto() && s.overflow.y == Overflow::Visible;
        let most = s.max_size.height.maybe_resolve(inputs.parent_size.height, calc).unwrap_or(f32::INFINITY);
        let least = s.min_size.height.maybe_resolve(inputs.parent_size.height, calc).unwrap_or(0.0);
        let own = if free {
            self.all[me].style.aspect_ratio = None;
            let own = self.compute_child_layout(NodeId::from(me), LayoutInput { run_mode: RunMode::ComputeSize, axis: taffy::tree::RequestedAxis::Both, ..*inputs }).size.height;
            self.all[me].style.aspect_ratio = Some(ratio);
            // That was without its shape, and mustn't be taken for how big it is.
            self.cache_clear(NodeId::from(me));
            own
        } else {
            0.0
        };
        inputs.known_dimensions.height = Some(tall.min(most).max(least).max(own));
        inputs.known_dimensions_are_definite.height = true;
    }

    // A picture with a width of its own that there's no room for is as tall as its shape makes it then. Taffy keeps the height from before.
    fn shrink(&self, me: usize, inputs: &mut LayoutInput) {
        let s = &self.all[me].style;
        let around = Size { width: inputs.parent_size.width, height: inputs.parent_size.width };
        let edges = s.padding.resolve_or_zero(around, calc) + s.border.resolve_or_zero(around, calc);
        let (across, down) = if s.box_sizing == BoxSizing::BorderBox { (0.0, 0.0) } else { (edges.left + edges.right, edges.top + edges.bottom) };
        let (Some(ratio), Some(own)) = (s.aspect_ratio, s.size.width.maybe_resolve(around.width, calc)) else { return };
        let limit = |v: f32, least: LengthPercentageAuto, most: LengthPercentageAuto, of: Option<f32>| v.min(most.maybe_resolve(of, calc).unwrap_or(f32::INFINITY)).max(least.maybe_resolve(of, calc).unwrap_or(0.0));
        let wide = inputs.known_dimensions.width.map_or_else(|| limit(own, s.min_size.width, s.max_size.width, around.width), |w| w - across);
        let was = own / ratio + down;
        if !s.size.height.is_auto() || wide >= own || inputs.known_dimensions.height.is_some_and(|h| (h - was).abs() > 0.1) {
            return;
        }
        let tall = limit((wide / ratio).max(0.0), s.min_size.height, s.max_size.height, inputs.parent_size.height);
        inputs.known_dimensions = Size { width: Some(wide + across), height: Some(tall + down) };
    }

    fn compute(&mut self, id: NodeId, inputs: LayoutInput, floats: Option<&mut BlockContext<'_>>) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            return compute_hidden_layout(self, id);
        }
        compute_cached_layout(self, id, inputs, |tree, id, mut inputs| {
            let me = usize::from(id);
            tree.shape(me, &mut inputs);
            let mut out = match std::mem::replace(&mut tree.all[me].what, What::Box) {
                What::Lines(l) => {
                    // One that floats can't get into.
                    let own = tree.all[me].style.display != Display::Block;
                    let (out, l) = tree.lines(me, l, inputs, if own { None } else { floats });
                    tree.all[me].what = What::Lines(l);
                    out
                }
                What::Table(t) => {
                    let out = t.lay(tree, me, inputs);
                    tree.all[me].what = What::Table(t);
                    out
                }
                What::Thing(size) => {
                    tree.all[me].what = What::Thing(size);
                    compute_leaf_layout(inputs, &tree.all[me].style, calc, |known, _| {
                        let ratio = tree.all[me].style.aspect_ratio;
                        match (known.width, known.height, ratio) {
                            (Some(w), None, Some(r)) => Size { width: w, height: w / r },
                            (None, Some(h), Some(r)) => Size { width: h * r, height: h },
                            _ => Size { width: known.width.unwrap_or(size[0]), height: known.height.unwrap_or(size[1]) },
                        }
                    })
                }
                What::Box => match (tree.all[me].style.display, tree.all[me].kids.is_empty()) {
                    (Display::None, _) => compute_hidden_layout(tree, id),
                    (Display::Flex, _) => tree.row(me, inputs),
                    (Display::Grid, _) => compute_grid_layout(tree, id, inputs),
                    (Display::Block | Display::FlowRoot, false) if crate::columns::has(&tree.all[me].look) => tree.columns(me, inputs),
                    (Display::Block, false) => compute_block_layout(tree, id, inputs, floats),
                    (_, false) => compute_block_layout(tree, id, inputs, None),
                    (_, true) => compute_leaf_layout(inputs, &tree.all[me].style, calc, |_, _| Size::ZERO),
                },
            };
            if inputs.run_mode == RunMode::ComputeSize && inputs.known_dimensions.width.is_none() && inputs.available_space.width == AvailableSpace::MaxContent && matches!(tree.all[me].style.display, Display::Block | Display::FlowRoot) {
                let most = tree.beside(me);
                out.size.width = out.size.width.max(most);
            }
            if out.oof_positioning_area.is_none() {
                // Lines and tables are ours, so Taffy doesn't know where something placed in them is counted from.
                let b = tree.all[me].style.border;
                let [top, right, bottom, left] = [b.top, b.right, b.bottom, b.left].map(|v| Dimension::from(v).into_option().unwrap_or(0.0));
                let size = Size { width: (out.size.width - left - right).max(0.0), height: (out.size.height - top - bottom).max(0.0) };
                out.oof_positioning_area = Some(OofPositioningArea { size, offset: taffy::geometry::Point { x: left, y: top } });
            }
            if inputs.run_mode == RunMode::PerformLayout {
                tree.all[me].first = out.baselines.first;
                compute_oof_layout(tree, id, &mut out);
            }
            out
        })
    }
}

impl TraversePartialTree for Boxes<'_> {
    type ChildIter<'b>
        = std::iter::Copied<std::slice::Iter<'b, NodeId>>
    where
        Self: 'b;

    fn child_ids(&self, n: NodeId) -> Self::ChildIter<'_> {
        self.all[usize::from(n)].kids.iter().copied()
    }

    fn child_count(&self, n: NodeId) -> usize {
        self.all[usize::from(n)].kids.len()
    }

    fn get_child_id(&self, n: NodeId, i: usize) -> NodeId {
        self.all[usize::from(n)].kids[i]
    }
}

impl TraverseTree for Boxes<'_> {}

impl LayoutPartialTree for Boxes<'_> {
    type CoreContainerStyle<'b>
        = &'b Style
    where
        Self: 'b;
    type CustomIdent = String;

    fn get_core_container_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }

    fn resolve_calc_value(&self, val: *const (), basis: f32) -> f32 {
        calc(val, basis)
    }

    fn set_unrounded_layout(&mut self, n: NodeId, layout: &Layout) {
        self.all[usize::from(n)].layout = *layout;
    }

    fn compute_child_layout(&mut self, n: NodeId, inputs: LayoutInput) -> LayoutOutput {
        self.compute(n, inputs, None)
    }
}

impl LayoutContainingBlock for Boxes<'_> {
    type OofItemStyle<'b>
        = &'b Style
    where
        Self: 'b;

    fn get_oof_item_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }

    fn clear_hoisted_children(&mut self, _: NodeId) {}

    fn add_hoisted_children(&mut self, n: NodeId, hoisted: &[NodeId]) {
        hoisted.iter().for_each(|h| self.all[usize::from(*h)].up = Some(n.into()));
    }
}

impl CacheTree for Boxes<'_> {
    fn cache_get(&mut self, n: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        self.all[usize::from(n)].cache.get(input)
    }

    fn cache_store(&mut self, n: NodeId, input: &LayoutInput, out: LayoutOutput) {
        self.all[usize::from(n)].cache.store(input, out);
    }

    fn cache_clear(&mut self, n: NodeId) {
        self.all[usize::from(n)].cache.clear();
    }
}

impl LayoutBlockContainer for Boxes<'_> {
    type BlockContainerStyle<'b>
        = &'b Style
    where
        Self: 'b;
    type BlockItemStyle<'b>
        = &'b Style
    where
        Self: 'b;

    fn get_block_container_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }

    fn get_block_child_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }

    fn compute_block_child_layout(&mut self, n: NodeId, inputs: LayoutInput, floats: Option<&mut BlockContext<'_>>) -> LayoutOutput {
        self.compute(n, inputs, floats)
    }
}

impl LayoutFlexboxContainer for Boxes<'_> {
    type FlexboxContainerStyle<'b>
        = &'b Style
    where
        Self: 'b;
    type FlexboxItemStyle<'b>
        = Part<'b>
    where
        Self: 'b;

    fn get_flexbox_container_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }

    fn get_flexbox_child_style(&self, n: NodeId) -> Part<'_> {
        Part(&self.all[usize::from(n)].style)
    }
}

// Taffy gives a part of a flex box that cuts off its content no width of its own, so it's told that nothing is cut off.
pub struct Part<'a>(&'a Style);

impl CoreStyle for Part<'_> {
    type CustomIdent = <Style as CoreStyle>::CustomIdent;

    fn overflow(&self) -> taffy::geometry::Point<Overflow> {
        taffy::geometry::Point { x: Overflow::Visible, y: Overflow::Visible }
    }

    fn min_size(&self) -> Size<LengthPercentageAuto> {
        let cuts = self.0.overflow.x.is_scroll_container() || self.0.overflow.y.is_scroll_container();
        self.0.min_size().map(|v| if cuts && v.is_auto() { length(0.0) } else { v })
    }

    fn box_generation_mode(&self) -> BoxGenerationMode {
        self.0.box_generation_mode()
    }

    fn is_block(&self) -> bool {
        self.0.is_block()
    }

    fn is_compressible_replaced(&self) -> bool {
        self.0.is_compressible_replaced()
    }

    fn is_replaced(&self) -> bool {
        self.0.is_replaced()
    }

    fn box_sizing(&self) -> BoxSizing {
        self.0.box_sizing()
    }

    fn direction(&self) -> Direction {
        self.0.direction()
    }

    fn scrollbar_width(&self) -> f32 {
        self.0.scrollbar_width()
    }

    fn position(&self) -> taffy::style::Position {
        self.0.position()
    }

    fn inset(&self) -> Rect<LengthPercentageAuto> {
        self.0.inset()
    }

    fn is_containing_block(&self) -> ContainingBlockClaims {
        self.0.is_containing_block()
    }

    fn size(&self) -> Size<Dimension> {
        self.0.size()
    }

    fn max_size(&self) -> Size<LengthPercentageAuto> {
        self.0.max_size()
    }

    fn aspect_ratio(&self) -> Option<f32> {
        self.0.aspect_ratio()
    }

    fn margin(&self) -> Rect<LengthPercentageAuto> {
        self.0.margin()
    }

    fn padding(&self) -> Rect<LengthPercentage> {
        self.0.padding()
    }

    fn border(&self) -> Rect<LengthPercentage> {
        self.0.border()
    }

    fn contain(&self) -> Contain {
        self.0.contain()
    }
}

impl FlexboxItemStyle for Part<'_> {
    fn flex_basis(&self) -> Dimension {
        self.0.flex_basis()
    }

    fn flex_grow(&self) -> f32 {
        self.0.flex_grow()
    }

    fn flex_shrink(&self) -> f32 {
        self.0.flex_shrink()
    }

    fn align_self(&self) -> Option<AlignSelf> {
        self.0.align_self()
    }
}

impl LayoutGridContainer for Boxes<'_> {
    type GridContainerStyle<'b>
        = &'b Style
    where
        Self: 'b;
    type GridItemStyle<'b>
        = &'b Style
    where
        Self: 'b;

    fn get_grid_container_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }

    fn get_grid_child_style(&self, n: NodeId) -> &Style {
        &self.all[usize::from(n)].style
    }
}

fn is_table_part(l: &ComputedValues) -> bool {
    use DisplayInside as D;
    let d = l.get_box().display;
    matches!(d.inside(), D::TableCell | D::TableRow | D::TableRowGroup | D::TableHeaderGroup | D::TableFooterGroup) && !l.get_box().position.is_absolutely_positioned() && l.get_box().float == Float::None
}

#[cfg(test)]
pub(crate) mod tests {
    use gryt_core::page_tree::{Branch, Change, Tree, What as Told};

    use super::*;
    use crate::letters::Square;
    use crate::looks::Screen;
    use crate::page::Page;

    pub(crate) fn with(id: Id, space: Space, tag: &str, attrs: &[(&str, &str)], kids: Vec<Branch>) -> Branch {
        let attrs = attrs.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect();
        Branch { id, what: Told::Element { tag: tag.into(), space, attrs }, inside: None, sheets: vec![], kids }
    }

    pub(crate) fn el(id: Id, tag: &str, class: &str, kids: Vec<Branch>) -> Branch {
        with(id, Space::Html, tag, &[("class", class)], kids)
    }

    pub(crate) fn words(id: Id, t: &str) -> Branch {
        Branch { id, what: Told::Text(t.into()), inside: None, sheets: vec![], kids: vec![] }
    }

    // A page in a window that's 200 wide. Letters are 5 wide, and lines 10 tall.
    pub(crate) fn laid<T>(css: &str, kids: Vec<Branch>, see: impl FnOnce(&Boxes, &Looks) -> T) -> T {
        laid_with(css, kids, &HashMap::new(), see)
    }

    pub(crate) fn laid_with<T>(css: &str, kids: Vec<Branch>, bars: &HashMap<Id, [f32; 2]>, see: impl FnOnce(&Boxes, &Looks) -> T) -> T {
        let style = Branch { sheets: vec!["s".into()], ..el(1000, "style", "", vec![]) };
        let body = el(1001, "body", "", kids);
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: Told::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(1002, "html", "", vec![style, body])] })).unwrap();
        let sheets = [("s".to_string(), format!("body{{margin:0;font:10px/1 x}}{css}"))].into();
        let mut looks = Looks::new(Page::new(&t), &sheets, Screen { size: [200.0, 100.0], scale: 1.0, dark: false });
        looks.work_out();
        let natural = HashMap::from([(50, [40.0, 20.0])]);
        let mut letters = Square::new();
        if looks.measure(&mut letters) {
            looks = looks.again(&t, &sheets, Screen { size: [200.0, 100.0], scale: 1.0, dark: false }, &crate::looks::Touched::all());
            looks.work_out();
        }
        let mut b = Boxes::new(&looks, &mut letters, &natural);
        b.give_bars(bars);
        b.lay_out([200.0, 100.0]);
        see(&b, &looks)
    }

    // Where the elements end up.
    pub(crate) fn places(css: &str, kids: Vec<Branch>) -> impl Fn(Id) -> [f32; 4] + use<> {
        let all = laid(css, kids, |b, looks| {
            let mut all: HashMap<Id, [f32; 4]> = HashMap::new();
            for (i, x) in b.all.iter().enumerate() {
                let p = b.place(i);
                if let Some(n) = x.node {
                    all.insert(looks.page.nodes[n as usize].id, [p[0], p[1], x.layout.size.width, x.layout.size.height]);
                }
                for (n, r) in x.laid.iter().flat_map(|l| &l.spans) {
                    all.insert(looks.page.nodes[*n as usize].id, [r[0] + p[0], r[1] + p[1], r[2], r[3]]);
                }
            }
            all
        });
        move |id| all[&id]
    }

    #[test]
    fn a_row_of_buttons_in_an_inline_box_starts_below_the_words() {
        let css = ".row{width:200px} .in{display:inline;position:relative;width:44%;top:50%;transform:translateY(-50%);margin:0 0 0 4%} .words{height:20px} .group{display:inline-block;width:95%} button{float:left;width:30px;height:10px;margin:0;padding:0;border:0}";
        let at = places(css, vec![el(2, "div", "row", vec![el(3, "div", "in", vec![el(4, "div", "", vec![]), el(5, "div", "words", vec![words(6, "owl")])]), el(7, "div", "in", vec![el(8, "div", "group", vec![el(9, "button", "", vec![]), words(10, " "), el(11, "button", "", vec![])])])])]);
        assert_eq!((at(8)[0], at(8)[2].round(), at(9)[0], at(11)[0]), (8.0, 190.0, 8.0, 38.0));
        assert!(at(9)[1] >= 20.0);
    }

    #[test]
    fn what_has_no_room_beside_a_float_goes_below_it() {
        let css = ".l{float:left;width:95%;height:30px} .in{display:inline;margin-left:2px} .b{display:inline-block;width:20px;height:10px} .s{width:5px}";
        let at = places(css, vec![el(2, "div", "l", vec![]), el(3, "div", "in", vec![el(4, "div", "b", vec![])])]);
        assert_eq!([at(4)[0], at(4)[1].round()], [2.0, 30.0]);
        let at = places(css, vec![el(2, "div", "l", vec![]), el(3, "div", "in", vec![el(4, "div", "b s", vec![])])]);
        assert_eq!([at(4)[0].round(), at(4)[1]], [192.0, 0.0]);
    }

    #[test]
    fn a_picture_that_fills_its_box_does_so_whatever_its_shape() {
        let css = ".in{position:relative;width:30px;height:60px} img{width:100%;height:100%;max-width:100%} .p{position:absolute;max-width:20px}";
        let at = places(css, vec![el(3, "div", "in", vec![el(50, "img", "p", vec![])])]);
        assert_eq!(at(50)[2..], [20.0, 60.0]);
        let at = places(css, vec![el(2, "div", "in", vec![el(50, "img", "", vec![])])]);
        assert_eq!(at(50)[2..], [30.0, 60.0]);
    }

    #[test]
    fn a_picture_that_has_to_shrink_keeps_its_shape() {
        let css = "img{display:block;max-width:100%;height:auto} .in{position:relative;width:30px} .p{position:absolute;top:5px;left:2px;width:100%}";
        let sized = |id: Id, kids| { let mut i = el(id, "img", "", kids); if let Told::Element { attrs, .. } = &mut i.what { attrs.extend([("width".into(), "60".into()), ("height".into(), "100".into())]) } i };
        let at = places(css, vec![el(2, "div", "in", vec![sized(3, vec![])]), el(4, "div", "in", vec![el(5, "picture", "p", vec![el(6, "source", "", vec![]), sized(7, vec![])])]), el(8, "div", "in", vec![el(9, "picture", "", vec![sized(10, vec![])])])]);
        assert_eq!([3, 7, 10].map(|i| [at(i)[2], at(i)[3].round()]), [[30.0, 50.0]; 3]);
    }

    #[test]
    fn words_stand_in_the_middle_of_a_box_that_is_wider_than_they_are() {
        let css = "div{float:left;min-width:45px;padding:0 10px;text-align:center;font:10px/1 x} .b{box-sizing:border-box}";
        let at = places(css, vec![el(2, "div", "", vec![el(3, "b", "", vec![words(4, "owl")])]), el(5, "div", "b", vec![el(6, "b", "", vec![words(7, "owl")])])]);
        assert_eq!((at(2)[2], at(3)[0], at(5)[2], at(6)[0]), (65.0, 25.0, 45.0, 80.0));
    }

    #[test]
    fn a_button_is_as_wide_as_what_is_in_it() {
        let css = "button{display:block;padding:0;border:0;font:10px/1 x} .n{width:2px} .f{display:flex} .s{display:flex;flex-direction:column}";
        let button = |id, class| el(id, "button", class, vec![words(id + 1, "owls owl")]);
        let at = places(css, vec![el(2, "div", "", vec![button(3, "")]), el(5, "div", "n", vec![button(6, "f")]), el(8, "div", "s", vec![button(9, "")])]);
        assert_eq!((at(3)[2], at(6)[2], at(9)[2]), (40.0, 20.0, 200.0));
    }

    #[test]
    fn words_stand_in_the_middle_of_a_button() {
        let at = places("button{display:block;width:60px;height:40px;padding:0 0 10px;border:0;font:10px/1 x}", vec![el(2, "button", "", vec![el(3, "b", "", vec![words(4, "owl")])]), el(5, "button", "", vec![el(6, "div", "", vec![words(7, "owl")])])]);
        assert_eq!((at(3)[1], at(6)[1]), (10.0, 50.0));
    }

    #[test]
    fn blocks_stack_and_words_between_them_get_lines_of_their_own() {
        let at = places("p{margin:10px 0} .b{padding:5px}", vec![words(9, "over"), el(2, "p", "", vec![words(3, "one")]), el(4, "p", "b", vec![]), words(10, "under")]);
        assert_eq!((at(2), at(4), at(1001)[3]), ([0.0, 20.0, 200.0, 10.0], [0.0, 40.0, 200.0, 10.0], 70.0));
    }

    #[test]
    fn flex_and_grid_share_the_room() {
        let css = ".f{display:flex;gap:10px} .g{display:grid;grid-template-columns:50px 1fr;gap:10px} .w{flex:1}";
        let at = places(css, vec![el(2, "div", "f", vec![el(3, "i", "", vec![words(9, "owl")]), el(4, "b", "w", vec![])]), el(5, "div", "g", vec![el(6, "p", "m", vec![]), el(7, "p", "m", vec![words(8, "x")])])]);
        assert_eq!((at(3), at(4)), ([0.0, 0.0, 15.0, 10.0], [25.0, 0.0, 175.0, 10.0]));
        assert_eq!((at(6)[2], at(7)[0], at(7)[2]), (50.0, 60.0, 140.0));
    }

    #[test]
    fn a_picture_in_a_line_stands_on_it_and_floats_push_the_words() {
        let at = places(".l{float:left;width:50px;height:15px}", vec![el(2, "div", "", vec![words(9, "ab"), el(50, "img", "", vec![])]), el(3, "div", "", vec![el(4, "div", "l", vec![]), el(5, "span", "", vec![words(8, "owl")])])]);
        assert_eq!((at(50), at(2)[3]), ([10.0, 0.0, 40.0, 20.0], 22.5));
        assert_eq!((at(4), at(5)), ([0.0, 22.5, 50.0, 15.0], [50.0, 22.5, 15.0, 10.0]));
    }

    #[test]
    fn one_that_is_placed_finds_the_box_it_is_counted_from() {
        let css = ".r{position:relative;margin:10px;height:30px} .a{position:absolute;right:5px;bottom:5px;width:20px;height:10px} .i{display:inline-block} .f{position:fixed;inset:0}";
        let at = places(css, vec![el(2, "div", "r", vec![words(9, "x"), el(3, "span", "i", vec![el(4, "b", "a", vec![])])]), el(5, "div", "f", vec![])]);
        assert_eq!((at(4), at(5)), ([165.0, 25.0, 20.0, 10.0], [0.0, 0.0, 200.0, 100.0]));
    }

    #[test]
    fn tables_give_each_column_what_it_needs() {
        let cell = |id, t: &str| el(id, "td", "", vec![words(id + 100, t)]);
        let css = "table{border-spacing:2px} td{padding:1px;vertical-align:top}";
        let at = places(css, vec![el(2, "table", "", vec![el(3, "tr", "", vec![cell(4, "a"), cell(5, "feathers")]), el(6, "tr", "", vec![cell(7, "owl"), cell(8, "b")])])]);
        assert_eq!((at(4), at(5), at(7)), ([2.0, 2.0, 17.0, 12.0], [21.0, 2.0, 42.0, 12.0], [2.0, 16.0, 17.0, 12.0]));
        assert_eq!((at(2), at(6)), ([0.0, 0.0, 65.0, 30.0], [2.0, 16.0, 61.0, 12.0]));
    }

    #[test]
    fn borders_that_meet_are_one_and_rows_without_a_table_get_one() {
        let css = "table{border-collapse:collapse} td{padding:0;border:2px solid} .w{width:50px}";
        let at = places(css, vec![el(2, "table", "", vec![el(3, "tr", "", vec![el(4, "td", "w", vec![]), el(5, "td", "w", vec![])])]), el(6, "tr", "", vec![el(7, "td", "w", vec![])])]);
        assert_eq!((at(2)[2], at(4)[2], at(5)[0]), (106.0, 52.0, 53.0));
        assert_eq!(at(7), [0.0, 4.0, 54.0, 4.0]);
    }

    #[test]
    fn a_caption_goes_over_or_under_its_table() {
        let css = |side: &str| format!("caption{{caption-side:{side}}} table{{border-spacing:0}} td{{padding:0;width:50px}}");
        let of = |side: &str| places(&css(side), vec![el(2, "table", "", vec![el(3, "caption", "", vec![words(8, "owl")]), el(4, "tr", "", vec![el(5, "td", "", vec![words(9, "x")])])])]);
        let (over, under) = (of("top"), of("bottom"));
        assert_eq!((over(3)[1], over(5)[1], over(2)[3]), (0.0, 10.0, 20.0));
        assert_eq!((under(3)[1], under(5)[1], under(2)[3]), (10.0, 0.0, 20.0));
    }

    #[test]
    fn a_part_that_starts_from_nothing_still_gets_room_for_its_words() {
        let css = ".a{display:flex} .i{min-width:0} .r{display:flex} .n{flex:1 1 0;min-width:0;overflow:hidden;white-space:nowrap;margin-right:5px} .l{flex-shrink:0}";
        let at = places(css, vec![el(2, "div", "a", vec![el(3, "div", "i", vec![el(4, "div", "r", vec![el(5, "span", "n", vec![words(8, "v1.33.0")]), el(6, "span", "l", vec![words(9, "new")])])])])]);
        assert_eq!((at(5)[2], at(6)[0], at(3)[2]), (35.0, 40.0, 55.0));
    }

    #[test]
    fn a_line_that_stays_whole_isnt_broken_after_a_part_that_may_break() {
        let css = ".n{width:50px;white-space:nowrap} i{white-space:break-spaces}";
        let at = places(css, vec![el(2, "div", "n", vec![words(7, "an "), el(3, "i", "", vec![words(8, "owl")]), words(9, " with feathers")])]);
        assert_eq!(at(2)[3], 10.0);
    }

    #[test]
    fn a_table_says_if_its_cells_have_lines_around_them() {
        let wide = |border: &str| {
            let cell = el(5, "td", "", vec![words(9, "owl")]);
            let table = with(2, Space::Html, "table", &[("border", border), ("cellspacing", "0"), ("cellpadding", "0")], vec![el(3, "tbody", "", vec![el(4, "tr", "", vec![cell])])]);
            places("", vec![table])(5)[2]
        };
        assert_eq!((wide("0"), wide("1")), (15.0, 17.0));
    }

    #[test]
    fn a_row_that_the_site_has_scrolled_is_shown_where_it_stands() {
        let css = ".r{overflow:hidden;width:50px;height:20px;white-space:nowrap} .i{display:inline-block;width:40px;height:20px}";
        let kids = || vec![el(2, "div", "r", vec![el(3, "div", "i", vec![]), el(4, "div", "i", vec![]), words(5, "owl")])];
        let (mut letters, slid) = (Square::new(), HashMap::from([(2, [30.0, 0.0])]));
        let at = laid(css, kids(), |_, looks| {
            let natural = HashMap::new();
            let mut b = Boxes::new(looks, &mut letters, &natural);
            b.lay_out([200.0, 100.0]);
            b.slide(&slid);
            let of = |id: Id| b.place(b.all.iter().position(|x| x.node.is_some_and(|n| looks.page.nodes[n as usize].id == id)).unwrap())[0];
            let row = b.all.iter().find_map(|x| x.laid.as_ref().filter(|l| !l.words.is_empty())).unwrap();
            (of(2), of(3), of(4), row.words[0].at[0])
        });
        assert_eq!(at, (0.0, -30.0, 10.0, 50.0));
    }

    #[test]
    fn a_row_is_as_wide_as_what_is_in_it_when_that_starts_from_nothing() {
        let css = ".o{display:inline-block} .r{display:flex} .r div{flex:1 1 0px}";
        let at = places(css, vec![el(2, "div", "o", vec![el(3, "div", "r", vec![el(4, "div", "", vec![words(5, "owls")]), el(6, "div", "", vec![words(7, "owls")])])])]);
        assert_eq!((at(2)[2], at(6)[0]), (40.0, 20.0));
    }

    #[test]
    fn a_helper_as_tall_as_its_box_puts_things_in_the_middle() {
        let css = ".o{height:80px} .h{display:inline-block;height:100%;vertical-align:middle} .d{display:inline-block;height:20px;width:10px;vertical-align:middle}";
        let at = places(css, vec![el(2, "div", "o", vec![el(3, "span", "h", vec![]), el(4, "div", "d", vec![])])]);
        assert_eq!((at(3)[3], at(4)[1]), (80.0, 30.0));
        // Also when it's in a pinned box, and there's a block before it.
        let css = ".o{position:fixed;top:0;bottom:0} .o::after{content:'';display:inline-block;height:100%;vertical-align:middle} .d{display:inline-block;height:20px;width:10px;vertical-align:middle}";
        let at = places(css, vec![el(2, "div", "o", vec![el(3, "div", "", vec![]), el(4, "span", "", vec![el(5, "div", "d", vec![])])])]);
        assert_eq!(at(5)[1], 40.0);
    }

    #[test]
    fn an_animation_goes_on_while_the_page_is_read_again_and_stops_where_it_says() {
        let css = "@keyframes go{from{width:0}to{width:100px}} @keyframes to{to{width:100px}} .a{width:0;animation:to 1s linear forwards} .b{animation:go 1s linear;width:7px} @keyframes on{from{width:0}to{width:100px}} .c{animation:on 1s linear infinite alternate} .d{display:none} .d *{animation:go 1s infinite}";
        let style = Branch { sheets: vec!["s".into()], ..el(1000, "style", "", vec![]) };
        let kids = vec![el(2, "div", "a", vec![]), el(3, "div", "b", vec![]), el(5, "div", "d", vec![el(6, "div", "", vec![])])];
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: Told::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(1002, "html", "", vec![style, el(1001, "body", "", kids)])] })).unwrap();
        let sheets: HashMap<String, String> = [("s".to_string(), css.to_string())].into();
        let screen = Screen { size: [200.0, 100.0], scale: 1.0, dark: false };
        let mut looks = Looks::new(Page::new(&t), &sheets, screen);
        looks.work_out();
        let mut at = |now: f64, more: Option<Change>| {
            let mut touched = crate::looks::Touched::default();
            if let Some(c) = more {
                touched.note(&t, &c);
                t.apply(c).unwrap();
            }
            let mut l = std::mem::replace(&mut looks, Looks::new(Page::new(&Tree::default()), &HashMap::new(), screen));
            l.tick(now, &mut touched);
            looks = l.again(&t, &sheets, screen, &touched);
            looks.work_out();
            let (mut letters, natural) = (Square::new(), HashMap::new());
            let mut b = Boxes::new(&looks, &mut letters, &natural);
            b.lay_out([200.0, 100.0]);
            let wide = |id: Id| b.all.iter().position(|x| x.node == Some(looks.page.at[&id])).map(|i| b.all[i].layout.size.width.round());
            let wides = [wide(2), wide(3)].map(Option::unwrap);
            drop(b);
            (wides, looks.is_moving(true), looks.is_moving(false))
        };
        assert_eq!(at(0.25, None), ([25.0, 25.0], true, true));
        assert_eq!(at(0.5, Some(Change::Attr { id: 2, name: "title".into(), value: Some("x".into()) })), ([50.0, 50.0], true, true));
        assert_eq!(at(1.5, None), ([100.0, 7.0], false, false), "one stays at the end, and the other goes back");
        assert_eq!(at(1.6, Some(Change::Attr { id: 3, name: "title".into(), value: Some("x".into()) })), ([100.0, 7.0], false, false), "it doesn't start over");
        let class = |id, c: &str| Some(Change::Attr { id, name: "class".into(), value: Some(c.into()) });
        assert_eq!(at(2.0, class(3, "c")), ([100.0, 0.0], true, false), "this one never ends");
        assert_eq!(at(3.25, None).0, [100.0, 75.0], "and is on its way back");
    }

    #[test]
    fn icons_with_spaces_between_them_stay_on_their_line() {
        let icon = |id| with(id, Space::Svg, "svg", &[("viewBox", "0 0 10 10")], vec![]);
        let link = |id, n| el(id, "a", "", vec![el(id + 1, "span", "", vec![icon(id + 2)]), words(n, "\n ")]);
        let at = places(".r{display:flex} svg{width:10px;height:10px}", vec![el(2, "div", "r", vec![el(3, "div", "", vec![link(4, 20), words(21, "\n "), link(7, 22)])])]);
        assert_eq!((at(3)[2], at(9)[0], at(6)[1] - at(9)[1]), (25.0, 15.0, 0.0));
    }

    #[test]
    fn an_empty_table_after_what_floats_gets_under_it() {
        let at = places(".c::after{content:'';display:table;clear:both} .f{float:left;width:100%}", vec![el(2, "div", "c", vec![el(3, "div", "f", vec![words(4, "owl")])])]);
        assert_eq!(at(2)[3], 10.0);
        let at = places(".c::after{content:' ';display:table;clear:both} .f{float:left}", vec![el(2, "div", "c", vec![el(3, "div", "f", vec![words(4, "owl")])])]);
        assert_eq!(at(2)[3], 10.0, "many sites have a space in it");
    }

    #[test]
    fn a_row_in_a_row_is_as_tall_as_its_parts_are_at_their_own_width() {
        let css = ".m{display:flex} .p{display:flex;flex-wrap:wrap;box-sizing:border-box;max-width:120px;margin:0 auto;padding:0 10px} .f{width:100%} .t{width:60%} .a{width:40%}";
        let at = places(css, vec![el(2, "div", "m", vec![el(3, "div", "p", vec![el(4, "div", "f", vec![words(5, "owl")]), el(6, "div", "t", vec![words(7, &"owl ".repeat(12))]), el(8, "div", "a", vec![words(9, "owl")])])])]);
        assert_eq!((at(3)[2], at(4)[3], at(6)[3], at(8)[0].round()), (120.0, 10.0, 40.0, 110.0));
        // And as wide as it may be when they're on many lines, with its own edges counted.
        let css = format!(".m{{display:flex;flex-direction:column}} {}", css.replace(".m{display:flex}", ""));
        let at = places(&css, vec![el(2, "div", "m", vec![el(3, "div", "p", vec![el(4, "div", "f", vec![words(5, "owl")]), el(6, "div", "t", vec![words(7, &"owl ".repeat(4))]), el(8, "div", "a", vec![words(9, "owl")])])])]);
        assert_eq!((at(3)[2], at(3)[3], at(4)[3]), (120.0, 30.0, 10.0));
    }

    #[test]
    fn parts_that_are_a_whole_together_fit_on_a_line() {
        let css = ".f{display:flex;flex-wrap:wrap;width:976px} .a{width:20%} .b{width:60%}";
        let at = places(css, vec![el(2, "div", "f", vec![el(3, "div", "a", vec![]), el(4, "div", "b", vec![]), el(5, "div", "a", vec![words(6, "owl")])])]);
        assert_eq!((at(5)[0].round(), at(5)[1]), (781.0, 0.0));
    }

    #[test]
    fn a_box_that_hugs_what_is_in_it_goes_no_wider_than_its_room() {
        let css = ".w{width:180px} .o{display:inline-block} .f{display:flex;flex-wrap:wrap} .a{width:20%} .b{width:60%}";
        let many = "owl ".repeat(14);
        let at = places(css, vec![el(40, "div", "w", vec![el(2, "div", "o", vec![el(3, "div", "f", vec![el(4, "div", "a", vec![words(5, "owl")]), el(6, "div", "b", vec![words(7, &many)]), el(8, "div", "a", vec![words(9, "owl")])])])])]);
        assert_eq!((at(2)[2], at(6)[2].round(), at(8)[0].round(), at(8)[1]), (180.0, 108.0, 144.0, 0.0));
    }

    #[test]
    fn what_doesnt_fit_beside_a_float_goes_under_it() {
        let css = ".f{float:left;width:100%;height:20px} .b{display:inline-block;width:100%;height:10px}";
        let at = places(css, vec![el(2, "div", "", vec![el(3, "div", "f", vec![]), el(4, "div", "f", vec![]), el(5, "div", "", vec![el(6, "a", "b", vec![])])])]);
        assert_eq!(at(6)[1].round(), 40.0);
    }

    #[test]
    fn what_floats_side_by_side_counts_together() {
        let css = ".o{float:left;padding:0 5px} .f{float:left} .c{clear:left}";
        let at = places(css, vec![el(2, "div", "o", vec![el(3, "div", "f", vec![words(4, "owl")]), el(5, "div", "f", vec![words(6, "owls")]), el(7, "div", "f c", vec![words(8, "an owl")])])]);
        assert_eq!((at(2)[2], at(5)[0], at(5)[1]), (45.0, 20.0, 0.0));
    }

    #[test]
    fn a_card_with_a_shape_is_as_tall_as_its_width_makes_it() {
        let css = "*{box-sizing:border-box} .r{display:flex;flex-wrap:wrap;gap:10px} .a{flex:1 1 90px;display:flex;aspect-ratio:2/1;position:relative} .b{flex:1 1 90px;aspect-ratio:10/1}";
        let at = places(css, vec![el(2, "div", "r", vec![el(3, "button", "a", vec![]), el(4, "div", "a", vec![]), el(5, "div", "b", vec![words(6, &"owl ".repeat(70))])])]);
        assert_eq!((at(3)[2], at(3)[3], at(4)[3]), (95.0, 47.5, 47.5));
        assert!(at(5)[3] > 20.0, "never lower than what's in it: {:?}", at(5));
    }

    #[test]
    fn only_so_many_lines_are_shown_also_of_a_box_inside() {
        let css = ".c{display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:3;overflow:hidden;width:60px}";
        let many = "owl ".repeat(40);
        let at = places(css, vec![el(2, "div", "c", vec![words(3, &many)]), el(4, "div", "c", vec![el(5, "div", "", vec![words(6, &many)])])]);
        assert_eq!((at(2)[3], at(4)[3]), (30.0, 30.0));
    }

    #[test]
    fn a_length_can_be_counted_in_letters() {
        let at = places(".o{width:4cap;height:2ch}", vec![el(2, "div", "o", vec![])]);
        assert_eq!(at(2)[2..], [25.0, 10.0]);
    }

    #[test]
    fn a_field_in_a_row_that_hugs_it_keeps_to_the_most_it_may_be() {
        let css = "*{box-sizing:border-box} .a{display:inline-flex;float:right} .n{display:contents} .w{display:flex;width:100%;max-width:60px;padding:0 10px} .f{display:flex;width:100%;position:relative} .f input{flex:1;width:100%;min-width:0;padding:0 2px 0 8px;border:0}";
        let at = places(css, vec![el(2, "div", "a", vec![el(3, "div", "", vec![words(4, "owl")]), el(5, "b", "n", vec![el(6, "div", "w", vec![el(7, "div", "f", vec![el(8, "input", "", vec![])])])])])]);
        assert_eq!((at(6)[2], at(7)[2], at(8)[2]), (60.0, 40.0, 40.0));
    }

    #[test]
    fn a_film_out_of_the_line_stands_where_the_line_had_it() {
        let css = ".c{position:relative;text-align:center;width:100px;height:50px} span{position:absolute;width:20px;height:10px}";
        let at = places(css, vec![el(2, "div", "c", vec![el(3, "span", "", vec![])]), el(4, "div", "c", vec![el(5, "div", "", vec![])])]);
        assert_eq!((at(3)[0], at(5)[0]), (50.0, 0.0));
    }

    #[test]
    fn a_space_after_a_link_with_a_box_in_it_stays() {
        let at = places("i{display:inline-block;width:10px;height:5px}", vec![el(2, "p", "", vec![words(3, "a "), el(4, "a", "", vec![el(5, "i", "", vec![])]), words(6, " owl"), el(7, "b", "", vec![words(8, "!")])])]);
        assert_eq!(at(7)[0], 10.0 + 10.0 + 5.0 + 15.0);
    }
}
