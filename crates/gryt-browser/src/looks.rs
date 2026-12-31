use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use gryt_core::page_list::{Change, Item, Page, Point, React, What};
use serde_json::{Value, json};

use crate::hover::{Hover, around};
use crate::pages::Devtools;
use crate::translate::{self, Whose};

const AGAIN: Duration = Duration::from_millis(1200);
const AT_ONCE: usize = 120;
// Something that never looks the same twice isn't worth learning.
const TRIES: u8 = 3;
const MAX_GHOSTS: usize = 3000;
// What hovering starts is taken to its end, as a look is where it ends up.
const FINISH: &str = "for(const a of document.getAnimations())if(a instanceof CSSTransition&&!(a.currentTime>0))try{a.finish()}catch{}";

struct Known {
    rest: Vec<Item>,
    parts: Vec<Change>,
}

// How everything that can be pressed looks when it's pointed at and pressed, read before anybody does.
#[derive(Default)]
pub struct Looks {
    doc: i64,
    known: BTreeMap<i64, Known>,
    tries: HashMap<i64, u8>,
    // What's only there while something is hovered. It has to be in the list all the time, see-through.
    pub ghosts: HashSet<i64>,
    last: Option<Instant>,
}

impl Looks {
    pub fn reacts(&self) -> Vec<React> {
        self.known.iter().filter(|(_, k)| !k.parts.is_empty()).map(|(of, k)| React { of: *of, parts: k.parts.clone() }).collect()
    }

    // Lets go of what looks different now, and says what's near somebody and not known yet.
    fn wanted(&mut self, page: &Page, whose: &[Whose], busy: &BTreeSet<i64>) -> Vec<i64> {
        if self.doc != page.doc {
            *self = Looks { doc: page.doc, ..Default::default() };
        }
        let now = by_host(&page.items, whose);
        let tries = &mut self.tries;
        self.known.retain(|of, k| {
            let same = busy.contains(of) || now.get(of).is_some_and(|items| items.iter().map(|(_, i)| *i).eq(&k.rest));
            if !same && now.contains_key(of) {
                *tries.entry(*of).or_default() += 1;
            }
            same
        });
        let near = |at: &[f32; 4]| page.places.iter().any(|(_, [_, y])| at[1] < y + 2.0 * page.view[1] && at[1] + at[3] > y - page.view[1]);
        let mut seen = HashSet::new();
        page.touch.iter().flatten().filter(|t| t.kind == Point::Press && t.of != 0 && (t.fixed || near(&t.at))).map(|t| t.of).filter(|of| !busy.contains(of) && !self.known.contains_key(of) && self.tries.get(of).is_none_or(|n| *n < TRIES) && seen.insert(*of)).take(AT_ONCE).collect()
    }

    // True when the page has to be written again, with something see-through in it.
    pub async fn learn(&mut self, d: &mut Devtools, hover: &mut Hover, shot: &Value, busy: &BTreeSet<i64>, now: Instant) -> Result<bool, String> {
        let (page, whose) = translate::page_of(shot, &HashMap::new(), &self.ghosts);
        let want = self.wanted(&page, &whose, busy);
        if want.is_empty() || self.last.is_some_and(|at| now.duration_since(at) < AGAIN) {
            return Ok(false);
        }
        hover.start(d).await?;
        let ids: Vec<i64> = around(shot, &want).into_iter().filter(|id| !busy.contains(id)).collect();
        let Ok(names) = d.ask("DOM.pushNodesByBackendIdsToFrontend", json!({ "backendNodeIds": ids })).await else { return Ok(false) };
        let names: Vec<i64> = names["nodeIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|n| *n > 0).collect();
        let over = held(d, &names, &["hover"]).await;
        let down = held(d, &names, &["hover", "active"]).await;
        // Let go whatever happened, or the page would stay like that.
        held(d, &names, &[]).await?;
        self.last = Some(Instant::now());
        self.keep(&want, shot, &over?, &down?);
        Ok(true)
    }

    fn keep(&mut self, want: &[i64], rest: &Value, over: &Value, down: &Value) {
        for round in 0..2 {
            let [rest, over, down] = [rest, over, down].map(|s| translate::page_of(s, &HashMap::new(), &self.ghosts));
            let [a, b, c] = [&rest, &over, &down].map(|(p, w)| by_host(&p.items, w));
            let none = vec![];
            for of in want {
                let [a, b, c] = [&a, &b, &c].map(|m| m.get(of).unwrap_or(&none));
                if round == 0 {
                    let there: HashSet<i64> = a.iter().map(|(n, _)| *n).collect();
                    let new = b.iter().chain(c).map(|(n, _)| *n).filter(|n| !there.contains(n));
                    self.ghosts.extend(new.take(MAX_GHOSTS.saturating_sub(self.ghosts.len())));
                    continue;
                }
                let same = a.len() == b.len() && a.len() == c.len();
                let parts = if same { (0..a.len()).filter_map(|i| change(a[i], b[i], c[i])).collect() } else { vec![] };
                self.known.insert(*of, Known { rest: a.iter().map(|(_, i)| (*i).clone()).collect(), parts });
            }
        }
    }
}

fn by_host<'a>(items: &'a [Item], whose: &[Whose]) -> HashMap<i64, Vec<(i64, &'a Item)>> {
    let mut out: HashMap<i64, Vec<(i64, &Item)>> = HashMap::new();
    items.iter().zip(whose).filter(|(_, w)| w.host != 0).for_each(|(i, w)| out.entry(w.host).or_default().push((w.node, i)));
    out
}

