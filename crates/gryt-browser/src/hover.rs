use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::page_list::Page;
use serde_json::{Value, json};

use crate::pages::Devtools;
use crate::translate;

// As long as the apps show somebody's cursor that stands still.
const STILL: Duration = Duration::from_secs(5);

// Where everybody is on the page and what they point at, and who has Chromium's one mouse.
#[derive(Default)]
pub struct People {
    // Inside the window, as each of them sees it.
    at: HashMap<u32, ((f64, f64), Instant)>,
    pub mover: Option<u32>,
    pub places: HashMap<u32, [f32; 2]>,
    // Boxes somebody scrolled, and where to. Chromium hasn't been told yet.
    pub boxes: HashMap<i64, [f32; 2]>,
    // How tall a page would fill each one's window.
    pub tall: HashMap<u32, u32>,
    // Chromium's own window.
    pub scroll: [f32; 2],
    // Chromium was told to move and hasn't answered, or when it did.
    going: bool,
    went: Option<Instant>,
    pub over: (u32, u8, String),
    doc: i64,
    jumps: u32,
    jumped: u32,
    // Somebody did more than move the pointer since it was last asked.
    pub acted: bool,
    // The last key or press of each that the page has answered, and the last it was given.
    pub keys: HashMap<u32, (u32, u32)>,
}

pub type Shared = Arc<Mutex<People>>;

// One tab that somebody looks at: who's there, and a nudge when one of them does something.
#[derive(Clone, Default)]
pub struct Sitting {
    pub people: Shared,
    pub poked: Arc<tokio::sync::Notify>,
}

// Who looks at which tab, and each of those tabs.
#[derive(Default)]
pub struct Seats {
    pub at: HashMap<u32, u32>,
    pub tabs: HashMap<u32, Sitting>,
}

impl Seats {
    pub fn sit(&mut self, who: u32, tab: u32) {
        if self.at.insert(who, tab) != Some(tab) {
            self.tabs.values().for_each(|t| t.people.lock().unwrap().left(who));
        }
        let here = self.tabs.entry(tab).or_default();
        let mut people = here.people.lock().unwrap();
        let now = people.scroll;
        people.places.entry(who).or_insert(now);
    }

    pub fn left(&mut self, who: u32) {
        self.at.remove(&who);
        self.tabs.values().for_each(|t| t.people.lock().unwrap().left(who));
    }

    // Everybody in a tab that closed goes to another one of theirs.
    pub fn closed(&mut self, tab: u32, next: impl Fn(u32) -> Option<u32>) {
        self.tabs.remove(&tab);
        let moved: Vec<u32> = self.at.iter().filter(|(_, t)| **t == tab).map(|(w, _)| *w).collect();
        for who in moved {
            match next(who) {
                Some(n) => self.sit(who, n),
                None => drop(self.at.remove(&who)),
            }
        }
    }

    pub fn go(&mut self, who: u32, to: Option<u32>) {
        match to {
            Some(tab) => self.sit(who, tab),
            None => self.left(who),
        }
    }

    pub fn empty(&self, tab: u32) -> bool {
        !self.at.values().any(|t| *t == tab)
    }
}

impl People {
    pub fn moved(&mut self, who: u32, at: (f64, f64), now: Instant) {
        self.at.insert(who, (at, now));
    }

    pub fn left(&mut self, who: u32) {
        self.at.remove(&who);
        self.places.remove(&who);
        self.tall.remove(&who);
        self.keys.remove(&who);
    }

    pub fn heard(&mut self, who: u32, seq: u32) {
        let (done, given) = self.keys.entry(who).or_default();
        (*done, *given) = (seq, seq.max(*given));
    }

    // Whether what this person sees is what's in Chromium's window.
    pub fn with_chromium(&self, who: u32) -> bool {
        self.places.get(&who).is_none_or(|p| (p[0] - self.scroll[0]).abs() < 1.0 && (p[1] - self.scroll[1]).abs() < 1.0)
    }

    // Chromium's window goes to where this person is. None when it's there already.
    pub fn follow(&mut self, who: u32) -> Option<[f32; 2]> {
        let to = *self.places.get(&who).filter(|_| !self.with_chromium(who))?;
        (self.scroll, self.going) = (to, true);
        Some(to)
    }

    pub fn arrived(&mut self, now: Instant) {
        (self.going, self.went) = (false, Some(now));
    }

