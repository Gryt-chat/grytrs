use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use std::sync::Arc;

use gryt_core::page_list::{Change, Item, Page, Text, What};

// Which thing it's in, and which part of that.
pub type Part = (i64, usize);

// In how long something takes: it's at the same speed all the way, as one of many steps.
pub const EVEN: u16 = 0x8000;

struct Fade {
    from: Item,
    to: Item,
    since: Instant,
    lasts: Duration,
    even: bool,
}

// Things on their way from one look to another, as the site's own transitions take them.
#[derive(Default)]
pub struct Fades {
    doc: i64,
    on: HashMap<Part, Fade>,
}

impl Fades {
    // Forgets a page that's gone, and whatever isn't on this one any more.
    pub fn keep(&mut self, doc: i64, there: impl FnOnce() -> HashSet<Part>) {
        if std::mem::replace(&mut self.doc, doc) != doc {
            self.on.clear();
        }
        if !self.on.is_empty() {
            let there = there();
            self.on.retain(|p, _| there.contains(p));
        }
    }

    // How it looks now, when it should end up like this.
    pub fn look(&mut self, part: Part, c: &Change, to: &Item, now: Instant) -> Item {
        let resting = *to == c.rest;
        let lasts = Duration::from_millis(if gryt_core::spring::reduced() { 0 } else { c.ms[usize::from(resting)].into() });
        let from = match self.on.get(&part) {
            Some(f) if f.to == *to => None,
            Some(f) => Some(f.now(now)),
            None if resting => return to.clone(),
            None => Some(c.rest.clone()),
        };
        if let Some(from) = from {
            self.on.insert(part, Fade { from, to: to.clone(), since: now, lasts, even: false });
        }
        let f = &self.on[&part];
        if now.duration_since(f.since) < f.lasts {
            return f.now(now);
        }
        if resting {
            self.on.remove(&part);
        }
        to.clone()
    }

    // True while something still has some way to go.
    pub fn going(&self, now: Instant) -> bool {
        self.on.values().any(|f| now.duration_since(f.since) < f.lasts)
    }
}

// A page that our own layout drew again. What looks different gets there as slowly as its style says.
#[derive(Default)]
pub struct Turns {
    page: Option<Arc<Page>>,
    on: HashMap<usize, Fade>,
}

impl Turns {
    // How things look now, by their number in the list. Those not in it are as the page has them.
    pub fn step(&mut self, page: &Arc<Page>, lasts: &[u16], now: Instant) -> HashMap<usize, Item> {
        if !self.page.as_ref().is_some_and(|p| Arc::ptr_eq(p, page)) {
            let old = self.page.replace(page.clone()).filter(|p| p.doc == page.doc && p.view == page.view && !gryt_core::spring::reduced());
            let mut was = std::mem::take(&mut self.on);
            for (a, b) in old.iter().flat_map(|old| pairs(&old.items, &page.items)) {
                let to = &page.items[b];
                let going = was.remove(&a);
                if let Some(f) = going.as_ref().filter(|f| f.to == *to) {
                    self.on.insert(b, Fade { from: f.from.clone(), to: to.clone(), ..*f });
                    continue;
                }
                let from = going.map_or_else(|| old.as_ref().unwrap().items[a].clone(), |f| f.now(now));
                let ms = lasts.get(b).copied().unwrap_or(0);
                let (even, lasts) = (ms & EVEN != 0, Duration::from_millis((ms & !EVEN).into()));
                if from != *to && !lasts.is_zero() {
                    self.on.insert(b, Fade { from, to: to.clone(), since: now, lasts, even });
                }
            }
        }
        self.on.retain(|_, f| now.duration_since(f.since) < f.lasts);
        self.on.iter().map(|(n, f)| (*n, f.now(now))).collect()
    }
}

