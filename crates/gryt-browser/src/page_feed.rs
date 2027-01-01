use std::collections::HashSet;

use gryt_core::page_tree::{Branch, Change, Id, Lost, Space, Tree, What};
use serde_json::{Value, json};

const ELEMENT: u64 = 1;
const TEXT: u64 = 3;
const PAGE: u64 = 9;
const FRAGMENT: u64 = 11;

// What these hold is for the site's own code, or for a browser without any.
const LEFT_OUT: [&str; 3] = ["script", "noscript", "template"];

// How the page is listened to. Without the spaces, the words on both sides of one would stick together.
pub fn listen() -> (&'static str, Value) {
    ("DOM.enable", json!({ "includeWhitespace": "all" }))
}

// What to tell the apps, and what to ask Chromium for because of it.
#[derive(Debug, Default, PartialEq)]
pub struct Told {
    pub changes: Vec<Change>,
    pub ask: Vec<(&'static str, Value)>,
}

fn id(v: &Value) -> Option<Id> {
    v.as_i64().filter(|n| *n > 0)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}

// What a click does is the site's own business.
fn wanted(attr: &str) -> bool {
    !attr.starts_with("on")
}

// The ones Chromium has only counted so far are asked for.
fn children(of: Id) -> (&'static str, Value) {
    ("DOM.requestChildNodes", json!({ "nodeId": of, "depth": -1, "pierce": true }))
}

// Everything in there, whatever it is.
fn forget(n: &Value, unseen: &mut HashSet<Id>) {
    unseen.extend(id(&n["nodeId"]));
    let inside = ["children", "shadowRoots", "pseudoElements"].iter().filter_map(|k| n[*k].as_array()).flatten();
    inside.chain(n.get("contentDocument")).chain(n.get("templateContent")).for_each(|k| forget(k, unseen));
}

fn branch(n: &Value, around: Space, ask: &mut Vec<(&'static str, Value)>, unseen: &mut HashSet<Id>) -> Option<Branch> {
    let id = id(&n["nodeId"])?;
    let (kind, tag) = (n["nodeType"].as_u64()?, n["localName"].as_str().unwrap_or_default());
    // HTML's own names are told in capitals, and the others as they are.
    let here = match tag {
        "svg" => Space::Svg,
        "math" => Space::Math,
        _ if n["nodeName"].as_str().is_some_and(|name| name.bytes().any(|b| b.is_ascii_lowercase())) => around,
        _ => Space::Html,
    };
    let what = match kind {
        ELEMENT if !LEFT_OUT.contains(&tag) => {
            let all: Vec<&Value> = n["attributes"].as_array().into_iter().flatten().collect();
            let attrs = all.chunks_exact(2).map(|a| (text(a[0]), text(a[1]))).filter(|(name, _)| wanted(name)).collect();
            What::Element { tag: tag.into(), space: here, attrs }
        }
        TEXT => What::Text(text(&n["nodeValue"])),
        PAGE => What::Page { quirks: n["compatibilityMode"] == "QuirksMode" },
        FRAGMENT if n["shadowRootType"].is_string() => What::Shadow,
        _ => {
            forget(n, unseen);
            unseen.remove(&id);
            return Some(Branch { id, what: What::Hidden, inside: None, kids: vec![] });
        }
    };
    let kids = match n["children"].as_array() {
        Some(all) => all.iter().filter_map(|k| branch(k, here, ask, unseen)).collect(),
        None => {
            if n["childNodeCount"].as_u64().is_some_and(|c| c > 0) {
                ask.push(children(id));
            }
            vec![]
        }
    };
    // The ones Chromium has made itself, in a field or a film, aren't the site's.
    let (theirs, shadow): (Vec<&Value>, Vec<&Value>) = n["shadowRoots"].as_array().into_iter().flatten().partition(|s| s["shadowRootType"] == "user-agent");
    theirs.into_iter().chain(n["pseudoElements"].as_array().into_iter().flatten()).for_each(|s| forget(s, unseen));
    let inside = shadow.first().copied().or(n.get("contentDocument")).and_then(|i| branch(i, Space::Html, ask, unseen)).map(Box::new);
    Some(Branch { id, what, inside, kids })
}

// Turns what Chromium says about one page into what the apps need, and knows the page as they do.
#[derive(Default)]
pub struct Feed {
    pub tree: Tree,
    // What's in there and not told: Chromium's own parts, and what's in a script.
    unseen: HashSet<Id>,
}

impl Feed {
    // The answer to DOM.getDocument.
    pub fn whole(&mut self, answer: &Value) -> Option<Told> {
        let mut told = Told::default();
        self.unseen.clear();
        let root = branch(&answer["root"], Space::Html, &mut told.ask, &mut self.unseen)?;
        told.changes.push(Change::Whole(root));
        self.keep(told).ok()
    }

    fn keep(&mut self, told: Told) -> Result<Told, Lost> {
        for c in &told.changes {
            self.tree.apply(c.clone())?;
        }
        Ok(told)
    }

    // One of Chromium's events. An error means the page has to be read from the start.
    pub fn hear(&mut self, method: &str, p: &Value) -> Result<Told, Lost> {
        let n = |k: &str| id(&p[k]).ok_or(Lost(0));
        let mut told = Told::default();
        let (tree, unseen) = (&self.tree, &mut self.unseen);
        let what = |of: Id| tree.get(of).map(|n| &n.what);
        let space = |of: Id| if let Some(What::Element { space, .. }) = what(of) { *space } else { Space::Html };
        let hidden = |of: Id, unseen: &HashSet<Id>| unseen.contains(&of) || matches!(what(of), Some(What::Hidden));
        match method {
            "DOM.documentUpdated" => return Err(Lost(0)),
            "DOM.childNodeInserted" => {
                let parent = n("parentNodeId")?;
                if hidden(parent, unseen) {
                    forget(&p["node"], unseen);
                } else if let Some(branch) = branch(&p["node"], space(parent), &mut told.ask, unseen) {
                    told.changes.push(Change::In { parent, after: id(&p["previousNodeId"]), branch });
                }
            }
            "DOM.childNodeRemoved" => {
                if !hidden(n("parentNodeId")?, unseen) {
                    told.changes.push(Change::Out(n("nodeId")?));
                }
            }
            "DOM.setChildNodes" => {
                let (parent, nodes) = (n("parentId")?, p["nodes"].as_array().into_iter().flatten());
                if hidden(parent, unseen) {
                    nodes.for_each(|k| forget(k, unseen));
                } else if what(parent).is_some() {
                    let kids = nodes.filter_map(|k| branch(k, space(parent), &mut told.ask, unseen)).collect();
                    told.changes.push(Change::Kids { parent, kids });
                }
            }
            "DOM.childNodeCountUpdated" => {
                let of = n("nodeId")?;
                if !hidden(of, unseen) && tree.get(of).is_some_and(|t| t.kids.is_empty()) && p["childNodeCount"].as_u64() > Some(0) {
                    told.ask.push(children(of));
                }
            }
            "DOM.attributeModified" | "DOM.attributeRemoved" => {
                let (id, name) = (n("nodeId")?, text(&p["name"]));
                if wanted(&name) && !hidden(id, unseen) {
                    told.changes.push(Change::Attr { id, name, value: p["value"].as_str().map(String::from) });
                }
            }
            // Only told that it's another one, and not what it is.
            "DOM.inlineStyleInvalidated" => {
                let all = p["nodeIds"].as_array().into_iter().flatten().filter_map(id).filter(|i| !hidden(*i, unseen));
                told.ask.extend(all.map(|i| ("DOM.getAttributes", json!({ "nodeId": i }))));
            }
            "DOM.characterDataModified" => {
                let id = n("nodeId")?;
                if matches!(what(id), Some(What::Text(_))) {
                    told.changes.push(Change::Text { id, text: text(&p["characterData"]) });
                }
            }
            "DOM.shadowRootPushed" => {
                let host = n("hostId")?;
                if p["root"]["shadowRootType"] == "user-agent" || hidden(host, unseen) {
                    forget(&p["root"], unseen);
                } else {
                    let root = branch(&p["root"], Space::Html, &mut told.ask, unseen);
                    told.changes.push(Change::Inside { host, root });
                }
            }
            "DOM.shadowRootPopped" => {
                let host = n("hostId")?;
                if tree.get(host).is_some_and(|h| h.inside == id(&p["rootId"])) {
                    told.changes.push(Change::Inside { host, root: None });
                }
            }
            "DOM.pseudoElementAdded" => forget(&p["pseudoElement"], unseen),
            _ => {}
        }
        self.keep(told)
    }

    // The answer to DOM.getAttributes, which is asked for when a style is set by the site's code.
    pub fn style(&mut self, id: Id, answer: &Value) -> Result<Told, Lost> {
        let all: Vec<&Value> = answer["attributes"].as_array().into_iter().flatten().collect();
        let value = all.chunks_exact(2).find(|a| a[0] == "style").map(|a| text(a[1]));
        // It can be gone again by now.
        let Some(What::Element { attrs, .. }) = self.tree.get(id).map(|n| &n.what) else { return Ok(Told::default()) };
        if attrs.iter().find(|(n, _)| n == "style").map(|(_, v)| v) == value.as_ref() {
            return Ok(Told::default());
        }
        self.keep(Told { changes: vec![Change::Attr { id, name: "style".into(), value }], ask: vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: i64, tag: &str, attrs: &[&str], kids: Vec<Value>) -> Value {
        json!({ "nodeId": id, "nodeType": 1, "nodeName": tag.to_uppercase(), "localName": tag, "attributes": attrs, "childNodeCount": kids.len(), "children": kids })
    }

    fn words(id: i64, t: &str) -> Value {
        json!({ "nodeId": id, "nodeType": 3, "nodeName": "#text", "localName": "", "nodeValue": t })
    }

    fn feed(body: Vec<Value>) -> Feed {
        let mut f = Feed::default();
        let root = json!({ "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document", "localName": "", "children": [el(2, "body", &[], body)] } });
        assert!(f.whole(&root).unwrap().ask.is_empty());
        f
    }

    #[test]
    fn only_what_can_be_seen_is_told() {
        let f = feed(vec![el(3, "script", &[], vec![words(4, "alert()")]), el(5, "button", &["class", "b", "onclick", "go()"], vec![])]);
        assert_eq!(f.tree.get(3).unwrap().what, What::Hidden);
        assert!(f.tree.get(4).is_none());
        assert_eq!(f.tree.get(5).unwrap().what, What::Element { tag: "button".into(), space: Space::Html, attrs: vec![("class".into(), "b".into())] });
    }

    #[test]
    fn what_comes_after_a_script_ends_up_in_its_place() {
        let mut f = feed(vec![el(3, "script", &[], vec![]), el(5, "p", &[], vec![])]);
        f.hear("DOM.childNodeInserted", &json!({ "parentNodeId": 2, "previousNodeId": 3, "node": el(6, "hr", &[], vec![]) })).unwrap();
        f.hear("DOM.childNodeInserted", &json!({ "parentNodeId": 3, "previousNodeId": 0, "node": words(7, "x") })).unwrap();
        f.hear("DOM.childNodeInserted", &json!({ "parentNodeId": 2, "previousNodeId": 0, "node": el(8, "nav", &[], vec![]) })).unwrap();
        assert_eq!(f.tree.get(2).unwrap().kids, [8, 3, 6, 5]);
        f.hear("DOM.childNodeRemoved", &json!({ "parentNodeId": 2, "nodeId": 3 })).unwrap();
        assert_eq!(f.tree.get(2).unwrap().kids, [8, 6, 5]);
    }

    #[test]
    fn children_it_has_only_counted_are_asked_for() {
        let mut f = feed(vec![]);
        let late = json!({ "nodeId": 9, "nodeType": 1, "nodeName": "UL", "localName": "ul", "attributes": [], "childNodeCount": 2 });
        let told = f.hear("DOM.childNodeInserted", &json!({ "parentNodeId": 2, "previousNodeId": 0, "node": late })).unwrap();
        assert_eq!(told.ask, [children(9)]);
        f.hear("DOM.setChildNodes", &json!({ "parentId": 9, "nodes": [el(10, "li", &[], vec![]), el(11, "li", &[], vec![])] })).unwrap();
        assert_eq!(f.tree.get(9).unwrap().kids, [10, 11]);
        assert!(f.hear("DOM.childNodeCountUpdated", &json!({ "nodeId": 9, "childNodeCount": 3 })).unwrap().ask.is_empty(), "the new one is told by itself");
    }

    #[test]
    fn a_style_set_by_code_is_read_and_told_once() {
        let mut f = feed(vec![el(3, "p", &["style", "top: 1px;"], vec![])]);
        assert_eq!(f.hear("DOM.inlineStyleInvalidated", &json!({ "nodeIds": [3] })).unwrap().ask, [("DOM.getAttributes", json!({ "nodeId": 3 }))]);
        let answer = json!({ "attributes": ["class", "a", "style", "top: 2px;"] });
        assert_eq!(f.style(3, &answer).unwrap().changes, [Change::Attr { id: 3, name: "style".into(), value: Some("top: 2px;".into()) }]);
        assert!(f.style(3, &answer).unwrap().changes.is_empty() && f.style(99, &answer).unwrap().changes.is_empty());
    }

    #[test]
    fn pictures_drawn_in_the_page_shadows_and_frames() {
        let path = json!({ "nodeId": 4, "nodeType": 1, "nodeName": "path", "localName": "path", "attributes": ["d", "M0 0"], "children": [] });
        let svg = json!({ "nodeId": 3, "nodeType": 1, "nodeName": "svg", "localName": "svg", "attributes": [], "children": [path] });
        let frame = json!({ "nodeId": 5, "nodeType": 1, "nodeName": "IFRAME", "localName": "iframe", "attributes": [], "children": [], "contentDocument": { "nodeId": 6, "nodeType": 9, "nodeName": "#document", "localName": "", "compatibilityMode": "QuirksMode", "children": [] } });
        let own = |kind: &str, n: i64| json!({ "nodeId": n, "nodeType": 11, "nodeName": "#document-fragment", "localName": "", "shadowRootType": kind, "children": [words(n + 1, "in")] });
        let mut field = el(7, "input", &[], vec![]);
        field["shadowRoots"] = json!([own("user-agent", 20)]);
        let mut f = feed(vec![svg, frame, field, el(8, "x-card", &[], vec![])]);
        assert!(matches!(&f.tree.get(4).unwrap().what, What::Element { space: Space::Svg, .. }));
        assert_eq!((f.tree.get(5).unwrap().inside, &f.tree.get(6).unwrap().what), (Some(6), &What::Page { quirks: true }));
        assert_eq!(f.tree.get(7).unwrap().inside, None);
        assert_eq!(f.hear("DOM.attributeModified", &json!({ "nodeId": 21, "name": "class", "value": "x" })), Ok(Told::default()), "a field's own parts are Chromium's");
        f.hear("DOM.shadowRootPushed", &json!({ "hostId": 8, "root": own("open", 30) })).unwrap();
        assert_eq!((f.tree.get(8).unwrap().inside, f.tree.get(31).is_some()), (Some(30), true));
        f.hear("DOM.shadowRootPopped", &json!({ "hostId": 8, "rootId": 30 })).unwrap();
        assert_eq!(f.tree.get(8).unwrap().inside, None);
    }

    #[test]
    fn something_it_never_heard_of_starts_the_page_over() {
        let mut f = feed(vec![]);
        assert!(f.hear("DOM.attributeModified", &json!({ "nodeId": 77, "name": "class", "value": "x" })).is_err());
        assert!(f.hear("DOM.documentUpdated", &json!({})).is_err());
        assert!(f.hear("CSS.fontsUpdated", &json!({})).unwrap() == Told::default());
    }
}
