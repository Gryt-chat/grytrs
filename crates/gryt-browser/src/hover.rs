use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::pages::Devtools;

// As long as the apps show somebody's cursor that stands still.
const STILL: Duration = Duration::from_secs(5);

// Where everybody points, in the page's own pixels, and who has Chromium's one mouse.
#[derive(Default)]
pub struct Pointers {
    at: HashMap<u32, ((f64, f64), Instant)>,
    mover: Option<u32>,
}

pub type Shared = Arc<Mutex<Pointers>>;

impl Pointers {
    pub fn moved(&mut self, who: u32, at: (f64, f64), mover: Option<u32>, now: Instant) {
        self.at.insert(who, (at, now));
        self.mover = mover;
    }

    pub fn left(&mut self, who: u32) {
        self.at.remove(&who);
    }

    fn others(&self, now: Instant) -> Vec<(f64, f64)> {
        self.at.iter().filter(|(who, (_, seen))| Some(**who) != self.mover && now.saturating_duration_since(*seen) < STILL).map(|(_, (at, _))| *at).collect()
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
    pub async fn hold(&mut self, d: &mut Devtools, pointers: &Shared, shot: Option<&Value>) -> Result<(), String> {
        let spots = pointers.lock().unwrap().others(Instant::now());
        if spots.is_empty() && self.held.is_empty() {
            return Ok(());
        }
        if !std::mem::replace(&mut self.on, true) {
            d.ask("DOM.getDocument", json!({ "depth": 0 })).await?;
            d.ask("CSS.enable", json!({})).await?;
        }
        let mut under = vec![];
        for (x, y) in spots {
            // There's nothing under a pointer outside the page.
            if let Ok(found) = d.ask("DOM.getNodeForLocation", json!({ "x": x as i64, "y": y as i64 })).await {
                under.extend(found["backendNodeId"].as_i64());
            }
        }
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

// These elements and every element they're in, by Chromium's own numbers.
fn around(shot: &Value, under: &[i64]) -> BTreeSet<i64> {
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
        let (mut p, t) = (Pointers::default(), Instant::now());
        p.moved(1, (1.0, 1.0), Some(1), t);
        p.moved(2, (2.0, 2.0), Some(2), t + Duration::from_secs(3));
        assert_eq!(p.others(t + Duration::from_secs(3)), [(1.0, 1.0)]);
        assert!(p.others(t + STILL).is_empty());
        p.left(1);
        assert!(p.others(t).is_empty());
    }
}