// The same things in both lists, by their number in each.
fn pairs(a: &[Item], b: &[Item]) -> Vec<(usize, usize)> {
    let alike = |a: &Item, b: &Item| match (&a.what, &b.what) {
        (What::Text(a), What::Text(b)) => a.text == b.text,
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    let first = a.iter().zip(b).take_while(|(a, b)| alike(a, b)).count();
    let last = a[first..].iter().rev().zip(b[first..].iter().rev()).take_while(|(a, b)| alike(a, b)).count();
    (0..first).map(|i| (i, i)).chain((1..=last).map(|i| (a.len() - i, b.len() - i))).collect()
}

impl Fade {
    fn now(&self, now: Instant) -> Item {
        let t = now.duration_since(self.since).as_secs_f32() / self.lasts.as_secs_f32().max(0.001);
        // What CSS calls "ease", which is what a site gets when it doesn't say.
        if t >= 1.0 { self.to.clone() } else { mixed(&self.from, &self.to, if self.even { t } else { crate::theme::cubic_bezier(0.25, 0.1, 0.25, 1.0, t) }) }
    }
}

fn mixed(a: &Item, b: &Item, t: f32) -> Item {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let all = |a: [f32; 4], b: [f32; 4]| [0, 1, 2, 3].map(|i| mix(a[i], b[i]));
    let what = match (&a.what, &b.what) {
        (What::Box { round: r, fill: f }, What::Box { round, fill }) => What::Box { round: all(*r, *round), fill: blend(*f, *fill, t) },
        (What::Border { round: r, wide: w, color: c }, What::Border { round, wide, color }) => What::Border { round: all(*r, *round), wide: all(*w, *wide), color: [0, 1, 2, 3].map(|i| blend(c[i], color[i], t)) },
        (What::Shadow { round: r, color: c, x: ax, y: ay, blur: ab, spread: s }, What::Shadow { round, color, x, y, blur, spread }) => What::Shadow { round: all(*r, *round), color: blend(*c, *color, t), x: mix(*ax, *x), y: mix(*ay, *y), blur: mix(*ab, *blur), spread: mix(*s, *spread) },
        (What::Text(a), What::Text(b)) => What::Text(Text { color: blend(a.color, b.color, t), size: mix(a.size, b.size), ..b.clone() }),
        (What::Stencil { color: c, .. }, What::Stencil { picture, color, fit }) => What::Stencil { picture: picture.clone(), color: blend(*c, *color, t), fit: *fit },
        (_, b) => b.clone(),
    };
    let turn = match (a.turn, b.turn) {
        (None, None) => None,
        (a, b) => Some(all(a.unwrap_or([1.0, 0.0, 0.0, 1.0]), b.unwrap_or([1.0, 0.0, 0.0, 1.0]))),
    };
    Item { at: all(a.at, b.at), clip: all(a.clip, b.clip), fade: mix(a.fade, b.fade), turn, what, ..b.clone() }
}

// See-through ones weigh less, as in a browser, or red fading from nothing would start out black.
fn blend(a: u32, b: u32, t: f32) -> u32 {
    let (a, b) = (a.to_be_bytes().map(f32::from), b.to_be_bytes().map(f32::from));
    let alpha = a[3] + (b[3] - a[3]) * t;
    let part = |i: usize| if alpha <= 0.0 { b[i] } else { (a[i] * a[3] * (1.0 - t) + b[i] * b[3] * t) / alpha };
    u32::from_be_bytes([part(0), part(1), part(2), alpha].map(|v| v.round().clamp(0.0, 255.0) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(fill: u32, x: f32) -> Item {
        Item { at: [x, 0.0, 10.0, 10.0], clip: [0.0, 0.0, 99.0, 99.0], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Box { round: [0.0; 4], fill } }
    }

    #[test]
    fn a_look_comes_and_goes_in_the_sites_own_time() {
        let c = Change { rest: item(0xff, 0.0), over: item(0xffff_ffff, 10.0), down: item(0xff, 0.0), ms: [200, 100], near: None };
        let (mut f, t) = (Fades::default(), Instant::now());
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut x = |to: &Item, ms: u64| (f.look((5, 0), &c, to, at(ms)).at[0], f.going(at(ms)));
        assert_eq!(x(&c.rest, 0), (0.0, false));
        let (start, going) = x(&c.over, 0);
        assert!(start < 0.01 && going);
        let (half, _) = x(&c.over, 100);
        assert!(half > 5.0 && half < 10.0, "{half}");
        assert!((x(&c.rest, 100).0 - half).abs() < 0.01, "it turns round where it is");
        assert!(x(&c.rest, 150).0 < half);
        assert_eq!(x(&c.rest, 201), (0.0, false));
        assert!(x(&c.over, 300).0 < 0.01);
        assert_eq!(x(&c.over, 501), (10.0, false));
        let all = || HashSet::from([(5, 0)]);
        f.keep(2, all);
        assert!(f.on.is_empty(), "another page");
        f.look((5, 0), &c, &c.over, t);
        f.keep(2, all);
        assert_eq!(f.on.len(), 1);
        f.keep(2, HashSet::new);
        assert!(f.on.is_empty(), "it went away");
    }

    #[test]
    fn nothing_fades_through_black() {
        assert_eq!([blend(0, 0xff00_00ff, 0.5), blend(0x0000_00ff, 0xffff_ffff, 0.5)], [0xff00_0080, 0x8080_80ff]);
    }

    #[test]
    fn a_page_drawn_again_turns_into_its_new_looks_from_where_it_was() {
        let page = |fills: &[u32]| Arc::new(Page { items: fills.iter().enumerate().map(|(n, f)| item(*f, n as f32)).collect(), ..Default::default() });
        let fill = |i: &Item| if let What::Box { fill, .. } = i.what { fill } else { 0 };
        let (mut t, start) = (Turns::default(), Instant::now());
        let ms = |n: u64| start + Duration::from_millis(n);
        let (rest, over) = (page(&[0x0000_00ff, 0x0000_00ff]), page(&[0xff00_00ff, 0xff00_00ff]));
        assert!(t.step(&rest, &[100, 0], start).is_empty());
        let now = t.step(&over, &[100, 0], start);
        assert_eq!((now.len(), fill(&now[&0])), (1, 0x0000_00ff), "the other one changes at once");
        let half = fill(&t.step(&over, &[100, 0], ms(50))[&0]);
        assert!(half > 0x1000_00ff && half < 0xff00_00ff);
        let back = t.step(&page(&[0x0000_00ff, 0x0000_00ff]), &[100, 0], ms(50));
        assert_eq!(fill(&back[&0]), half, "and turns around on the way");
        assert!(t.step(&over, &[100, 0], ms(60)).len() == 1 && t.step(&over, &[100, 0], ms(200)).is_empty());
    }
}
