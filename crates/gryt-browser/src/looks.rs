use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use gryt_core::page_list::{Change, Item, Page, Point, React, Rect, What};
use serde_json::{Value, json};

use crate::hover::{Hover, around};
use crate::pages::Devtools;
use crate::translate::{self, Ghosts, Whose};

const AGAIN: Duration = Duration::from_millis(1200);
const AT_ONCE: usize = 400;
// Something that never looks the same twice isn't worth learning.
const TRIES: u8 = 20;
// A look that stands still for this long isn't on its way to another.
const SETTLED: Duration = Duration::from_millis(500);
// What hovering starts is taken to its end, as a look is where it ends up.
const FINISH: &str = "for(const a of document.getAnimations())if(a instanceof CSSTransition&&!(a.currentTime>0))try{a.finish()}catch{}";

#[derive(Default)]
struct Known {
    parts: Vec<(Name, Change)>,
    // Where the thing itself was then, or what it's in when nobody sees it until that's pointed at.
    at: Option<Rect>,
    by: i64,
    // Another look than the resting one, and since when it has stood still.
    odd: Option<(Vec<Option<Item>>, Instant)>,
}

// An element's first box, second box, and so on.
type Name = (i64, std::mem::Discriminant<What>, u32);

// How everything that can be pressed looks when it's pointed at and pressed, read before anybody does.
#[derive(Default)]
pub struct Looks {
    doc: i64,
    known: BTreeMap<i64, Known>,
    tries: HashMap<i64, u8>,
    last: Option<Instant>,
    // What the page's styles change when it's pointed at, like a card with a link in it. And how big the page was when that was asked.
    pub cards: HashSet<i64>,
    asked: Option<(u64, Instant)>,
}

impl Looks {
    pub fn reacts(&self) -> Vec<React> {
        self.known.iter().filter(|(_, k)| !k.parts.is_empty()).map(|(of, k)| React { of: *of, parts: k.parts.iter().map(|p| p.1.clone()).collect() }).collect()
    }

    // Things that aren't there until something is hovered are in the list all the time, so they can be shown at once.
    pub fn ghosts(&self) -> Ghosts {
        let mut out = Ghosts::new();
        for (name, c) in self.known.values().flat_map(|k| &k.parts).filter(|(_, c)| c.rest.fade <= 0.0) {
            out.entry(name.0).or_default().push(c.rest.clone());
        }
        out
    }

    // Puts everything back as it is when nobody is on it, as the apps do the rest. What really changed is let go of.
    pub fn settle(&mut self, page: &mut Page, whose: &[Whose], busy: &BTreeSet<i64>, now: Instant) {
        if self.doc != page.doc {
            *self = Looks { doc: page.doc, ..Default::default() };
        }
        let mut places: HashMap<i64, HashMap<Name, usize>> = HashMap::new();
        let names = names(page.items.iter().zip(whose).map(|(i, w)| (w.node, i)));
        for (at, (name, w)) in names.into_iter().zip(whose).enumerate().filter(|(_, (_, w))| w.host != 0) {
            places.entry(w.host).or_default().insert(name, at);
        }
        let tries = &mut self.tries;
        let hosts = hosts(page);
        self.known.retain(|of, k| {
            // Something with nothing in it, like a link laid over a card, has nothing to change.
            if k.parts.is_empty() {
                return true;
            }
            let Some(here) = places.get(of) else { return false };
            // What nobody sees can't be seen to move, so the thing it belongs to says it.
            if k.at != hosts.get(&k.by).copied() && k.parts.iter().any(|(_, c)| c.rest.fade <= 0.0) {
                *tries.entry(*of).or_default() += u8::from(!busy.contains(of));
                return false;
            }
            let at: Vec<Option<usize>> = k.parts.iter().map(|(name, _)| here.get(name).copied()).collect();
            let is = |look: fn(&Change) -> &Item| k.parts.iter().zip(&at).all(|((_, c), at)| at.map_or(look(c).fade <= 0.0, |at| page.items[at] == *look(c)));
            if is(|c| &c.rest) {
                k.odd = None;
                return true;
            }
            let on = busy.contains(of);
            let moved = k.parts.iter().zip(&at).any(|((_, c), at)| at.is_some_and(|at| !same_thing(&page.items[at], c)));
            if moved {
                *tries.entry(*of).or_default() += u8::from(!on);
                return on;
            }
            let look: Vec<Option<Item>> = at.iter().map(|at| at.map(|at| page.items[at].clone())).collect();
            let since = k.odd.as_ref().filter(|(l, _)| *l == look).map_or(now, |(_, since)| *since);
            let near = k.parts.iter().any(|(_, c)| c.near.as_ref().is_some_and(|n| busy.contains(&n.0))) && is(|c| c.near.as_ref().map_or(&c.rest, |n| &n.1));
            let hovered = on && (is(|c| &c.over) || is(|c| &c.down)) || near;
            if !hovered && now.duration_since(since) >= SETTLED {
                *tries.entry(*of).or_default() += 1;
                return false;
            }
            k.odd = Some((look, since));
            for ((_, c), at) in k.parts.iter().zip(&at) {
                if let Some(at) = at {
                    page.items[*at] = c.rest.clone();
                }
            }
            true
        });
    }

