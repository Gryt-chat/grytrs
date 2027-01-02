use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gryt_core::page_list::{Item, Page, Rect, What};

// Where something is on its way from one version of a list to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: Rect,
    pub clip: Rect,
    pub fade: f32,
}

impl Place {
    fn of(i: &Item) -> Place {
        Place { at: i.at, clip: i.clip, fade: i.fade }
    }

    fn toward(self, to: Place, t: f32) -> Place {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let all = |a: Rect, b: Rect| [0, 1, 2, 3].map(|i| mix(a[i], b[i]));
        Place { at: all(self.at, to.at), clip: all(self.clip, to.clip), fade: mix(self.fade, to.fade) }
    }
}

pub type Places = HashMap<usize, Place>;

const LEAST: Duration = Duration::from_millis(30);
const MOST: Duration = Duration::from_millis(250);

// A page comes a few times a second. What moved since the last one glides there instead of jumping.
#[derive(Default)]
pub struct Glide {
    page: Option<Arc<Page>>,
    from: Places,
    since: Option<Instant>,
    lasts: Duration,
}

impl Glide {
    // The places that aren't as in the page itself, and none when all is still.
    pub fn step(&mut self, page: &Arc<Page>, now: Instant) -> Places {
        if !self.page.as_ref().is_some_and(|p| Arc::ptr_eq(p, page)) {
            let shown = self.places(now);
            let gap = self.since.map_or(MOST, |s| now.duration_since(s));
            let old = self.page.replace(page.clone()).filter(|p| p.doc == page.doc && p.view == page.view && !gryt_core::spring::reduced());
            self.from = old.map(|old| moved(&old, page).into_iter().map(|(a, b)| (b, shown.get(&a).copied().unwrap_or(Place::of(&old.items[a])))).collect()).unwrap_or_default();
            (self.since, self.lasts) = (Some(now), gap.clamp(LEAST, MOST));
        }
        self.places(now)
    }

    fn places(&self, now: Instant) -> Places {
        let (Some(page), Some(since)) = (&self.page, self.since) else { return Places::new() };
        let t = now.duration_since(since).as_secs_f32() / self.lasts.as_secs_f32();
        if t >= 1.0 {
            return Places::new();
        }
        self.from.iter().map(|(n, from)| (*n, from.toward(Place::of(&page.items[*n]), t))).collect()
    }
}

fn same(a: &Item, b: &Item) -> bool {
    a.fixed == b.fixed && a.turn == b.turn && match (&a.what, &b.what) {
        (What::Canvas { id: a, .. }, What::Canvas { id: b, .. }) => a == b,
        (a, b) => a == b,
    }
}

// The things that are in both, by their number in each, and aren't where they were.
fn moved(old: &Page, new: &Page) -> Vec<(usize, usize)> {
    let (a, b) = (&old.items, &new.items);
    let first = a.iter().zip(b).take_while(|(a, b)| same(a, b)).count();
    let last = a[first..].iter().rev().zip(b[first..].iter().rev()).take_while(|(a, b)| same(a, b)).count();
    let pairs = (0..first).map(|i| (i, i)).chain((1..=last).map(|i| (a.len() - i, b.len() - i)));
    pairs
        .filter(|(i, j)| {
            let (from, to) = (Place::of(&a[*i]), Place::of(&b[*j]));
            // Something that went further than a window wasn't moved, but put somewhere else.
            from != to && [0, 1].iter().all(|n| (from.at[*n] - to.at[*n]).abs() < new.view[*n])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(x: f32, fill: u32) -> Item {
        Item { at: [x, 0.0, 10.0, 10.0], clip: [0.0, 0.0, 500.0, 500.0], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Box { round: [0.0; 4], fill } }
    }

    fn page(items: Vec<Item>) -> Arc<Page> {
        Arc::new(Page { doc: 1, view: [500.0, 500.0], items, ..Default::default() })
    }

    #[test]
    fn what_moved_glides_from_where_it_is_seen_and_then_rests() {
        let (mut g, t, ms) = (Glide::default(), Instant::now(), Duration::from_millis);
        assert!(g.step(&page(vec![item(0.0, 1), item(50.0, 2)]), t).is_empty(), "the first one is just there");
        let next = page(vec![item(100.0, 1), item(50.0, 2)]);
        assert_eq!(g.step(&next, t + ms(100))[&0].at[0], 0.0);
        let half = g.step(&next, t + ms(150));
        assert!(half.len() == 1 && (half[&0].at[0] - 50.0).abs() < 0.1);
        let again = page(vec![item(200.0, 1), item(50.0, 2)]);
        assert!((g.step(&again, t + ms(150))[&0].at[0] - 50.0).abs() < 0.1, "it goes on from there");
        assert!(g.step(&again, t + ms(450)).is_empty());
    }

    #[test]
    fn new_things_and_long_jumps_do_not_glide() {
        let old = page(vec![item(0.0, 1), item(0.0, 2), item(0.0, 3)]);
        let new = page(vec![item(9.0, 1), item(5.0, 7), item(5.0, 8), item(900.0, 3)]);
        assert_eq!(moved(&old, &new), [(0, 0)]);
    }
}