    // Tells the page who is where, and learns from it that it went somewhere by itself.
    pub fn meet(&mut self, page: &mut Page, asked: Instant) {
        if self.doc != page.doc {
            (self.doc, self.scroll) = (page.doc, page.scroll);
            // Everybody starts a new page together, and stays there until they scroll themselves.
            self.places.values_mut().for_each(|p| *p = page.scroll);
        }
        // What was read before Chromium had moved says nothing about where it is.
        let old = self.going || self.went.is_some_and(|at| at > asked);
        if self.scroll != page.scroll && !old {
            self.scroll = page.scroll;
            if let Some(who) = self.mover {
                self.places.insert(who, page.scroll);
                (self.jumps, self.jumped) = (self.jumps + 1, who);
            }
        }
        (page.jumps, page.jumped) = (self.jumps, self.jumped);
        page.places = self.places.iter().map(|(who, at)| (*who, *at)).collect();
        page.places.sort_by_key(|p| p.0);
        page.over.clone_from(&self.over);
    }

    // Everything somebody is on here, by Chromium's own numbers.
    pub fn busy(&self, shot: &Value, now: Instant) -> BTreeSet<i64> {
        let mine = self.mover.and_then(|who| self.at.get(&who)).map(|(at, _)| (at.0 + f64::from(self.scroll[0]), at.1 + f64::from(self.scroll[1])));
        let under: Vec<i64> = self.others(now).into_iter().chain(mine).filter_map(|at| hit(shot, at)).collect();
        around(shot, &under)
    }

    fn others(&self, now: Instant) -> Vec<(f64, f64)> {
        let on_page = |who: &u32, at: (f64, f64)| {
            let p = self.places.get(who).unwrap_or(&self.scroll);
            (at.0 + f64::from(p[0]), at.1 + f64::from(p[1]))
        };
        self.at.iter().filter(|(who, (_, seen))| Some(**who) != self.mover && now.saturating_duration_since(*seen) < STILL).map(|(who, (at, _))| on_page(who, *at)).collect()
    }
}

// Everybody but the one with the mouse gets their element, and those around it, held in the hovered look.
#[derive(Default)]
pub struct Hover {
    on: bool,
    // What Chromium calls each of them here. It only lets go of one under the same name.
    held: BTreeMap<i64, i64>,
}

impl Hover {
    // Once for each page only, as Chromium forgets the names it gave out when it's asked again.
    pub async fn start(&mut self, d: &mut Devtools) -> Result<(), String> {
        if !std::mem::replace(&mut self.on, true) {
            d.ask("DOM.getDocument", json!({ "depth": 0 })).await?;
            d.ask("CSS.enable", json!({})).await?;
        }
        Ok(())
    }

    pub async fn hold(&mut self, d: &mut Devtools, people: &Shared, shot: Option<&Value>) -> Result<(), String> {
        let spots = people.lock().unwrap().others(Instant::now());
        if spots.is_empty() && self.held.is_empty() {
            return Ok(());
        }
        self.start(d).await?;
        // What each of them sees can be outside Chromium's window, so the last picture of the page is asked instead of Chromium.
        let under: Vec<i64> = shot.map(|s| spots.iter().filter_map(|at| hit(s, *at)).collect()).unwrap_or_default();
        let want = shot.map(|s| around(s, &under)).unwrap_or_default();
        let new: Vec<i64> = want.iter().filter(|id| !self.held.contains_key(id)).copied().collect();
        let old: Vec<i64> = self.held.keys().filter(|id| !want.contains(id)).copied().collect();
        for id in old {
            // An element that's gone from the page needs nothing more.
            let _ = look(d, self.held.remove(&id), &[]).await;
        }
        if new.is_empty() {
            return Ok(());
        }
        let Ok(names) = d.ask("DOM.pushNodesByBackendIdsToFrontend", json!({ "backendNodeIds": new })).await else {
            // Another page, where nothing is held yet.
            *self = Hover::default();
            return Ok(());
        };
        for (id, name) in new.into_iter().zip(names["nodeIds"].as_array().into_iter().flatten().filter_map(Value::as_i64)) {
            if look(d, Some(name), &["hover"]).await.is_ok() {
                self.held.insert(id, name);
            }
        }
        Ok(())
    }
}

async fn look(d: &mut Devtools, node: Option<i64>, on: &[&str]) -> Result<Value, String> {
    d.ask("CSS.forcePseudoState", json!({ "nodeId": node, "forcedPseudoClasses": on })).await
}

// The topmost element here, by Chromium's own number.
fn hit(shot: &Value, (x, y): (f64, f64)) -> Option<i64> {
    let doc = &shot["documents"][0];
    let l = &doc["layout"];
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let inside = |b: &Value| x >= number(&b[0]) && x < number(&b[0]) + number(&b[2]) && y >= number(&b[1]) && y < number(&b[1]) + number(&b[3]);
    let found = (0..l["nodeIndex"].as_array().map_or(0, Vec::len)).filter(|i| inside(&l["bounds"][*i]) && translate::touchable(shot, *i)).max_by_key(|i| (l["paintOrders"][*i].as_i64(), *i))?;
    doc["nodes"]["backendNodeId"][l["nodeIndex"][found].as_u64()? as usize].as_i64()
}