    // What's near somebody and not known yet.
    fn wanted(&self, page: &Page, busy: &BTreeSet<i64>) -> Vec<i64> {
        let near = |at: &[f32; 4]| page.places.iter().any(|(_, [_, y])| at[1] < y + 2.0 * page.view[1] && at[1] + at[3] > y - page.view[1]);
        let mut seen = HashSet::new();
        let press = page.touch.iter().flatten().filter(|t| t.kind == Point::Press);
        press.chain(page.zones.iter().flatten()).filter(|t| t.of != 0 && (t.fixed || t.inner.is_some() || near(&t.at))).map(|t| t.of).filter(|of| !busy.contains(of) && !self.known.contains_key(of) && self.tries.get(of).is_none_or(|n| *n < TRIES) && seen.insert(*of)).take(AT_ONCE).collect()
    }

    // True when the page has to be written again, with something see-through in it.
    pub async fn learn(&mut self, d: &mut Devtools, hover: &mut Hover, shot: &Value, page: &Page, busy: &BTreeSet<i64>, now: Instant) -> Result<bool, String> {
        if self.last.is_none_or(|at| now.duration_since(at) >= AGAIN) {
            self.find_cards(d, shot, page, now).await;
        }
        let want = self.wanted(page, busy);
        if want.is_empty() || self.last.is_some_and(|at| now.duration_since(at) < AGAIN) {
            return Ok(false);
        }
        hover.start(d).await?;
        let ids: Vec<i64> = around(shot, &want).into_iter().filter(|id| !busy.contains(id)).collect();
        let Ok(names) = d.ask("DOM.pushNodesByBackendIdsToFrontend", json!({ "backendNodeIds": ids })).await else { return Ok(false) };
        let names: Vec<i64> = names["nodeIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|n| *n > 0).collect();
        // What's in a card also has a look for when only the card is pointed at.
        let (_, whose) = translate::page_of(shot, &HashMap::new(), Ghosts::new(), &self.cards);
        let wanted: HashSet<i64> = want.iter().copied().collect();
        let outer: Vec<i64> = whose.iter().filter(|w| w.card != 0 && wanted.contains(&w.host)).map(|w| w.card).collect::<BTreeSet<_>>().into_iter().collect();
        let around_them: Vec<i64> = around(shot, &outer).into_iter().filter(|id| !busy.contains(id)).collect();
        let near = if outer.is_empty() { None } else {
            let got = d.ask("DOM.pushNodesByBackendIdsToFrontend", json!({ "backendNodeIds": around_them })).await.unwrap_or_default();
            let cards: Vec<i64> = got["nodeIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|n| *n > 0).collect();
            let seen = held(d, &cards, &["hover"]).await;
            held(d, &cards, &[]).await?;
            Some(seen?)
        };
        let over = held(d, &names, &["hover"]).await;
        let down = held(d, &names, &["hover", "active"]).await;
        // Let go whatever happened, or the page would stay like that.
        held(d, &names, &[]).await?;
        self.last = Some(Instant::now());
        self.keep(&want, &hosts(page), shot, &over?, &down?, near.as_ref());
        Ok(true)
    }

    // Asked again when the page has got more in it.
    async fn find_cards(&mut self, d: &mut Devtools, shot: &Value, page: &Page, now: Instant) {
        let rules = d.hover_rules().await;
        let size = shot["documents"][0]["nodes"]["nodeName"].as_array().map_or(0, Vec::len) as u64 * 10_000 + rules.len() as u64;
        if rules.is_empty() || self.asked.is_some_and(|(s, at)| s == size || now.duration_since(at) < CARDS_AGAIN) {
            return;
        }
        self.asked = Some((size, now));
        let big = f64::from(page.view[0] * page.view[1]) * 0.6;
        let Ok(v) = d.ask("Runtime.evaluate", json!({ "expression": format!("({CARDS})({},{big})", json!(rules)), "returnByValue": true })).await else { return };
        self.cards = elements(shot, &v["result"]["value"]).unwrap_or_default();
    }

    fn keep(&mut self, want: &[i64], hosts: &HashMap<i64, Rect>, rest: &Value, over: &Value, down: &Value, near: Option<&Value>) {
        let all = [rest, over, down].map(|s| translate::page_of(s, &HashMap::new(), Ghosts::new(), &self.cards));
        let [a, b, c] = all.each_ref().map(|(p, w)| by_host(&p.items, w));
        // The look it goes to says how long it takes.
        let [there, back] = [over, rest].map(translate::lasting);
        let close = near.map(|s| translate::page_of(s, &HashMap::new(), Ghosts::new(), &self.cards));
        let close = close.as_ref().map(|(p, w)| by_host(&p.items, w));
        let card_of: HashMap<i64, i64> = all[0].1.iter().map(|w| (w.host, w.card)).collect();
        let none = vec![];
        for of in want {
            let [a, b, c] = [&a, &b, &c].map(|m| m.get(of).unwrap_or(&none));
            let mut parts = changes([a, b, c]);
            if let Some((close, card)) = close.as_ref().zip(card_of.get(of).filter(|c| **c != 0)) {
                let there = close.get(of).unwrap_or(&none);
                let named = names(there.iter().copied());
                for (name, c) in &mut parts {
                    let look = named.iter().position(|n| n == name).map_or_else(|| Item { fade: 0.0, ..c.rest.clone() }, |at| there[at].1.clone());
                    c.near = (look != c.rest).then_some((*card, look));
                }
            }
            for ((node, ..), c) in &mut parts {
                c.ms = [&there, &back].map(|m| m.get(node).copied().unwrap_or(0));
            }
            self.known.insert(*of, Known { parts, at: hosts.get(of).copied(), by: *of, odd: None });
        }
        // Buttons that only show when what's around them is pointed at. Nobody can press those before that.
        let inside: HashMap<i64, i64> = all[1].1.iter().filter(|w| want.contains(&w.card) && !a.contains_key(&w.host)).map(|w| (w.host, w.card)).collect();
        for (of, card) in inside.into_iter().filter(|(of, _)| !hosts.contains_key(of)) {
            let look = b.get(&of).unwrap_or(&none);
            let mut parts = changes([&none, look, look]);
            for ((node, ..), c) in &mut parts {
                c.ms = [&there, &back].map(|m| m.get(node).copied().unwrap_or(0));
                c.near = Some((card, c.over.clone()));
            }
            self.known.insert(of, Known { parts, at: hosts.get(&card).copied(), by: card, odd: None });
        }
    }
}

// Every element that one of these fits, as its number among all of them. Something as big as the window isn't a card.
const CARDS: &str = "(rules,big)=>{const all=document.getElementsByTagName('*'),at=new Map(),out=new Set();for(let i=0;i<all.length;i++)at.set(all[i],i);for(const r of rules){try{for(const e of document.querySelectorAll(r)){if(out.size>=1500)break;const b=e.getBoundingClientRect();if(b.width*b.height>0&&b.width*b.height<big)out.add(at.get(e))}}catch{}}return{all:all.length,at:[...out]}}";
const CARDS_AGAIN: Duration = Duration::from_secs(3);

// The page counts its elements in the same order as the snapshot has them. None when they don't agree on how many there are.
fn elements(shot: &Value, told: &Value) -> Option<HashSet<i64>> {
    let nodes = &shot["documents"][0]["nodes"];
    let name = |i: &Value| i.as_u64().and_then(|i| shot["strings"][i as usize].as_str()).unwrap_or_default();
    let shadow: HashSet<u64> = nodes["shadowRootType"]["index"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    let (kinds, names, parents) = (nodes["nodeType"].as_array()?, nodes["nodeName"].as_array()?, nodes["parentIndex"].as_array()?);
    let mut hidden = vec![false; kinds.len()];
    let mut all = vec![];
    for n in 0..kinds.len() {
        hidden[n] = shadow.contains(&(n as u64)) || parents[n].as_i64().filter(|p| *p >= 0).is_some_and(|p| hidden[p as usize]);
        if kinds[n] == 1 && !hidden[n] && !name(&names[n]).starts_with("::") {
            all.push(nodes["backendNodeId"][n].as_i64()?);
        }
    }
    (told["all"].as_u64()? == all.len() as u64).then(|| told["at"].as_array().into_iter().flatten().filter_map(|i| all.get(i.as_u64()? as usize).copied()).collect())
}

// The part of each rule before ":hover": whatever it fits is changed when it's pointed at.
pub fn hover_heads(css: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (at, _) in css.match_indices(":hover") {
        let mut deep = 0;
        let start = css[..at].char_indices().rev().find(|(_, c)| {
            match c {
                ')' | ']' => deep += 1,
                '(' | '[' => deep -= 1,
                _ => {}
            }
            deep < 0 || deep == 0 && ['{', '}', ';', ',', '/'].contains(c)
        });
        // Inside brackets it's a question about the mouse, or a list that isn't worth taking apart.
        if deep < 0 {
            continue;
        }
        let head = &css[start.map_or(0, |(i, c)| i + c.len_utf8())..at];
        let odd = head.ends_with([' ', '>', '+', '~', '\n']) || head.contains(['&', '@', '"']) || head.contains("::");
        if !odd && !head.trim().is_empty() && head.len() < 300 {
            out.insert(head.trim().to_string());
        }
    }
    out
}

fn hosts(page: &Page) -> HashMap<i64, Rect> {
    page.touch.iter().flatten().filter(|t| t.kind == Point::Press).chain(page.zones.iter().flatten()).map(|t| (t.of, t.at)).collect()
}

fn by_host<'a>(items: &'a [Item], whose: &[Whose]) -> HashMap<i64, Vec<(i64, &'a Item)>> {
    let mut out: HashMap<i64, Vec<(i64, &Item)>> = HashMap::new();
    items.iter().zip(whose).filter(|(_, w)| w.host != 0).for_each(|(i, w)| out.entry(w.host).or_default().push((w.node, i)));
    out
}

fn names<'a>(items: impl Iterator<Item = (i64, &'a Item)>) -> Vec<Name> {
    let mut count = HashMap::new();
    let name = |(node, i): (i64, &Item)| {
        let kind = std::mem::discriminant(&i.what);
        let n = count.entry((node, kind)).or_insert(0);
        *n += 1;
        (node, kind, *n)
    };
    items.map(name).collect()
}

