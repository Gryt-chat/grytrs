//! `lib/bentoLayout.ts`, ported line for line.
//!
//! The bento rule for voice tiles: they fill the area, but never past 16:9 or
//! 9:16. Screen shares get the most room, then cameras, then people without
//! one.
//!
//! This is the default tile layout, not an alternative to the grid — see
//! `findings/voice-view.md`. It searches candidate splits and scores each one
//! by how far every tile ends up from the shape it wants, so the numbers in
//! `shape_cost` are the whole rule. Changing one changes which layout wins.
//!
//! `f64` throughout, where the rest of the layout code is `f32`: the search
//! picks a winner by comparing costs that are often close, and the summed
//! logarithms are what decides a near-tie.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Share,
    Cam,
    Avatar,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    /// Width over height of the picture; a phone's front camera is 9:16.
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    pub id: String,
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn target(kind: Kind) -> f64 {
    match kind {
        Kind::Share | Kind::Cam => 16.0 / 9.0,
        Kind::Avatar => 1.0,
    }
}

fn weight(kind: Kind) -> f64 {
    match kind {
        Kind::Share => 6.0,
        Kind::Cam => 3.0,
        Kind::Avatar => 1.0,
    }
}

const MIN_SIDE: f64 = 72.0;
/// No tile wider than 16:9 or taller than 9:16, whatever room is left over.
const MAX_RATIO: f64 = 16.0 / 9.0;
const MIN_RATIO: f64 = 9.0 / 16.0;

/// `item.ratio || TARGET[item.kind]`. A zero ratio is falsy in the original,
/// so it falls through to the kind's own shape rather than dividing by it.
fn shape_of(item: &Item) -> f64 {
    match item.ratio {
        Some(r) if r != 0.0 && !r.is_nan() => r,
        _ => target(item.kind),
    }
}

fn off_by(a: f64, b: f64) -> f64 {
    (a / b).ln().abs()
}

