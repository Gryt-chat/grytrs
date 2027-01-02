use std::collections::HashSet;

use taffy::MaybeResolve;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RunMode, SizingMode};
use taffy::compute_leaf_layout;

use style::values::specified::table::CaptionSide;

use crate::boxes::{Boxes, calc};
use crate::lines::Laid;
use crate::page::At;

// Where in the table it is, and its box.
#[derive(Clone, Debug)]
pub struct Cell {
    pub at: usize,
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    // How its words stand: 0 at the top, 1 in the middle and 2 at the bottom.
    pub stand: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub node: Option<At>,
    pub group: Option<At>,
    pub tall: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub cells: Vec<Cell>,
    pub rows: Vec<Row>,
    pub cols: usize,
    pub captions: Vec<usize>,
    pub gap: [f32; 2],
    // `table-layout: fixed`, which only looks at the first row.
    pub fixed: bool,
}

#[derive(Clone, Copy, Default, Debug)]
struct Col {
    least: f32,
    most: f32,
    set: Option<f32>,
    part: Option<f32>,
}

fn input(mode: RunMode, known: Size<Option<f32>>, around: Option<f32>, space: AvailableSpace) -> LayoutInput {
    LayoutInput {
        run_mode: mode,
        sizing_mode: if known.width.is_some() { SizingMode::InherentSize } else { SizingMode::ContentSize },
        axis: taffy::tree::RequestedAxis::Both,
        known_dimensions: known,
        known_dimensions_are_definite: Size { width: true, height: true },
        parent_size: Size { width: around, height: None },
        available_space: Size { width: space, height: AvailableSpace::MaxContent },
        vertical_margins_are_collapsible: Line::FALSE,
    }
}

impl Table {
    // How narrow and how wide every column can be.
    fn columns(&self, b: &mut Boxes, around: Option<f32>) -> Vec<Col> {
        let mut cols = vec![Col::default(); self.cols];
        let mut wide: Vec<(&Cell, Col)> = vec![];
        for c in &self.cells {
            if self.fixed && c.row > 0 {
                continue;
            }
            let st = b.style(c.at).clone();
            let edge = |v: taffy::style::LengthPercentage| Dimension::from(v).maybe_resolve(around.or(Some(0.0)), calc).unwrap_or(0.0);
            let around_it = edge(st.padding.left) + edge(st.padding.right) + edge(st.border.left) + edge(st.border.right);
            let grow = if st.box_sizing == BoxSizing::ContentBox { around_it } else { 0.0 };
            let mut col = Col::default();
            if st.size.width.tag() == Dimension::percent(0.0).tag() {
                col.part = Some(st.size.width.value());
            } else if !st.size.width.is_auto() {
                col.set = st.size.width.maybe_resolve(None, calc).map(|w: f32| w + grow);
            }
            if !self.fixed {
                let id = NodeId::from(c.at);
                let node = Size { width: None, height: None };
                col.least = b.compute_child_layout(id, input(RunMode::ComputeSize, node, None, AvailableSpace::MinContent)).size.width;
                col.most = b.compute_child_layout(id, input(RunMode::ComputeSize, node, None, AvailableSpace::MaxContent)).size.width.max(col.least);
                let floor = st.min_size.width.resolve_to_option(0.0, calc).map_or(0.0, |w| w + grow);
                col.least = col.least.max(floor);
                if let Some(w) = col.set {
                    col.set = Some(w.max(col.least));
                    col.most = w.max(col.least);
                }
                col.most = col.most.max(col.least);
            } else if let Some(w) = col.set {
                (col.least, col.most) = (w, w);
            }
            if c.cols > 1 {
                wide.push((c, col));
                continue;
            }
            let to = &mut cols[c.col];
            to.least = to.least.max(col.least);
            to.most = to.most.max(col.most);
            to.set = match (to.set, col.set) { (Some(a), Some(b)) => Some(a.max(b)), (a, b) => a.or(b) };
            to.part = match (to.part, col.part) { (Some(a), Some(b)) => Some(a.max(b)), (a, b) => a.or(b) };
        }
        wide.sort_by_key(|(c, _)| c.cols);
        let whole = |cols: &mut [Col]| {
            // All the parts together can't be more than everything.
            let mut left = 1.0f32;
            for c in cols {
                if let Some(p) = &mut c.part {
                    *p = p.min(left);
                    left -= *p;
                }
            }
        };
        whole(&mut cols);
        for (c, col) in wide {
            let span = &mut cols[c.col..c.col + c.cols];
            let gaps = self.gap[0] * (c.cols - 1) as f32;
            // What one over more columns needs goes to them by how much they have.
            for least in [true, false] {
                let have: f32 = span.iter().map(|s| if least { s.least } else { s.most }).sum();
                let more = (if least { col.least } else { col.most }) - gaps - have;
                if more <= 0.0 {
                    continue;
                }
                let by: f32 = span.iter().map(|s| s.most).sum();
                let n = span.len() as f32;
                for s in span.iter_mut() {
                    let add = if by > 0.0 { more * s.most / by } else { more / n };
                    if least { s.least += add } else { s.most += add }
                    s.most = s.most.max(s.least);
                }
            }
            if let Some(p) = col.part {
                let have: f32 = span.iter().filter_map(|s| s.part).sum();
                let free = span.iter().filter(|s| s.part.is_none()).count();
                if free > 0 && p > have {
                    span.iter_mut().filter(|s| s.part.is_none()).for_each(|s| s.part = Some((p - have) / free as f32));
                }
            }
        }
        whole(&mut cols);
        cols
    }