fn said(i: &Item) -> &str {
    if let What::Text(t) = &i.what { &t.text } else { "" }
}

// Whether it only looks different, and hasn't gone anywhere or got other words.
fn same_thing(i: &Item, c: &Change) -> bool {
    said(i) == said(&c.rest) && [&c.rest, &c.over, &c.down].iter().any(|l| l.at == i.at)
}

// The same thing in each look. One that's missing is see-through there.
fn changes(looks: [&Vec<(i64, &Item)>; 3]) -> Vec<(Name, Change)> {
    let named = looks.map(|items| names(items.iter().copied()));
    let mut out = vec![];
    let mut seen = HashSet::new();
    for name in named.iter().flatten().filter(|n| seen.insert(**n)) {
        let found = [0, 1, 2].map(|l| named[l].iter().position(|n| n == name).map(|at| looks[l][at].1));
        let Some(any) = found.iter().flatten().next() else { continue };
        let [rest, over, down] = found.map(|f| f.cloned().unwrap_or_else(|| Item { fade: 0.0, ..(*any).clone() }));
        if (rest != over || rest != down) && said(&rest) == said(&over) && said(&rest) == said(&down) {
            out.push((*name, Change { rest, over, down, ms: [0; 2], near: None }));
        }
    }
    out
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
        Item { at: [0.0, 0.0, 10.0, 10.0], clip: [0.0, 0.0, 99.0, 99.0], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Box { round: [0.0; 4], fill } }
    }

    #[test]
    fn everything_rests_in_the_list_until_it_really_changes() {
        let (whose, none, on) = ([Whose { node: 8, host: 7, card: 0 }], BTreeSet::new(), BTreeSet::from([7]));
        let start = Instant::now();
        let mut l = Looks { doc: 1, ..Default::default() };
        let known = || Known { parts: changes([&vec![(8, &item(1))], &vec![(8, &item(2))], &vec![(8, &item(3))]]), at: None, by: 7, odd: None };
        l.known.insert(7, known());
        let mut read = |l: &mut Looks, item: Item, busy: &BTreeSet<i64>, ms: u64| {
            let mut page = Page { doc: 1, items: vec![item], ..Default::default() };
            l.settle(&mut page, &whose, busy, start + Duration::from_millis(ms));
            (page.items.remove(0), l.known.len())
        };
        assert_eq!([read(&mut l, item(1), &none, 0), read(&mut l, item(2), &on, 10), read(&mut l, item(2), &on, 2000)], [(item(1), 1), (item(1), 1), (item(1), 1)]);
        assert_eq!([read(&mut l, item(50), &none, 2100), read(&mut l, item(51), &none, 2700)], [(item(1), 1), (item(1), 1)], "fading back");
        assert_eq!([read(&mut l, item(9), &on, 3000), read(&mut l, item(9), &on, 3600)], [(item(1), 1), (item(9), 0)], "it was chosen");
        l.known.insert(7, known());
        let elsewhere = Item { at: [50.0, 0.0, 10.0, 10.0], ..item(1) };
        assert_eq!(read(&mut l, elsewhere.clone(), &none, 9000), (elsewhere, 0));
    }

    #[test]
    fn what_reacts_is_read_from_the_styles() {
        let css = "/* a */.card:hover img{scale:1.1}@media (hover:hover){.b > .c:hover,.d .e:hover::after{color:red}}a:not(:hover){}.f :hover{} li:hover>ul{display:block}:hover{}&:hover{}.g::before:hover{}";
        assert_eq!(hover_heads(css).into_iter().collect::<Vec<_>>(), [".b > .c", ".card", ".d .e", "li"]);
    }

    #[test]
    fn the_page_and_the_snapshot_count_alike() {
        // A page with a list, something before it that's only in the styles, and a row with its own insides.
        let shot = json!({ "strings": ["#document", "HTML", "UL", "::before", "LI", "#document-fragment", "B"], "documents": [{ "nodes": {
            "nodeType": [9, 1, 1, 1, 1, 11, 1, 1], "nodeName": [0, 1, 2, 3, 4, 5, 6, 4], "parentIndex": [-1, 0, 1, 2, 2, 4, 5, 2], "backendNodeId": [10, 11, 12, 13, 14, 15, 16, 17], "shadowRootType": { "index": [5], "value": [0] } } }] });
        assert_eq!(elements(&shot, &json!({ "all": 4, "at": [2, 3] })), Some(HashSet::from([14, 17])));
        assert_eq!(elements(&shot, &json!({ "all": 5, "at": [2] })), None);
    }

    #[test]
    fn only_what_is_near_and_new_is_learned() {
        let touch = |of: i64, y: f32| gryt_core::page_list::Touch { at: [0.0, y, 10.0, 10.0], fixed: false, kind: Point::Press, of, inner: None, sticky: None };
        let page = Page { view: [100.0; 2], places: vec![(1, [0.0; 2])], touch: Some(vec![touch(7, 0.0), touch(8, 5000.0), touch(9, 50.0), touch(10, 50.0)]), ..Default::default() };
        let mut l = Looks { known: BTreeMap::from([(9, Known::default())]), ..Default::default() };
        assert_eq!(l.wanted(&page, &BTreeSet::from([10])), [7]);
        l.tries.insert(7, TRIES);
        assert!(l.wanted(&page, &BTreeSet::from([10])).is_empty());
    }

    #[test]
    fn what_comes_and_goes_is_there_all_the_time() {
        let (one, two) = (item(1), item(2));
        assert!(changes([&vec![(8, &one)], &vec![(8, &one)], &vec![(8, &one)]]).is_empty());
        let came = changes([&vec![(8, &one)], &vec![(8, &one), (9, &two)], &vec![(8, &one)]]);
        assert_eq!((came.len(), came[0].0.0, came[0].1.rest.fade, came[0].1.over.fade, came[0].1.down.fade), (1, 9, 0.0, 1.0, 0.0));
        let went = changes([&vec![(8, &one)], &vec![], &vec![]]);
        assert_eq!((went[0].1.rest.fade, went[0].1.over.fade), (1.0, 0.0));
        let mut l = Looks::default();
        let spot = |y: f32| gryt_core::page_list::Touch { at: [0.0, y, 10.0, 10.0], fixed: false, kind: Point::Press, of: 7, inner: None, sticky: None };
        l.known.insert(7, Known { parts: came, at: Some(spot(0.0).at), by: 7, odd: None });
        assert_eq!(l.ghosts()[&9].len(), 1);
        let whose = [Whose { node: 8, host: 7, card: 0 }];
        for (y, left) in [(0.0, 1), (40.0, 0)] {
            l.settle(&mut Page { items: vec![one.clone()], touch: Some(vec![spot(y)]), ..Default::default() }, &whose, &BTreeSet::new(), Instant::now());
            assert_eq!(l.known.len(), left, "it stays behind when the button moves");
        }
    }
}
