use gryt_core::page_list::{Held, Rect, Touch, cross};
use gryt_page::draw::Spot;
use std::collections::HashMap;

// One thing on the page, where our layout has it and where Chromium does.
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub here: Rect,
    pub there: Rect,
    pub fixed: bool,
    // What it scrolls and sticks with in each.
    pub held: Held,
    pub inner: Option<u16>,
}

// Where a pair is once its boxes have scrolled, here and there, and what's seen of it.
pub type Now = [(Rect, Rect); 2];

// From our own layout of a page to Chromium's, and back. They differ a little, as fonts do.
#[derive(Debug, Default)]
pub struct Map {
    // From the back to the front.
    pairs: Vec<Pair>,
    // Those of them that are films, canvases and pages inside the page.
    things: Vec<Pair>,
    // How far down the page something is in each, from the top.
    down: Vec<[f32; 2]>,
}

fn inside(r: Rect, p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

// The most of them that go down in both. One menu that's far from where it is in the other would fold the page otherwise.
fn both_down(all: &[[f32; 2]]) -> Vec<[f32; 2]> {
    // For each length, which one a row that long can end on with the least room taken, and what comes before each.
    let (mut ends, mut before): (Vec<usize>, Vec<Option<usize>>) = (vec![], vec![None; all.len()]);
    for (i, d) in all.iter().enumerate() {
        let n = ends.partition_point(|e| all[*e][1] < d[1] && all[*e][0] < d[0]);
        before[i] = n.checked_sub(1).map(|n| ends[n]);
        if n == ends.len() { ends.push(i) } else if all[ends[n]][1] > d[1] { ends[n] = i }
    }
    let mut row: Vec<[f32; 2]> = std::iter::successors(ends.last().copied(), |i| before[*i]).map(|i| all[i]).collect();
    row.reverse();
    row
}

impl Map {
    // `spots` is where our layout has each element, in the order Chromium numbers the lines of one that goes over many.
    pub fn new(things: &[Touch], touch: &[Touch], spots: &[Spot], tall: [f32; 2]) -> Map {
        let mut ours: HashMap<i64, Vec<Spot>> = HashMap::new();
        spots.iter().for_each(|s| ours.entry(s.of).or_default().push(*s));
        let mut seen: HashMap<i64, usize> = HashMap::new();
        let mut pair = |t: &Touch| {
            let all = ours.get(&t.of)?;
            let n = seen.entry(t.of).or_default();
            let Spot { at: here, fixed, held, .. } = all[(*n).min(all.len() - 1)];
            *n += 1;
            (fixed == t.fixed && here[2] > 0.0 && here[3] > 0.0 && t.at[2] > 0.0 && t.at[3] > 0.0).then_some(Pair { here, there: t.at, fixed, held, inner: t.inner })
        };
        let things: Vec<Pair> = things.iter().filter_map(&mut pair).collect();
        let pairs: Vec<Pair> = things.iter().copied().chain(touch.iter().filter_map(pair)).collect();
        let mut down: Vec<[f32; 2]> = pairs.iter().filter(|p| !p.fixed && p.held == [None; 2] && p.inner.is_none()).map(|p| [p.here[1], p.there[1]]).collect();
        down.extend([[0.0, 0.0], tall]);
        down.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        Map { pairs, things, down: both_down(&down) }
    }

    // How far down this is in the other layout.
    pub fn down(&self, y: f32, back: bool) -> f32 {
        let (a, b) = if back { (1, 0) } else { (0, 1) };
        let i = self.down.partition_point(|d| d[a] <= y);
        let Some(from) = i.checked_sub(1).map(|i| self.down[i]) else { return y };
        let Some(to) = self.down.get(i) else { return y - from[a] + from[b] };
        from[b] + (y - from[a]) / (to[a] - from[a]) * (to[b] - from[b])
    }

    // The same spot on the same thing in the other layout. `at` is in the window, and `from` and `to` are how far each has scrolled.
    pub fn across(&self, at: [f32; 2], from: [f32; 2], to: [f32; 2], back: bool, now: impl Fn(&Pair) -> Now) -> [f32; 2] {
        let on = [at[0] + from[0], at[1] + from[1]];
        let hit = self.pairs.iter().rev().map(|p| (p, now(p))).find(|(p, n)| inside(n[usize::from(back)].1, if p.fixed { at } else { on }));
        let Some((p, sides)) = hit else { return [on[0] - to[0], self.down(on[1], back) - to[1]] };
        let (a, b) = (sides[usize::from(back)].0, sides[usize::from(!back)].0);
        let p0 = if p.fixed { at } else { on };
        let goal = [0, 1].map(|i| b[i] + (p0[i] - a[i]) / a[i + 2] * b[i + 2]);
        if p.fixed { goal } else { [goal[0] - to[0], goal[1] - to[1]] }
    }

    // The same things, where our layout has them.
    pub fn moved(&self, all: &[Touch]) -> Vec<Touch> {
        all.iter().filter_map(|t| {
            let near = self.pairs.iter().find(|p| p.there == t.at && p.fixed == t.fixed && p.inner == t.inner);
            // In a page inside the page, which only Chromium lays out.
            let around = self.things.iter().filter(|_| near.is_none()).find(|p| p.inner == t.inner && p.fixed == t.fixed && cross(p.there, t.at) == t.at);
            if let Some(p) = around {
                let at = [t.at[0] + p.here[0] - p.there[0], t.at[1] + p.here[1] - p.there[1], t.at[2], t.at[3]];
                return Some(Touch { at, inner: p.held[0], sticky: p.held[1], ..t.clone() });
            }
            // Its box may be another one here, or none.
            if near.is_none() && t.inner.is_some() {
                return None;
            }
            let at = near.map_or([t.at[0], self.down(t.at[1], true), t.at[2], t.at[3]], |p| p.here);
            let [inner, sticky] = near.map_or([None; 2], |p| p.held);
            Some(Touch { at: if near.is_none() && t.fixed { t.at } else { at }, inner, sticky, ..t.clone() })
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_list::Point;

    use super::*;

    fn touch(of: i64, at: Rect, fixed: bool) -> Touch {
        Touch { at, fixed, kind: Point::Press, of, inner: None, sticky: None }
    }

    fn spot(of: i64, at: Rect, fixed: bool) -> Spot {
        Spot { of, at, fixed, held: [None; 2] }
    }

    fn still(p: &Pair) -> Now {
        [(p.here, p.here), (p.there, p.there)]
    }

    fn map() -> Map {
        // Our page is 100 taller above the button, and the link goes over two lines in both.
        let theirs = [touch(1, [10.0, 400.0, 40.0, 20.0], false), touch(2, [0.0, 600.0, 50.0, 10.0], false), touch(2, [0.0, 610.0, 20.0, 10.0], false), touch(3, [0.0, 0.0, 100.0, 30.0], true)];
        let ours = [spot(1, [20.0, 500.0, 80.0, 20.0], false), spot(2, [0.0, 700.0, 60.0, 10.0], false), spot(2, [0.0, 710.0, 10.0, 10.0], false), spot(3, [0.0, 0.0, 100.0, 60.0], true)];
        Map::new(&[], &theirs, &ours, [1100.0, 1000.0])
    }

    #[test]
    fn a_click_lands_on_the_same_part_of_the_same_thing() {
        let m = map();
        assert_eq!(m.across([60.0, 105.0], [0.0, 400.0], [0.0, 320.0], false, still), [30.0, 85.0]);
        assert_eq!(m.across([5.0, 315.0], [0.0, 400.0], [0.0, 320.0], false, still), [10.0, 295.0], "on the second line");
        assert_eq!(m.across([50.0, 30.0], [0.0, 400.0], [0.0, 320.0], false, still), [50.0, 15.0], "what stays in the window");
    }

    #[test]
    fn and_back_again() {
        let m = map();
        let there = m.across([60.0, 105.0], [0.0, 400.0], [0.0, 320.0], false, still);
        assert_eq!(m.across(there, [0.0, 320.0], [0.0, 400.0], true, still), [60.0, 105.0]);
        assert_eq!(m.down(m.down(450.0, false), true), 450.0);
    }

    #[test]
    fn between_two_things_it_is_as_far_along_in_both() {
        let m = map();
        assert_eq!([m.down(0.0, false), m.down(250.0, false), m.down(600.0, false), m.down(1100.0, false), m.down(1200.0, false)], [0.0, 200.0, 500.0, 1000.0, 1100.0]);
    }

    #[test]
    fn one_that_is_further_up_in_ours_folds_nothing() {
        let m = Map::new(&[], &[touch(1, [0.0, 100.0, 9.0, 9.0], false), touch(2, [500.0, 50.0, 9.0, 9.0], false)], &[spot(1, [0.0, 100.0, 9.0, 9.0], false), spot(2, [500.0, 200.0, 9.0, 9.0], false)], [300.0, 300.0]);
        assert!([0.0, 100.0, 150.0, 200.0, 299.0].windows(2).all(|y| m.down(y[0], false) < m.down(y[1], false)));
    }

    #[test]
    fn one_that_is_far_off_doesnt_pull_the_rest_along() {
        let at = |y: f32| [0.0, y, 9.0, 9.0];
        let (mut theirs, mut ours) = (vec![touch(99, at(900.0), false)], vec![spot(99, at(100.0), false)]);
        for i in 1..9 {
            theirs.push(touch(i, at(i as f32 * 100.0 + 5.0), false));
            ours.push(spot(i, at(i as f32 * 100.0 + 10.0), false));
        }
        let m = Map::new(&[], &theirs, &ours, [1000.0, 1000.0]);
        assert_eq!([m.down(310.0, false), m.down(810.0, false)], [305.0, 805.0]);
        assert_eq!(both_down(&[]), Vec::<[f32; 2]>::new());
    }

    #[test]
    fn things_to_press_are_where_they_are_drawn() {
        let t = [touch(1, [10.0, 400.0, 40.0, 20.0], false), touch(9, [7.0, 200.0, 5.0, 5.0], false), touch(8, [7.0, 200.0, 5.0, 5.0], true)];
        assert_eq!(map().moved(&t).iter().map(|t| t.at).collect::<Vec<_>>(), [[20.0, 500.0, 80.0, 20.0], [7.0, 250.0, 5.0, 5.0], [7.0, 200.0, 5.0, 5.0]]);
    }

    #[test]
    fn one_in_a_box_is_hit_where_it_is_seen_and_folds_nothing() {
        let there = Touch { inner: Some(4), ..touch(1, [0.0, 50.0, 10.0, 10.0], false) };
        let m = Map::new(&[], &[there.clone()], &[Spot { held: [Some(2), None], ..spot(1, [0.0, 900.0, 20.0, 20.0], false) }], [300.0, 300.0]);
        let now = |p: &Pair| [([0.0, 100.0, 20.0, 20.0], [0.0, 110.0, 20.0, 10.0]), (p.there, p.there)];
        assert_eq!(m.across([10.0, 115.0], [0.0; 2], [0.0; 2], false, now), [5.0, 57.5]);
        assert_eq!(m.across([10.0, 105.0], [0.0; 2], [0.0; 2], false, now), [10.0, 105.0], "that part is cut off");
        let moved = m.moved(&[there.clone(), Touch { at: [1.0; 4], ..there }]);
        assert_eq!(moved.iter().map(|t| (t.at[1], t.inner)).collect::<Vec<_>>(), [(900.0, Some(2))], "one whose box isn't known is left out");
    }

    #[test]
    fn a_page_inside_the_page_moves_with_all_that_is_in_it() {
        let frame = touch(7, [0.0, 100.0, 50.0, 50.0], false);
        let m = Map::new(&[frame], &[], &[spot(7, [10.0, 140.0, 50.0, 50.0], false)], [300.0, 300.0]);
        assert_eq!(m.moved(&[touch(8, [5.0, 110.0, 9.0, 9.0], false)])[0].at, [15.0, 150.0, 9.0, 9.0]);
        assert_eq!(m.across([15.0, 150.0], [0.0; 2], [0.0; 2], false, still), [5.0, 110.0]);
    }
}