// None when nothing changes, and when it isn't the same thing any more.
fn change((n, rest): (i64, &Item), (over_n, over): (i64, &Item), (down_n, down): (i64, &Item)) -> Option<Change> {
    let alike = |a: &Item, b: &Item| match (&a.what, &b.what) {
        (What::Text(a), What::Text(b)) => a.text == b.text,
        (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    let ok = n == over_n && n == down_n && alike(rest, over) && alike(rest, down) && (rest != over || rest != down);
    ok.then(|| Change { rest: rest.clone(), over: over.clone(), down: down.clone() })
}

async fn held(d: &mut Devtools, names: &[i64], on: &[&str]) -> Result<Value, String> {
    d.all("CSS.forcePseudoState", names.iter().map(|n| json!({ "nodeId": n, "forcedPseudoClasses": on })).collect()).await?;
    d.ask("Runtime.evaluate", json!({ "expression": FINISH })).await?;
    if on.is_empty() { Ok(Value::Null) } else { d.ask("DOMSnapshot.captureSnapshot", translate::ask()).await }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(fill: u32) -> Item {
        Item { at: [0.0, 0.0, 10.0, 10.0], clip: [0.0, 0.0, 99.0, 99.0], fade: 1.0, fixed: false, sticky: None, turn: None, what: What::Box { round: [0.0; 4], fill } }
    }

    #[test]
    fn a_look_is_kept_until_the_thing_itself_changes() {
        let touch = gryt_core::page_list::Touch { at: [0.0, 0.0, 10.0, 10.0], fixed: false, kind: Point::Press, of: 7 };
        let page = |fill: u32| Page { doc: 1, view: [100.0; 2], places: vec![(1, [0.0; 2])], touch: Some(vec![touch.clone()]), items: vec![item(fill)], ..Default::default() };
        let (whose, none) = ([Whose { node: 8, host: 7 }], BTreeSet::new());
        let mut l = Looks::default();
        assert_eq!(l.wanted(&page(1), &whose, &none), [7]);
        l.known.insert(7, Known { rest: vec![item(1)], parts: vec![change((8, &item(1)), (8, &item(2)), (8, &item(3))).unwrap()] });
        assert_eq!((l.wanted(&page(1), &whose, &none).len(), l.reacts()[0].of), (0, 7));
        assert!(l.wanted(&page(2), &whose, &BTreeSet::from([7])).is_empty() && l.known.len() == 1, "somebody is on it");
        assert_eq!((l.wanted(&page(5), &whose, &none), l.known.len()), (vec![7], 0));
        assert!(change((8, &item(1)), (8, &item(1)), (8, &item(1))).is_none() && change((8, &item(1)), (9, &item(2)), (8, &item(1))).is_none());
        l.tries.insert(7, TRIES);
        assert!(l.wanted(&page(6), &whose, &none).is_empty(), "it never looks the same twice");
    }
}
