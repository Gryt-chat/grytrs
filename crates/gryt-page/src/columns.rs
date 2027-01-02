use style::properties::ComputedValues;
use style::values::computed::Length;
use style::values::generics::column::GenericColumnCount as Count;
use style::values::generics::length::{GenericLengthPercentageOrNormal as Gap, GenericLengthPercentageOrAuto as LengthOrAuto};
use taffy::prelude::*;
use taffy::{MaybeResolve, compute_block_layout};
use taffy::tree::{LayoutInput, LayoutOutput, RunMode};

use crate::boxes::{Boxes, What, calc};

pub(crate) fn has(s: &ComputedValues) -> bool {
    let c = s.get_column();
    !matches!(c.column_count, Count::Auto) || !matches!(c.column_width, LengthOrAuto::Auto)
}

// How many there are in this much room, how wide each is, and what's between them.
fn shares(s: &ComputedValues, room: f32) -> (usize, f32, f32) {
    let c = s.get_column();
    let gap = match &s.get_position().column_gap {
        Gap::LengthPercentage(g) => g.0.resolve(Length::new(room)).px(),
        Gap::Normal => s.get_font().font_size.computed_size().px(),
    };
    let fits = match &c.column_width {
        LengthOrAuto::LengthPercentage(w) => Some((((room + gap) / (w.0.px().max(1.0) + gap)).floor() as usize).max(1)),
        LengthOrAuto::Auto => None,
    };
    let asked = if let Count::Integer(n) = &c.column_count { Some(n.0.max(1) as usize) } else { None };
    let n = match (fits, asked) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b).unwrap_or(1),
    }.min(100);
    (n, ((room + gap) / n as f32 - gap).max(1.0), gap)
}

// Which column each part is in, and where that one starts, when none is taller than this.
fn fill(parts: &[(f32, f32)], tall: f32) -> Vec<(usize, f32)> {
    let (mut n, mut start) = (0, parts.first().map_or(0.0, |p| p.0));
    parts.iter().map(|(top, bottom)| {
        if bottom - start > tall + 0.01 && *top > start {
            (n, start) = (n + 1, *top);
        }
        (n, start)
    }).collect()
}

// As short as it gets with this many columns.
fn balanced(parts: &[(f32, f32)], n: usize) -> f32 {
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else { return 0.0 };
    let (mut low, mut high) = (parts.iter().map(|p| p.1 - p.0).fold(0.0, f32::max), (last.1 - first.0).max(0.0));
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if fill(parts, mid).last().is_none_or(|l| l.0 < n) { high = mid } else { low = mid }
    }
    // To the next part of a pixel that a browser counts in.
    (high * 64.0).ceil() / 64.0
}

impl Boxes<'_> {
    // What can stand in a column of its own, with its top and bottom, and the boxes around those.
    fn parts(&self, i: usize, at: f32, out: &mut Vec<(usize, f32, f32)>, around: &mut Vec<usize>) {
        for k in self.all[i].kids.iter().map(|k| usize::from(*k)).filter(|k| !self.all[*k].style.position.is_out_of_flow()) {
            let b = &self.all[k];
            let top = at + b.layout.location.y;
            // shortcut: an item of a list, a table and a paragraph stay whole.
            let plain = matches!(b.what, What::Box) && matches!(b.style.display, Display::Block) && !b.kids.is_empty() && !b.look.get_box().display.is_list_item() && !has(&b.look);
            if plain {
                around.push(k);
                self.parts(k, top, out, around);
            } else if b.layout.size.height > 0.0 {
                out.push((k, top, top + b.layout.size.height));
            }
        }
    }

    pub(crate) fn columns(&mut self, me: usize, inputs: LayoutInput) -> LayoutOutput {
        let id = NodeId::from(me);
        let whole = LayoutInput { run_mode: RunMode::PerformLayout, ..inputs };
        let plain = compute_block_layout(self, id, whole, None);
        let side = |v: taffy::style::LengthPercentage| taffy::style::Dimension::from(v).maybe_resolve(inputs.parent_size.width, calc).unwrap_or(0.0);
        let s = self.all[me].style.clone();
        let room = plain.size.width - side(s.padding.left) - side(s.padding.right) - side(s.border.left) - side(s.border.right);
        let (n, wide, gap) = shares(&self.all[me].look.clone(), room);
        if n < 2 {
            return plain;
        }
        // Everything is laid out as one narrow column first.
        self.all[me].style.padding.right = length(side(s.padding.right) + room - wide);
        let known = Size { width: Some(plain.size.width), height: inputs.known_dimensions.height };
        let mut out = compute_block_layout(self, id, LayoutInput { known_dimensions: known, ..whole }, None);
        self.all[me].style = s;
        let (mut parts, mut around) = (vec![], vec![]);
        self.parts(me, 0.0, &mut parts, &mut around);
        let ends: Vec<(f32, f32)> = parts.iter().map(|p| (p.1, p.2)).collect();
        let (Some(first), Some(last)) = (ends.first(), ends.last()) else { return out };
        let tall = balanced(&ends, n);
        for ((k, ..), (c, start)) in parts.iter().zip(fill(&ends, tall)) {
            self.all[*k].shift = [c as f32 * (wide + gap), first.0 - start];
        }
        for k in around {
            let h = &mut self.all[k].layout.size.height;
            *h = h.min(tall);
        }
        let less = (last.1 - first.0 - tall).max(0.0);
        if inputs.known_dimensions.height.is_none() {
            out.size.height -= less;
        }
        out.scrollable_overflow_rect.bottom -= less;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boxes::tests::{el, places, words};

    #[test]
    fn a_list_is_shared_between_its_columns() {
        let item = |id| el(id, "li", "", vec![words(id + 100, "owl")]);
        let css = ".c{column-count:2;column-gap:20px} ul{margin:0;padding:0;list-style:none}";
        let at = places(css, vec![el(2, "div", "c", vec![el(3, "ul", "", (10..15).map(item).collect())]), el(4, "p", "", vec![words(5, "after")])]);
        assert_eq!([at(10), at(12), at(13), at(14)], [[0.0, 0.0, 90.0, 10.0], [0.0, 20.0, 90.0, 10.0], [110.0, 0.0, 90.0, 10.0], [110.0, 10.0, 90.0, 10.0]]);
        assert_eq!((at(2)[3], at(3)[3]), (30.0, 30.0));
        assert!(at(4)[1] >= 30.0 && at(4)[1] < 50.0, "what comes after moves up");
    }

    #[test]
    fn as_many_as_fit_when_only_their_width_is_said() {
        let at = |css: &str| { let p = places(css, vec![el(2, "div", "c", vec![el(3, "p", "", vec![words(4, "a")]), el(5, "p", "", vec![words(6, "b")])])]); [p(3), p(5)].map(|r| r[0]) };
        assert_eq!(at(".c{columns:90px;column-gap:10px}"), [0.0, 105.0]);
        assert_eq!(at(".c{columns:150px}"), [0.0, 0.0], "one is no columns at all");
    }

    #[test]
    fn they_are_as_even_as_they_can_be() {
        let parts: Vec<(f32, f32)> = [(0.0, 30.0), (30.0, 40.0), (40.0, 50.0), (50.0, 60.0)].into();
        let tall = balanced(&parts, 2);
        assert!((tall - 30.0).abs() < 0.1, "{tall}");
        assert_eq!(fill(&parts, tall).iter().map(|f| f.0).collect::<Vec<_>>(), [0, 1, 1, 1]);
    }
}