    // How wide the columns are when the table has this much room for them.
    fn share(cols: &[Col], room: f32, fill: bool) -> Vec<f32> {
        let least: f32 = cols.iter().map(|c| c.least).sum();
        let want: Vec<f32> = cols.iter().map(|c| c.part.map_or(c.most, |p| (p * room).max(c.least))).collect();
        let most: f32 = want.iter().sum();
        if room <= least {
            return cols.iter().map(|c| c.least).collect();
        }
        if room < most {
            let k = (room - least) / (most - least);
            return cols.iter().zip(&want).map(|(c, w)| c.least + (w - c.least) * k).collect();
        }
        if !fill {
            return want;
        }
        // The rest goes to the columns that didn't ask for a size, or to all when every one did.
        let free = |c: &Col| c.set.is_none() && c.part.is_none();
        let any = cols.iter().any(free);
        let by: f32 = cols.iter().zip(&want).filter(|(c, _)| !any || free(c)).map(|(_, w)| *w).sum();
        let n = cols.iter().filter(|c| !any || free(c)).count() as f32;
        cols.iter().zip(&want).map(|(c, w)| if any && !free(c) { *w } else if by > 0.0 { w + (room - most) * w / by } else { w + (room - most) / n }).collect()
    }

    pub fn lay(&self, b: &mut Boxes, me: usize, inputs: LayoutInput) -> LayoutOutput {
        let style = b.style(me).clone();
        let around = inputs.parent_size.width;
        let edge = |v: taffy::style::LengthPercentage| Dimension::from(v).maybe_resolve(around, calc).unwrap_or(0.0);
        let (left, top) = (edge(style.padding.left) + edge(style.border.left), edge(style.padding.top) + edge(style.border.top));
        let right = edge(style.padding.right) + edge(style.border.right);
        let whole = inputs.run_mode == RunMode::PerformLayout;
        let cols = self.columns(b, around);
        let gaps = self.gap[0] * (self.cols + 1) as f32;
        let least: f32 = cols.iter().map(|c| c.least).sum::<f32>() + gaps;
        let set: Option<f32> = style.size.width.maybe_resolve(around, calc);
        let mut rects: Vec<(At, [f32; 4])> = vec![];
        let mut lost = taffy::tree::OofCandidates::NONE;
        let mut out = compute_leaf_layout(inputs, &style, calc, |known, room| {
            let most: f32 = {
                let plain: f32 = cols.iter().filter(|c| c.part.is_none()).map(|c| c.most).sum();
                let parts: f32 = cols.iter().filter_map(|c| c.part).sum::<f32>().min(0.99);
                let by_part = cols.iter().filter_map(|c| c.part.filter(|p| *p > 0.0).map(|p| c.most / p)).fold(0.0, f32::max);
                if parts > 0.0 { (plain / (1.0 - parts)).max(by_part) } else { plain }
            } + gaps;
            let wide = match room.width {
                AvailableSpace::MinContent => least,
                AvailableSpace::MaxContent => most.max(least),
                AvailableSpace::Definite(w) if known.width.is_some() || inputs.known_dimensions.width.is_some() || set.is_some() => w.max(least),
                AvailableSpace::Definite(w) => most.min(w).max(least),
            };
            let fill = set.is_some() || inputs.known_dimensions.width.is_some() || cols.iter().any(|c| c.part.is_some());
            let widths = Table::share(&cols, wide - gaps, fill || wide < most);
            // Where every column starts.
            let mut xs = vec![self.gap[0]];
            widths.iter().for_each(|w| xs.push(xs[xs.len() - 1] + w + self.gap[0]));
            let over = |c: &Cell| xs[c.col + c.cols] - xs[c.col] - self.gap[0];
            let mut y = 0.0;
            let under = |b: &Boxes, c: usize| b.all[c].look.get_inherited_table().caption_side == CaptionSide::Bottom;
            let caption = |b: &mut Boxes, cap: usize, y: f32| {
                let size = b.compute_child_layout(NodeId::from(cap), input(if whole { RunMode::PerformLayout } else { RunMode::ComputeSize }, Size { width: Some(wide + left + right), height: None }, Some(wide), AvailableSpace::Definite(wide)));
                let m = b.margins(cap, Some(wide));
                if whole {
                    b.put(cap, [0.0, y + m[0]], size.size);
                }
                size.size.height + m[0] + m[2]
            };
            for cap in &self.captions {
                if !under(b, *cap) {
                    y += caption(b, *cap, y);
                }
            }
            let mut talls: Vec<f32> = self.rows.iter().map(|r| r.tall).collect();
            let mut own = vec![0.0; self.cells.len()];
            let mut order: Vec<usize> = (0..self.cells.len()).collect();
            order.sort_by_key(|i| self.cells[*i].rows);
            for i in order {
                let c = &self.cells[i];
                let size = b.compute_child_layout(NodeId::from(c.at), input(RunMode::ComputeSize, Size { width: Some(over(c)), height: None }, Some(wide), AvailableSpace::Definite(over(c)))).size;
                own[i] = size.height;
                let span = c.row..(c.row + c.rows).min(talls.len());
                let have: f32 = talls[span.clone()].iter().sum::<f32>() + self.gap[1] * (span.len() - 1) as f32;
                let more = size.height - have;
                if more > 0.0 {
                    // Every row it goes over grows by how tall it is already.
                    let (sum, n) = (talls[span.clone()].iter().sum::<f32>(), span.len() as f32);
                    talls[span].iter_mut().for_each(|t| *t += if sum > 0.0 { more * *t / sum } else { more / n });
                }
            }
            let mut ys = vec![y + if self.rows.is_empty() { 0.0 } else { self.gap[1] }];
            talls.iter().for_each(|t| ys.push(ys[ys.len() - 1] + t + self.gap[1]));
            if whole {
                for (i, c) in self.cells.iter().enumerate() {
                    let tall = ys[(c.row + c.rows).min(talls.len())] - ys[c.row] - self.gap[1];
                    let down = match c.stand {
                        1 => (tall - own[i]) / 2.0,
                        2 => tall - own[i],
                        _ => 0.0,
                    };
                    b.push_down(c.at, down.max(0.0), Some(wide));
                    let mut laid = b.compute_child_layout(NodeId::from(c.at), input(RunMode::PerformLayout, Size { width: Some(over(c)), height: Some(tall) }, Some(wide), AvailableSpace::Definite(over(c))));
                    let size = laid.size;
                    let mut l = laid.oof_candidates.take();
                    l.translate(taffy::geometry::Point { x: left + xs[c.col], y: top + ys[c.row] });
                    lost.append(&mut l);
                    b.put(c.at, [left + xs[c.col], top + ys[c.row]], Size { width: size.width, height: tall });
                }
                let across = xs[self.cols] - self.gap[0] * 2.0;
                let mut seen = HashSet::new();
                for (i, r) in self.rows.iter().enumerate() {
                    if let Some(n) = r.node {
                        rects.push((n, [left + self.gap[0], top + ys[i], across, talls[i]]));
                    }
                    if let Some(g) = r.group.filter(|g| seen.insert(*g)) {
                        let last = self.rows.iter().rposition(|o| o.group == Some(g)).unwrap_or(i);
                        rects.push((g, [left + self.gap[0], top + ys[i], across, ys[last + 1] - self.gap[1] - ys[i]]));
                    }
                }
            }
            let mut y = *ys.last().unwrap();
            for cap in &self.captions {
                if under(b, *cap) {
                    y += caption(b, *cap, top + y);
                }
            }
            Size { width: wide, height: y }
        });
        out.oof_candidates.append(&mut lost);
        out.size.width = out.size.width.max(least + left + right);
        if whole {
            b.all[me].laid = Some(Laid { spans: rects, ..Default::default() });
        }
        out
    }
}