// These elements and every element they're in, by Chromium's own numbers.
pub fn around(shot: &Value, under: &[i64]) -> BTreeSet<i64> {
    let mut out = BTreeSet::new();
    for doc in shot["documents"].as_array().into_iter().flatten() {
        let nodes = &doc["nodes"];
        let Some(ids) = nodes["backendNodeId"].as_array() else { continue };
        for id in under {
            let mut at = ids.iter().position(|i| i.as_i64() == Some(*id));
            while let Some(n) = at {
                if nodes["nodeType"][n] == 1 && !out.insert(ids[n].as_i64().unwrap_or(0)) {
                    break;
                }
                at = nodes["parentIndex"][n].as_u64().map(|p| p as usize);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_people_share_the_menu_their_links_are_in() {
        // A page with a menu, two links in it and the text of one of them.
        let shot = json!({ "documents": [{ "nodes": { "backendNodeId": [10, 20, 30, 40, 50], "nodeType": [9, 1, 1, 1, 3], "parentIndex": [-1, 0, 1, 1, 3] } }] });
        assert_eq!(around(&shot, &[30, 50]), BTreeSet::from([20, 30, 40]));
        assert_eq!((around(&shot, &[99]).len(), around(&shot, &[]).len()), (0, 0));
    }

    #[test]
    fn whoever_has_the_mouse_and_whoever_stopped_are_left_out() {
        let (mut p, t) = (People { mover: Some(2), ..Default::default() }, Instant::now());
        p.moved(1, (1.0, 1.0), t);
        p.moved(2, (2.0, 2.0), t + Duration::from_secs(3));
        p.places.insert(1, [0.0, 500.0]);
        assert_eq!(p.others(t + Duration::from_secs(3)), [(1.0, 501.0)], "on the page, not in the window");
        assert!(p.others(t + STILL).is_empty());
        p.left(1);
        assert!(p.others(t).is_empty());
    }

    #[test]
    fn chromium_goes_to_whoever_acts_and_a_link_takes_only_them_along() {
        let (mut p, t) = (People::default(), Instant::now());
        let mut page = Page { doc: 1, ..Default::default() };
        p.meet(&mut page, t);
        p.places.extend([(1, [0.0, 900.0]), (2, [0.0, 0.0])]);
        assert_eq!((p.follow(1), p.follow(1), p.follow(3)), (Some([0.0, 900.0]), None, None));
        p.mover = Some(1);
        p.meet(&mut page, t);
        p.arrived(t + STILL);
        p.meet(&mut page, t);
        assert_eq!((page.jumps, p.scroll), (0, [0.0, 900.0]), "read before Chromium had moved");
        let t = t + STILL;
        page.scroll = [0.0, 900.0];
        p.meet(&mut page, t);
        assert_eq!(page.jumps, 0, "that was asked for");
        page.scroll = [0.0, 4000.0];
        p.meet(&mut page, t);
        assert_eq!((page.jumps, page.jumped, page.place_of(1), page.place_of(2)), (1, 1, [0.0, 4000.0], [0.0, 0.0]));
        page.doc = 2;
        p.meet(&mut page, t);
        assert_eq!(page.places, [(1, page.scroll), (2, page.scroll)], "everybody starts on a new page together");
    }

    #[test]
    fn everybody_has_a_tab_and_a_closed_one_moves_them_along() {
        let mut s = Seats::default();
        s.sit(1, 10);
        s.sit(2, 10);
        s.sit(3, 11);
        s.tabs[&10].people.lock().unwrap().places.insert(1, [0.0, 5.0]);
        s.sit(1, 11);
        assert!(!s.tabs[&10].people.lock().unwrap().places.contains_key(&1) && !s.empty(10));
        s.closed(10, |_| Some(11));
        assert_eq!((s.at[&2], s.tabs.len()), (11, 1));
        s.closed(11, |_| None);
        assert!(s.at.is_empty() && s.tabs.is_empty());
    }

    #[test]
    fn the_topmost_thing_is_hit() {
        let style = |on: &str| vec![if on == "none" { 1 } else { 0 }; translate::ask()["computedStyles"].as_array().unwrap().len()];
        let shot = json!({ "strings": ["", "none"], "documents": [{ "nodes": { "backendNodeId": [10, 20, 30, 40] }, "layout": { "nodeIndex": [0, 1, 2, 3], "bounds": [[0, 0, 100, 100], [10, 10, 20, 20], [10, 10, 50, 50], [0, 0, 100, 100]], "paintOrders": [1, 9, 2, 99], "styles": [style(""), style(""), style(""), style("none")] } }] });
        assert_eq!([(5.0, 5.0), (15.0, 15.0), (45.0, 45.0), (500.0, 5.0)].map(|at| hit(&shot, at)), [Some(10), Some(20), Some(30), None]);
    }
}