fn shape_cost(item: &Item, ratio: f64) -> f64 {
    let d = off_by(ratio, shape_of(item));
    match item.kind {
        // A camera crops to about 4:3 at most; a share is shown whole, so
        // off-shape only costs bars.
        Kind::Cam => 3.0 * d + if d > 1.35_f64.ln() { 400.0 } else { 0.0 },
        Kind::Share => 6.0 * d + if d > 1.6_f64.ln() { 300.0 } else { 0.0 },
        Kind::Avatar => {
            if ratio < 0.6 || ratio > 2.0 {
                60.0 + 20.0 * d
            } else {
                0.2 * d
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Box_ {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Equal lines across a box, each filled edge to edge, in whichever line
/// count fits best.
fn fill_lines(
    items: &[Item],
    b: Box_,
    gap: f64,
    out: &mut Vec<Rect>,
    horizontal: bool,
    even: bool,
) -> f64 {
    if items.is_empty() {
        return 0.0;
    }
    // In the even grid people take the cameras' shape, so every cell matches.
    let even_shape = items
        .iter()
        .find(|i| i.kind != Kind::Avatar)
        .map(shape_of)
        .unwrap_or(16.0 / 9.0);
    let want = |it: &Item| -> f64 {
        if it.kind != Kind::Avatar {
            return shape_of(it);
        }
        if even { even_shape } else { 1.0 }
    };
    let along = if horizontal { b.width } else { b.height };
    let across = if horizontal { b.height } else { b.width };

    let mut best: Option<(f64, usize, usize, f64)> = None;
    for tries in 1..=items.len() {
        let per = items.len().div_ceil(tries);
        let lines = items.len().div_ceil(per);
        let thick = (across - (lines as f64 - 1.0) * gap) / lines as f64;
        let mut cost = 0.0;
        for l in 0..lines {
            let row = &items[l * per..((l + 1) * per).min(items.len())];
            let sum: f64 = row.iter().map(&want).sum();
            let room = along - (row.len() as f64 - 1.0) * gap;
            for it in row {
                let len = room * want(it) / sum;
                cost += shape_cost(it, if horizontal { len / thick } else { thick / len });
            }
        }
        if best.is_none_or(|(c, _, _, _)| cost < c) {
            best = Some((cost, per, lines, thick));
        }
    }
    let Some((cost, per, lines, thick)) = best else {
        return 0.0;
    };

    for l in 0..lines {
        let row = &items[l * per..((l + 1) * per).min(items.len())];
        let sum: f64 = row.iter().map(&want).sum();
        let room = along - (row.len() as f64 - 1.0) * gap;
        let mut pos = 0.0;
        for it in row {
            let len = room * want(it) / sum;
            let offset = l as f64 * (thick + gap);
            out.push(if horizontal {
                Rect {
                    id: it.id.clone(),
                    kind: it.kind,
                    x: b.x + pos,
                    y: b.y + offset,
                    width: len,
                    height: thick,
                }
            } else {
                Rect {
                    id: it.id.clone(),
                    kind: it.kind,
                    x: b.x + offset,
                    y: b.y + pos,
                    width: thick,
                    height: len,
                }
            });
            pos += len + gap;
        }
    }
    cost
}

pub fn compute(items: &[Item], width: f64, height: f64, gap: f64) -> Vec<Rect> {
    if items.is_empty() || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }

    let top = [Kind::Share, Kind::Cam]
        .into_iter()
        .find(|k| items.iter().any(|i| i.kind == *k))
        .unwrap_or(Kind::Avatar);
    let main: Vec<Item> = items.iter().filter(|i| i.kind == top).cloned().collect();
    let mut rest: Vec<Item> = items.iter().filter(|i| i.kind != top).cloned().collect();
    // Heaviest first, and stable, so two of a kind keep the order they came in.
    rest.sort_by(|a, b| {
        weight(b.kind)
            .partial_cmp(&weight(a.kind))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let whole = Box_ { x: 0.0, y: 0.0, width, height };
    let mut candidates: Vec<(f64, Vec<Rect>)> = Vec::new();

    if top != Kind::Share {
        let mut rects = Vec::new();
        let all: Vec<Item> = main.iter().chain(rest.iter()).cloned().collect();
        let cost = fill_lines(&all, whole, gap, &mut rects, true, true);
        candidates.push((cost, rects));
    }

    if rest.is_empty() {
        let mut rects = Vec::new();
        let cost = fill_lines(&main, whole, gap, &mut rects, true, false);
        candidates.push((cost, rects));
    } else {
        let w_main: f64 = main.iter().map(|i| weight(i.kind)).sum();
        let w_rest: f64 = rest.iter().map(|i| weight(i.kind)).sum();
        let weighted = (w_main / (w_main + w_rest)).clamp(0.55, 0.85);
        // The same accumulation the original does, rather than a count of
        // steps: both run on IEEE doubles, so the candidate set matches.
        let mut f = 0.25_f64;
        while f <= 0.92 {
            let mh = ((height - gap) * f).round();
            let mw = ((width - gap) * f).round();
            let drift = 4.0 * (f - weighted).abs();

            let mut rects = Vec::new();
            let cost = fill_lines(
                &main,
                Box_ { x: 0.0, y: 0.0, width, height: mh },
                gap,
                &mut rects,
                true,
                false,
            ) + fill_lines(
                &rest,
                Box_ { x: 0.0, y: mh + gap, width, height: height - mh - gap },
                gap,
                &mut rects,
                true,
                false,
            );
            candidates.push((cost + drift, rects));

            let mut rects = Vec::new();
            let cost = fill_lines(
                &main,
                Box_ { x: 0.0, y: 0.0, width: mw, height },
                gap,
                &mut rects,
                true,
                false,
            ) + fill_lines(
                &rest,
                Box_ { x: mw + gap, y: 0.0, width: width - mw - gap, height },
                gap,
                &mut rects,
                false,
                false,
            );
            candidates.push((cost + drift, rects));

            f += 0.01;
        }
    }

    for (cost, rects) in candidates.iter_mut() {
        let areas = |k: Kind| -> Vec<f64> {
            rects
                .iter()
                .filter(|r| r.kind == k)
                .map(|r| r.width * r.height)
                .collect()
        };
        let max = |k: Kind| areas(k).into_iter().fold(0.0_f64, f64::max);
        let min = |k: Kind| areas(k).into_iter().fold(f64::INFINITY, f64::min);
        // A share is clearly the biggest thing; a camera is never smaller
        // than a person without one.
        if !areas(Kind::Share).is_empty()
            && min(Kind::Share) < 1.5 * max(Kind::Cam).max(max(Kind::Avatar))
        {
            *cost += 1000.0;
        }
        if !areas(Kind::Cam).is_empty() && min(Kind::Cam) < 0.9 * max(Kind::Avatar) {
            *cost += 1000.0;
        }
        if rects.iter().any(|r| r.width.min(r.height) < MIN_SIDE) {
            *cost += 200.0;
        }
    }

    // `reduce((a, b) => b.cost < a.cost ? b : a)`: the first of a tie wins.
    let winner = candidates
        .into_iter()
        .reduce(|a, b| if b.0 < a.0 { b } else { a })
        .map(|(_, rects)| rects)
        .unwrap_or_default();
    clamp_shapes(winner, width, height, gap)
}

/// Shrinks tiles past 16:9 or 9:16 to the limit; a lone column or row is
/// packed and centred again.
fn clamp_shapes(rects: Vec<Rect>, width: f64, height: f64, gap: f64) -> Vec<Rect> {
    if rects.is_empty() {
        return rects;
    }
    let clamped: Vec<Rect> = rects
        .iter()
        .map(|r| {
            if r.width / r.height > MAX_RATIO {
                let w = r.height * MAX_RATIO;
                return Rect { x: r.x + (r.width - w) / 2.0, width: w, ..r.clone() };
            }
            if r.width / r.height < MIN_RATIO {
                let h = r.width / MIN_RATIO;
                return Rect { y: r.y + (r.height - h) / 2.0, height: h, ..r.clone() };
            }
            r.clone()
        })
        .collect();

    // Measured on the unclamped rects, the way the original does: the test is
    // whether the search put everything in one line, not what the clamp left.
    let one_column = rects
        .iter()
        .all(|r| r.x == rects[0].x && r.width == rects[0].width);
    let one_row = rects
        .iter()
        .all(|r| r.y == rects[0].y && r.height == rects[0].height);

    if one_column {
        let total: f64 = clamped.iter().map(|r| r.height).sum::<f64>()
            + gap * (clamped.len() as f64 - 1.0);
        let mut y = (height - total) / 2.0;
        return clamped
            .into_iter()
            .map(|r| {
                let placed = Rect { y, ..r.clone() };
                y += r.height + gap;
                placed
            })
            .collect();
    }
    if one_row {
        let total: f64 = clamped.iter().map(|r| r.width).sum::<f64>()
            + gap * (clamped.len() as f64 - 1.0);
        let mut x = (width - total) / 2.0;
        return clamped
            .into_iter()
            .map(|r| {
                let placed = Rect { x, ..r.clone() };
                x += r.width + gap;
                placed
            })
            .collect();
    }
    clamped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, kind: Kind) -> Item {
        Item { id: id.into(), kind, ratio: None }
    }

    fn of<'a>(rects: &'a [Rect], id: &str) -> &'a Rect {
        rects.iter().find(|r| r.id == id).expect("a rect")
    }

    fn area(r: &Rect) -> f64 {
        r.width * r.height
    }

    #[test]
    fn nothing_to_lay_out_is_nothing() {
        assert!(compute(&[], 800.0, 600.0, 12.0).is_empty());
        assert!(compute(&[item("a", Kind::Cam)], 0.0, 600.0, 12.0).is_empty());
        assert!(compute(&[item("a", Kind::Cam)], 800.0, -1.0, 12.0).is_empty());
    }

    #[test]
    fn one_tile_takes_the_whole_box_while_the_box_is_a_shape_it_can_have() {
        // 800x600 is 4:3, inside both limits, so nothing is clamped and the
        // tile is full bleed. The shape a `cam` wants only decides how space
        // is split between tiles in a line; alone, it takes everything.
        let rects = compute(&[item("a", Kind::Cam)], 800.0, 600.0, 12.0);
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!((r.x, r.y, r.width, r.height), (0.0, 0.0, 800.0, 600.0));
    }

    #[test]
    fn one_tile_in_a_long_box_is_shrunk_to_the_limit_and_centred() {
        let rects = compute(&[item("a", Kind::Cam)], 1600.0, 400.0, 12.0);
        let r = &rects[0];
        assert!((r.width / r.height - MAX_RATIO).abs() < 1e-9, "{r:?}");
        // The clamp centres what it shrank, along the axis it shrank.
        assert!((r.x + r.width / 2.0 - 800.0).abs() < 1e-6, "{r:?}");
    }

    #[test]
    fn a_share_gets_clearly_the_most_room() {
        let items = vec![
            item("s", Kind::Share),
            item("a", Kind::Avatar),
            item("b", Kind::Avatar),
        ];
        let rects = compute(&items, 1000.0, 700.0, 12.0);
        let share = area(of(&rects, "s"));
        let biggest_other = area(of(&rects, "a")).max(area(of(&rects, "b")));
        assert!(share >= 1.5 * biggest_other, "{share} vs {biggest_other}");
    }

    #[test]
    fn a_camera_is_never_smaller_than_a_person_without_one() {
        let items = vec![
            item("c", Kind::Cam),
            item("a", Kind::Avatar),
            item("b", Kind::Avatar),
            item("d", Kind::Avatar),
        ];
        let rects = compute(&items, 1000.0, 700.0, 12.0);
        let cam = area(of(&rects, "c"));
        let avatars = ["a", "b", "d"]
            .iter()
            .map(|id| area(of(&rects, id)))
            .fold(0.0_f64, f64::max);
        assert!(cam >= 0.9 * avatars, "{cam} vs {avatars}");
    }

    #[test]
    fn every_tile_stays_inside_the_allowed_shapes() {
        for n in 1..=9 {
            let items: Vec<Item> = (0..n)
                .map(|i| item(&format!("a{i}"), Kind::Avatar))
                .collect();
            let rects = compute(&items, 900.0, 640.0, 12.0);
            assert_eq!(rects.len(), n);
            for r in &rects {
                let ratio = r.width / r.height;
                assert!(
                    ratio <= MAX_RATIO + 1e-9 && ratio >= MIN_RATIO - 1e-9,
                    "{n} people: {r:?} is {ratio}"
                );
            }
        }
    }

    #[test]
    fn a_phones_front_camera_takes_its_own_shape_when_it_shares_a_line() {
        let tall = Item { id: "p".into(), kind: Kind::Cam, ratio: Some(9.0 / 16.0) };
        let wide = Item { id: "w".into(), kind: Kind::Cam, ratio: Some(16.0 / 9.0) };
        let rects = compute(&[tall, wide], 1200.0, 500.0, 12.0);
        // Line space is handed out in proportion to the shape each one wants,
        // so the 9:16 camera gets a narrower slot than the 16:9 one.
        assert!(of(&rects, "p").width < of(&rects, "w").width, "{rects:?}");
    }

    #[test]
    fn a_zero_ratio_falls_through_to_the_kinds_own_shape() {
        let zero = Item { id: "z".into(), kind: Kind::Cam, ratio: Some(0.0) };
        assert_eq!(shape_of(&zero), 16.0 / 9.0);
    }

    #[test]
    fn nothing_lands_outside_the_box() {
        let items: Vec<Item> = (0..6)
            .map(|i| item(&format!("a{i}"), if i == 0 { Kind::Cam } else { Kind::Avatar }))
            .collect();
        let rects = compute(&items, 900.0, 640.0, 12.0);
        for r in &rects {
            assert!(r.x >= -1e-6 && r.y >= -1e-6, "{r:?}");
            assert!(r.x + r.width <= 900.0 + 1e-6, "{r:?}");
            assert!(r.y + r.height <= 640.0 + 1e-6, "{r:?}");
        }
    }

    #[test]
    fn a_narrow_panel_stacks_rather_than_shrinking_past_the_floor() {
        // Preset 1's grid area. Four people there is a column of pairs, not a
        // row of four 60px slivers.
        let items: Vec<Item> = (0..4)
            .map(|i| item(&format!("a{i}"), Kind::Avatar))
            .collect();
        let rects = compute(&items, 320.0, 620.0, 12.0);
        let widest = rects.iter().map(|r| r.width).fold(0.0_f64, f64::max);
        assert!(widest > 100.0, "widest was {widest}");
    }
}
