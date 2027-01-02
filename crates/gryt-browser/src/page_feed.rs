use std::collections::{HashMap, HashSet};

use gryt_core::page_tree::{Branch, Change, Id, Lost, Space, Tree, What, edit};
use serde_json::{Value, json};
use url::Url;

use crate::page_attrs::{asked_for, clean, drawn_by, picture};
use crate::page_names::{Names, address, hide, joined};

const ELEMENT: u64 = 1;
const TEXT: u64 = 3;
const PAGE: u64 = 9;
// A sheet that is bigger than this isn't written into another.
const MAX_IMPORT: usize = 2 << 20;
const FRAGMENT: u64 = 11;

// What these hold is for the site's own code, for a browser without any, or for search engines.
const LEFT_OUT: [&str; 6] = ["base", "meta", "noscript", "script", "template", "title"];

// Run on an element with a sheet, or on the root that was given one. Chromium's own answer is the text from before code changed it.
pub const RULES: &str = "function(at){try{return [...(at<0?this.sheet:this.adoptedStyleSheets[at]).cssRules].map(r=>r.cssText).join('\\n')}catch{return null}}";

// Run on a picture that has more than one to choose from, and waited for. Until the new one is there, Chromium names the old one.
pub const CHOSEN: &str = "function(){const s=()=>this.currentSrc;return this.complete?s():new Promise(r=>['load','error'].forEach(e=>this.addEventListener(e,()=>r(s()),{once:true})))}";

// How many levels are read at once. An answer that goes too deep can't be read at all.
const LEVELS: u32 = 25;

// What's asked for to get the page, for `whole`.
pub fn read() -> (&'static str, Value) {
    ("DOM.getDocument", json!({ "depth": LEVELS, "pierce": true }))
}

// How the page is listened to. Without the spaces, the words on both sides of one would stick together.
pub fn listen() -> (&'static str, Value) {
    ("DOM.enable", json!({ "includeWhitespace": "all" }))
}

// Something Chromium only says when it's asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    // What `kids` says, which is answered with events.
    Kids(Id),
    // DOM.getAttributes, for `style`.
    Attrs(Id),
    // CSS.getStyleSheetText, for `sheet`.
    Css(String),
    // RULES on this node with this number, for `sheet`.
    Rules { sheet: String, node: Id, at: i32 },
    // CHOSEN on this node, for `chosen`.
    Chosen(Id),
}

pub fn kids(of: Id) -> (&'static str, Value) {
    ("DOM.requestChildNodes", json!({ "nodeId": of, "depth": LEVELS, "pierce": true }))
}

// What to tell the apps, and what to ask Chromium for because of it.
#[derive(Debug, Default, PartialEq)]
pub struct Told {
    pub changes: Vec<Change>,
    pub ask: Vec<Ask>,
}

fn id(v: &Value) -> Option<Id> {
    v.as_i64().filter(|n| *n > 0)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn names(v: &Value) -> Vec<String> {
    list(v).map(text).collect()
}

// What a click does is the site's own business.
fn wanted(attr: &str) -> bool {
    !attr.starts_with("on")
}

#[derive(Default)]
struct Css {
    url: String,
    inline: bool,
    // The element it came with, by Chromium's lasting number.
    owner: Option<Id>,
    asked: bool,
    // Changed again while the answer was on its way.
    again: bool,
    // How many times its words couldn't be had.
    failed: u8,
    // How many times it was read again for what it imports.
    joined: u8,
    // Something it imports came while it was being read.
    more: bool,
}

#[derive(Default)]
struct Reader {
    ask: Vec<Ask>,
    // What's in there and not told: Chromium's own parts, and what's in a script.
    unseen: HashSet<Id>,
    sheets: HashMap<String, Css>,
    // The elements that can have a sheet, from the lasting number to the one they're told by.
    owners: HashMap<Id, Id>,
    // The attributes that the site's styles ask for, and the others, which aren't told until one does.
    asked: HashSet<String>,
    held: HashMap<Id, HashMap<String, String>>,
    // Where the addresses in each document start from, and in the one that's being read.
    bases: HashMap<Id, Url>,
    base: Option<Url>,
    // The pictures that Chromium chooses an address for.
    choosing: HashSet<Id>,
    waiting: HashSet<Id>,
    names: Names,
    // What's in each sheet that came from an address, by the name of that, and which sheets import it.
    words: HashMap<String, String>,
    importers: HashMap<String, HashSet<String>>,
}

impl Reader {
    // Everything in there, whatever it is.
    fn forget(&mut self, n: &Value) {
        self.unseen.extend(id(&n["nodeId"]));
        let inside = ["children", "shadowRoots", "pseudoElements"].iter().flat_map(|k| list(&n[*k]));
        inside.chain(n.get("contentDocument")).chain(n.get("templateContent")).for_each(|k| self.forget(k));
    }

    fn kid(&mut self, n: &Value, parent: &What) -> Option<Branch> {
        let (space, css) = match parent {
            What::Element { space, tag, .. } => (*space, tag == "style"),
            _ => (Space::Html, false),
        };
        let mut b = self.branch(n, space)?;
        // The words in a style are told as its sheet.
        if css {
            b.what = What::Hidden;
        }
        if matches!(parent, What::Element { tag, .. } if tag == "picture") && is(&b.what, "img") {
            self.choose(b.id);
            if let What::Element { attrs, .. } = &mut b.what {
                attrs.retain(|(n, _)| n != "src");
            }
        }
        Some(b)
    }

    fn branch(&mut self, n: &Value, around: Space) -> Option<Branch> {
        let id = id(&n["nodeId"])?;
        let (kind, tag) = (n["nodeType"].as_u64()?, n["localName"].as_str().unwrap_or_default());
        // HTML's own names are told in capitals, and the others as they are.
        let space = match tag {
            "svg" => Space::Svg,
            "math" => Space::Math,
            _ if n["nodeName"].as_str().is_some_and(|name| name.bytes().any(|b| b.is_ascii_lowercase())) => around,
            _ => Space::Html,
        };
        let what = match kind {
            ELEMENT if !LEFT_OUT.contains(&tag) => {
                let all: Vec<&Value> = list(&n["attributes"]).collect();
                let all: Vec<(&str, &str)> = all.chunks_exact(2).filter_map(|a| Some((a[0].as_str()?, a[1].as_str()?))).filter(|(name, _)| wanted(name)).collect();
                let kind = all.iter().find(|(n, _)| *n == "type").map(|(_, v)| *v);
                if tag == "img" && all.iter().any(|(n, _)| *n == "srcset") {
                    self.choose(id);
                }
                let told = all.iter().filter_map(|(name, v)| {
                    let value = self.value(id, tag, kind, name, v);
                    match self.attr(id, space, tag, name, Some(value))? {
                        Change::Attr { name, value, .. } => Some((name, value?)),
                        _ => None,
                    }
                });
                What::Element { tag: tag.into(), space, attrs: told.collect() }
            }
            TEXT => What::Text(text(&n["nodeValue"])),
            PAGE => {
                self.base = n["baseURL"].as_str().and_then(|u| Url::parse(u).ok());
                self.bases.extend(self.base.clone().map(|b| (id, b)));
                What::Page { quirks: n["compatibilityMode"] == "QuirksMode" }
            }
            FRAGMENT if n["shadowRootType"].is_string() => What::Shadow,
            _ => {
                self.forget(n);
                self.unseen.remove(&id);
                return Some(Branch { id, what: What::Hidden, inside: None, sheets: vec![], kids: vec![] });
            }
        };
        let mut sheets = names(&n["adoptedStyleSheets"]);
        if let Some(back) = n["backendNodeId"].as_i64().filter(|_| kind == ELEMENT && ["style", "link"].contains(&tag)) {
            self.owners.insert(back, id);
            sheets.extend(self.sheets.iter().find(|(_, s)| s.owner == Some(back)).map(|(name, _)| name.clone()));
        }
        if !n["children"].is_array() && n["childNodeCount"].as_u64() > Some(0) {
            self.ask.push(Ask::Kids(id));
        }
        let kids = list(&n["children"]).filter_map(|k| self.kid(k, &what)).collect();
        // The ones Chromium has made itself, in a field or a film, aren't the site's.
        let (theirs, shadow): (Vec<&Value>, Vec<&Value>) = list(&n["shadowRoots"]).partition(|s| s["shadowRootType"] == "user-agent");
        theirs.into_iter().chain(list(&n["pseudoElements"])).for_each(|s| self.forget(s));
        let inside = shadow.first().copied().or(n.get("contentDocument")).and_then(|i| {
            let outer = self.base.clone();
            let inside = self.branch(i, Space::Html);
            self.base = outer;
            inside
        });
        Some(Branch { id, what, inside: inside.map(Box::new), sheets, kids })
    }

    fn choose(&mut self, img: Id) {
        self.choosing.insert(img);
        // One that's on its way answers with the newest.
        if self.waiting.insert(img) {
            self.ask.push(Ask::Chosen(img));
        }
    }

    fn value(&mut self, id: Id, tag: &str, kind: Option<&str>, name: &str, value: &str) -> String {
        if picture(tag, name) {
            return if self.choosing.contains(&id) { String::new() } else { address(value, self.base.as_ref(), &mut self.names) };
        }
        let value = clean(tag, kind, name, value);
        if name == "style" || value.contains("url(") { hide(&value, self.base.as_ref(), &mut self.names) } else { value }
    }

    fn base_of(&self, tree: &Tree, mut id: Id) -> Option<Url> {
        loop {
            if let Some(base) = self.bases.get(&id) {
                return Some(base.clone());
            }
            id = tree.get(id)?.parent?;
        }
    }

    // None for one that no style asks for.
    fn attr(&mut self, id: Id, space: Space, tag: &str, name: &str, value: Option<String>) -> Option<Change> {
        if drawn_by(space, tag, name) || self.asked.contains(&name.to_ascii_lowercase()) {
            return Some(Change::Attr { id, name: name.into(), value });
        }
        let held = self.held.entry(id).or_default();
        match value {
            Some(v) => held.insert(name.into(), v),
            None => held.remove(name),
        };
        None
    }

    // What has to be told now that there's a style asking for it.
    fn ask_for(&mut self, css: &str, tree: &Tree) -> Vec<Change> {
        let new: HashSet<String> = asked_for(css).filter(|n| !self.asked.contains(n)).collect();
        if new.is_empty() {
            return vec![];
        }
        self.held.retain(|id, _| tree.get(*id).is_some());
        let out = self.held.iter_mut().flat_map(|(id, held)| {
            let now: Vec<String> = held.keys().filter(|n| new.contains(*n)).cloned().collect();
            now.into_iter().map(|name| Change::Attr { id: *id, value: held.remove(&name), name }).collect::<Vec<_>>()
        });
        let out = out.collect();
        self.asked.extend(new);
        out
    }

    fn stale(&mut self, sheet: &str, tree: &Tree) {
        let Some(css) = self.sheets.get_mut(sheet) else { return };
        if std::mem::replace(&mut css.asked, true) {
            css.again = true;
            return;
        }
        let own = css.owner.and_then(|o| self.owners.get(&o)).map(|n| (*n, -1));
        let place = own.or_else(|| tree.adopted(sheet).map(|(n, at)| (n, at as i32)));
        // shortcut: changes in one that another sheet imports aren't seen, until a site does that.
        self.ask.push(match place {
            Some((node, at)) => Ask::Rules { sheet: sheet.into(), node, at },
            None => Ask::Css(sheet.into()),
        });
    }
}

fn pictures<'a>(tree: &'a Tree, within: Option<&'a gryt_core::page_tree::Node>) -> impl Iterator<Item = Id> + 'a {
    within.into_iter().flat_map(|n| &n.kids).copied().filter(|k| tree.get(*k).is_some_and(|n| is(&n.what, "img")))
}

fn is(what: &What, name: &str) -> bool {
    matches!(what, What::Element { tag, .. } if tag == name)
}

// Turns what Chromium says about one page into what the apps need, and knows the page as they do.
#[derive(Default)]
pub struct Feed {
    pub tree: Tree,
    read: Reader,
}

impl Feed {
    // The address behind a name the apps were given. None for one this page never had.
    pub fn address(&self, name: &str) -> Option<&str> {
        self.read.names.get(name).map(String::as_str)
    }

    // Sheets whose words couldn't be had the last time, to be asked for once more. Not for ever, as some can't be read.
    pub fn failed(&mut self) -> Vec<Ask> {
        let tree = &self.tree;
        let late = self.read.sheets.iter_mut().filter(|(name, css)| !css.asked && (1..5).contains(&css.failed) && !tree.sheets.contains_key(*name));
        late.map(|(name, css)| { css.asked = true; Ask::Css(name.clone()) }).collect()
    }

    // The answer to DOM.getDocument.
    pub fn whole(&mut self, answer: &Value) -> Option<Told> {
        self.read.unseen.clear();
        self.read.owners.clear();
        self.read.ask.clear();
        self.read.held.clear();
        self.read.bases.clear();
        self.read.choosing.clear();
        self.read.waiting.clear();
        let root = self.read.branch(&answer["root"], Space::Html)?;
        // Answers that were on their way are forgotten when a page is read again, so what's missing is asked for once more.
        for (name, css) in &mut self.read.sheets {
            css.asked = !self.tree.sheets.contains_key(name);
            if css.asked {
                self.read.ask.push(Ask::Css(name.clone()));
            }
        }
        self.keep(vec![Change::Whole(root)]).ok()
    }

    fn keep(&mut self, changes: Vec<Change>) -> Result<Told, Lost> {
        for c in &changes {
            self.tree.apply(c.clone())?;
        }
        Ok(Told { changes, ask: std::mem::take(&mut self.read.ask) })
    }

    // One of Chromium's events. An error means the page has to be read from the start.
    pub fn hear(&mut self, method: &str, p: &Value) -> Result<Told, Lost> {
        let n = |k: &str| id(&p[k]).ok_or(Lost(0));
        let mut changes = vec![];
        let (tree, read) = (&self.tree, &mut self.read);
        let what = |of: Id| tree.get(of).map(|n| &n.what);
        let hidden = |of: Id, read: &Reader| read.unseen.contains(&of) || matches!(what(of), Some(What::Hidden));
        if let Some(near) = ["parentNodeId", "parentId", "hostId", "nodeId"].iter().find_map(|k| id(&p[*k])) {
            read.base = read.base_of(tree, near);
        }
        match method {
            "DOM.documentUpdated" => return Err(Lost(0)),
            "DOM.childNodeInserted" => {
                let parent = n("parentNodeId")?;
                if hidden(parent, read) {
                    read.forget(&p["node"]);
                } else if let Some(branch) = read.kid(&p["node"], what(parent).ok_or(Lost(parent))?) {
                    let others = tree.get(parent).filter(|n| is(&n.what, "picture") && is(&branch.what, "source"));
                    pictures(tree, others).for_each(|img| read.choose(img));
                    changes.push(Change::In { parent, after: id(&p["previousNodeId"]), branch });
                }
            }
            "DOM.childNodeRemoved" => {
                if !hidden(n("parentNodeId")?, read) {
                    let others = tree.get(n("parentNodeId")?).filter(|n| is(&n.what, "picture"));
                    pictures(tree, others).for_each(|img| read.choose(img));
                    changes.push(Change::Out(n("nodeId")?));
                }
            }
            "DOM.setChildNodes" => {
                let parent = n("parentId")?;
                if hidden(parent, read) {
                    list(&p["nodes"]).for_each(|k| read.forget(k));
                } else if let Some(what) = what(parent) {
                    let kids = list(&p["nodes"]).filter_map(|k| read.kid(k, what)).collect();
                    changes.push(Change::Kids { parent, kids });
                }
            }
            "DOM.childNodeCountUpdated" => {
                let of = n("nodeId")?;
                if !hidden(of, read) && tree.get(of).is_some_and(|t| t.kids.is_empty()) && p["childNodeCount"].as_u64() > Some(0) {
                    read.ask.push(Ask::Kids(of));
                }
            }
            "DOM.attributeModified" | "DOM.attributeRemoved" => {
                let (id, name) = (n("nodeId")?, text(&p["name"]));
                if wanted(&name) && !hidden(id, read) {
                    let Some(What::Element { tag, space, attrs }) = what(id) else { return Err(Lost(id)) };
                    let kind = attrs.iter().find(|(n, _)| n == "type").map(|(_, v)| v.as_str());
                    if ["src", "srcset", "sizes", "media", "type"].contains(&&*name) {
                        if tag == "source" {
                            pictures(tree, tree.get(id).and_then(|n| tree.get(n.parent?))).for_each(|img| read.choose(img));
                        } else if tag == "img" && (name == "srcset" || read.choosing.contains(&id)) {
                            read.choose(id);
                            return self.keep(vec![]);
                        }
                    }
                    let value = p["value"].as_str().map(|v| read.value(id, tag, kind, &name, v));
                    changes.extend(read.attr(id, *space, tag, &name, value));
                }
            }
            // Only told that it's another one, and not what it is.
            "DOM.inlineStyleInvalidated" => {
                let all: Vec<Id> = list(&p["nodeIds"]).filter_map(id).filter(|i| !hidden(*i, read)).collect();
                read.ask.extend(all.into_iter().map(Ask::Attrs));
            }
            "DOM.characterDataModified" => {
                let id = n("nodeId")?;
                if matches!(what(id), Some(What::Text(_))) {
                    changes.push(Change::Text { id, text: text(&p["characterData"]) });
                }
            }
            "DOM.shadowRootPushed" => {
                let host = n("hostId")?;
                if p["root"]["shadowRootType"] == "user-agent" || hidden(host, read) {
                    read.forget(&p["root"]);
                } else {
                    let root = read.branch(&p["root"], Space::Html);
                    changes.push(Change::Inside { host, root });
                }
            }
            "DOM.shadowRootPopped" => {
                let host = n("hostId")?;
                if tree.get(host).is_some_and(|h| h.inside == id(&p["rootId"])) {
                    changes.push(Change::Inside { host, root: None });
                }
            }
            "DOM.pseudoElementAdded" => read.forget(&p["pseudoElement"]),
            "DOM.adoptedStyleSheetsModified" => {
                let id = n("nodeId")?;
                if what(id).is_some() {
                    changes.push(Change::Uses { id, sheets: names(&p["adoptedStyleSheets"]) });
                }
            }
            "CSS.styleSheetAdded" if p["header"]["origin"] == "regular" => {
                let (h, name) = (&p["header"], text(&p["header"]["styleSheetId"]));
                let owner = id(&h["ownerNode"]);
                if let Some(id) = owner.and_then(|o| read.owners.get(&o)).filter(|id| what(**id).is_some()) {
                    changes.push(Change::Uses { id: *id, sheets: vec![name.clone()] });
                }
                read.sheets.insert(name.clone(), Css { url: text(&h["sourceURL"]), inline: h["isInline"] == true, owner, asked: true, again: false, failed: 0, joined: 0, more: false });
                read.ask.push(Ask::Css(name));
            }
            // The window is another size, and then another picture can fit better.
            "CSS.mediaQueryResultChanged" => {
                read.choosing.retain(|id| what(*id).is_some());
                read.choosing.clone().into_iter().for_each(|img| read.choose(img));
            }
            "CSS.styleSheetChanged" => read.stale(p["styleSheetId"].as_str().unwrap_or_default(), tree),
            "CSS.styleSheetRemoved" => {
                let name = text(&p["styleSheetId"]);
                if read.sheets.remove(&name).is_some() && tree.sheets.contains_key(&name) {
                    changes.push(Change::SheetOut(name));
                }
            }
            // Another page can come from another process, which counts from one again and never takes back the old sheets.
            "Page.frameNavigated" if p["frame"]["parentId"].is_null() => {
                read.sheets.clear();
                read.asked.clear();
                read.names.clear();
                read.words.clear();
                read.importers.clear();
                changes.extend(tree.sheets.keys().cloned().map(Change::SheetOut));
            }
            _ => {}
        }
        self.keep(changes)
    }

    // The answer to Ask::Attrs, which is asked for when a style is set by the site's code.
    pub fn style(&mut self, id: Id, answer: &Value) -> Result<Told, Lost> {
        let all: Vec<&Value> = list(&answer["attributes"]).collect();
        let base = self.read.base_of(&self.tree, id);
        let value = all.chunks_exact(2).find(|a| a[0] == "style").and_then(|a| a[1].as_str()).map(|v| hide(v, base.as_ref(), &mut self.read.names));
        // It can be gone again by now.
        let Some(What::Element { attrs, .. }) = self.tree.get(id).map(|n| &n.what) else { return Ok(Told::default()) };
        if attrs.iter().find(|(n, _)| n == "style").map(|(_, v)| v) == value.as_ref() {
            return Ok(Told::default());
        }
        self.keep(vec![Change::Attr { id, name: "style".into(), value }])
    }

    // What a field says now, under a name of ours. Nothing when that's as it was.
    pub fn says(&mut self, id: Id, name: &str, value: Option<String>) -> Result<Told, Lost> {
        let Some(What::Element { attrs, .. }) = self.tree.get(id).map(|n| &n.what) else { return Ok(Told::default()) };
        if attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v) == value.as_ref() {
            return Ok(Told::default());
        }
        self.keep(vec![Change::Attr { id, name: name.into(), value }])
    }

    // What the site's code moves on an element, in a style's own words.
    pub fn moves(&mut self, id: Id, css: Option<String>) -> Result<Told, Lost> {
        let base = self.read.base_of(&self.tree, id);
        let css = css.map(|c| hide(&c, base.as_ref(), &mut self.read.names));
        self.says(id, crate::page_moves::NAME, css)
    }

    // The answer to Ask::Chosen. None when there's none to get.
    pub fn chosen(&mut self, id: Id, url: Option<&str>) -> Result<Told, Lost> {
        self.read.waiting.remove(&id);
        let Some(url) = url else { return Ok(Told::default()) };
        let name = address(url, None, &mut self.read.names);
        let Some(What::Element { attrs, .. }) = self.tree.get(id).map(|n| &n.what) else { return Ok(Told::default()) };
        if attrs.iter().any(|(n, v)| n == "src" && *v == name) {
            return Ok(Told::default());
        }
        self.keep(vec![Change::Attr { id, name: "src".into(), value: Some(name) }])
    }

    // The answer to Ask::Css and Ask::Rules. None when it couldn't be read, and then it stays as it was.
    pub fn sheet(&mut self, name: &str, new: Option<&str>) -> Result<Told, Lost> {
        let Some(css) = self.read.sheets.get_mut(name) else { return Ok(Told::default()) };
        let (inline, url) = (css.inline, css.url.clone());
        css.asked = false;
        css.failed += u8::from(new.is_none());
        let again = std::mem::take(&mut css.again);
        if std::mem::take(&mut css.more) && !again {
            css.asked = true;
            self.read.ask.push(Ask::Css(name.into()));
        }
        let (owner, own) = (css.owner.filter(|_| css.inline), Url::parse(&css.url).ok());
        let owner = owner.and_then(|o| self.read.owners.get(&o));
        let place = owner.copied().or_else(|| self.tree.adopted(name).map(|(id, _)| id));
        let base = place.and_then(|id| self.read.base_of(&self.tree, id)).or(own);
        if again {
            self.read.stale(name, &self.tree);
        }
        let id = name.to_string();
        let read = &mut self.read;
        let new = new.map(|css| {
            let css = hide(css, base.as_ref(), &mut read.names);
            joined(&css, |from| {
                read.importers.entry(from.into()).or_default().insert(name.into());
                read.words.get(from).cloned()
            })
        });
        if let Some(css) = new.as_ref().filter(|css| !inline && !url.is_empty() && css.len() < MAX_IMPORT) {
            let called = address(&url, None, &mut read.names);
            if read.words.insert(called.clone(), css.clone()).as_ref() != Some(css) {
                // Each only a few times, as two sheets can import each other.
                for by in read.importers.get(&called).into_iter().flatten().filter(|by| *by != name) {
                    if let Some(css) = read.sheets.get_mut(by).filter(|c| !c.asked && c.joined < 20) {
                        (css.asked, css.joined) = (true, css.joined + 1);
                        read.ask.push(Ask::Css(by.clone()));
                    } else if let Some(css) = read.sheets.get_mut(by).filter(|c| c.joined < 20) {
                        (css.more, css.joined) = (true, css.joined + 1);
                    }
                }
            }
        }
        let new = new.as_deref();
        let change = match (new, self.tree.sheets.get(name)) {
            (None, _) => None,
            (Some(new), None) => Some(Change::Sheet { id, css: new.into() }),
            (Some(new), Some(old)) if old == new => None,
            (Some(new), Some(old)) => {
                let (start, end, css) = edit(old, new);
                Some(Change::SheetEdit { id, start, end, css: css.into() })
            }
        };
        let mut changes = new.map_or(vec![], |css| self.read.ask_for(css, &self.tree));
        changes.extend(change);
        self.keep(changes)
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
        assert_eq!(told.ask, [Ask::Kids(9)]);
        f.hear("DOM.setChildNodes", &json!({ "parentId": 9, "nodes": [el(10, "li", &[], vec![]), el(11, "li", &[], vec![])] })).unwrap();
        assert_eq!(f.tree.get(9).unwrap().kids, [10, 11]);
        assert!(f.hear("DOM.childNodeCountUpdated", &json!({ "nodeId": 9, "childNodeCount": 3 })).unwrap().ask.is_empty(), "the new one is told by itself");
    }

    #[test]
    fn a_style_set_by_code_is_read_and_told_once() {
        let mut f = feed(vec![el(3, "p", &["style", "top: 1px;"], vec![])]);
        assert_eq!(f.hear("DOM.inlineStyleInvalidated", &json!({ "nodeIds": [3] })).unwrap().ask, [Ask::Attrs(3)]);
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

    fn added(name: &str, owner: Option<i64>) -> Value {
        json!({ "header": { "styleSheetId": name, "origin": "regular", "sourceURL": "https://gryt.chat/a.css", "ownerNode": owner } })
    }

    fn styled() -> Feed {
        let mut style = el(3, "style", &[], vec![words(4, "p{top:1px}")]);
        style["backendNodeId"] = 103.into();
        let mut f = feed(vec![style, el(5, "x-card", &[], vec![])]);
        let told = f.hear("CSS.styleSheetAdded", &added("a", Some(103))).unwrap();
        assert_eq!(told, Told { changes: vec![Change::Uses { id: 3, sheets: vec!["a".into()] }], ask: vec![Ask::Css("a".into())] });
        f.sheet("a", Some("p{top:1px}")).unwrap();
        f
    }

    #[test]
    fn a_sheet_goes_with_its_element_and_its_words_are_told_once() {
        let mut f = styled();
        assert_eq!((&f.tree.get(4).unwrap().what, f.tree.sheets["a"].as_str()), (&What::Hidden, "p{top:1px}"));
        f.hear("DOM.childNodeInserted", &json!({ "parentNodeId": 3, "previousNodeId": 4, "node": words(6, "b{}") })).unwrap();
        assert_eq!(f.tree.get(6).unwrap().what, What::Hidden);
        let gone = f.hear("CSS.styleSheetRemoved", &json!({ "styleSheetId": "a" })).unwrap();
        assert_eq!(gone.changes, [Change::SheetOut("a".into())]);
        assert!(f.sheet("a", Some("late")).unwrap().changes.is_empty());
    }

    #[test]
    fn one_told_before_its_page_finds_its_element() {
        let mut f = Feed::default();
        f.hear("CSS.styleSheetAdded", &added("a", Some(103))).unwrap();
        let mut link = el(3, "link", &[], vec![]);
        link["backendNodeId"] = 103.into();
        f.whole(&json!({ "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document", "localName": "", "children": [link], "adoptedStyleSheets": ["b"] } })).unwrap();
        assert_eq!((&f.tree.get(3).unwrap().sheets[..], &f.tree.get(1).unwrap().sheets[..]), (&["a".to_string()][..], &["b".to_string()][..]));
        let mut again = || f.whole(&json!({ "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document", "localName": "", "children": [] } })).unwrap().ask;
        assert_eq!(again(), [Ask::Css("a".into())], "its words hadn't come yet");
        f.sheet("a", Some("p{top:1px}")).unwrap();
        assert!(f.whole(&json!({ "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document", "localName": "", "children": [] } })).unwrap().ask.is_empty());
    }

    #[test]
    fn rules_put_in_by_code_are_read_from_the_page_one_at_a_time() {
        let mut f = styled();
        let changed = |f: &mut Feed, s: &str| f.hear("CSS.styleSheetChanged", &json!({ "styleSheetId": s })).unwrap().ask;
        let rules = |sheet: &str, node, at| Ask::Rules { sheet: sheet.into(), node, at };
        assert_eq!(changed(&mut f, "a"), [rules("a", 3, -1)]);
        assert!(changed(&mut f, "a").is_empty() && changed(&mut f, "a").is_empty(), "it's on its way");
        let told = f.sheet("a", Some("p{top:1px}b{}")).unwrap();
        assert_eq!(told, Told { changes: vec![Change::SheetEdit { id: "a".into(), start: 10, end: 0, css: "b{}".into() }], ask: vec![rules("a", 3, -1)] });
        assert_eq!(f.sheet("a", None).unwrap(), Told::default());
        f.hear("CSS.styleSheetAdded", &added("b", None)).unwrap();
        f.sheet("b", Some("")).unwrap();
        f.hear("DOM.adoptedStyleSheetsModified", &json!({ "nodeId": 1, "adoptedStyleSheets": ["x", "b"] })).unwrap();
        assert_eq!(changed(&mut f, "b"), [rules("b", 1, 1)]);
    }

    #[test]
    fn what_a_sheet_imports_comes_with_it() {
        let mut f = styled();
        let from = |name: &str, url: &str| json!({ "header": { "styleSheetId": name, "origin": "regular", "sourceURL": url, "ownerNode": null } });
        f.hear("CSS.styleSheetAdded", &from("main", "https://gryt.chat/css/main.css")).unwrap();
        f.hear("CSS.styleSheetAdded", &from("fonts", "https://f.test/css?family=Owl")).unwrap();
        let css = "@import url(https://f.test/css?family=Owl);p{top:2px}";
        f.sheet("main", Some(css)).unwrap();
        assert_eq!(f.tree.sheets["main"], "p{top:2px}", "it isn't here yet");
        assert_eq!(f.sheet("fonts", Some("b{top:3px}")).unwrap().ask, [Ask::Css("main".into())]);
        f.sheet("main", Some(css)).unwrap();
        assert_eq!(f.tree.sheets["main"], "b{top:3px}p{top:2px}");
        assert!(f.sheet("fonts", Some("b{top:3px}")).unwrap().ask.is_empty(), "nothing new");
        assert_eq!(f.sheet("fonts", Some("b{top:4px}")).unwrap().ask, [Ask::Css("main".into())]);
        assert!(f.sheet("fonts", Some("b{top:5px}")).unwrap().ask.is_empty(), "the answer is on its way");
        assert_eq!(f.sheet("main", Some(css)).unwrap().ask, [Ask::Css("main".into())], "and then once more");
    }

    #[test]
    fn a_sheet_that_couldnt_be_had_is_asked_for_again() {
        let mut f = styled();
        f.hear("CSS.styleSheetAdded", &added("b", None)).unwrap();
        assert!(f.failed().is_empty(), "the first answer is on its way");
        for _ in 0..4 {
            f.sheet("b", None).unwrap();
            assert_eq!(f.failed(), [Ask::Css("b".into())]);
            assert!(f.failed().is_empty(), "once at a time");
        }
        f.sheet("b", None).unwrap();
        assert!(f.failed().is_empty(), "some can't be read at all");
    }

    #[test]
    fn another_page_starts_without_the_old_ones_sheets() {
        let mut f = styled();
        let to = |parent: Value| json!({ "frame": { "id": "F", "parentId": parent } });
        assert!(f.hear("Page.frameNavigated", &to("E".into())).unwrap().changes.is_empty(), "a frame in it isn't the page");
        assert_eq!(f.hear("Page.frameNavigated", &to(Value::Null)).unwrap().changes, [Change::SheetOut("a".into())]);
        f.hear("CSS.styleSheetAdded", &added("new", Some(103))).unwrap();
        let mut style = el(3, "style", &[], vec![]);
        style["backendNodeId"] = 103.into();
        f.whole(&json!({ "root": style })).unwrap();
        assert_eq!(f.tree.get(3).unwrap().sheets, ["new"]);
    }

    #[test]
    fn an_attribute_is_told_once_a_style_asks_for_it() {
        let mut f = feed(vec![el(3, "div", &["class", "a", "data-theme", "dark", "data-user", "42"], vec![]), el(5, "input", &["type", "hidden", "value", "secret"], vec![])]);
        let attrs = |f: &Feed, id| match &f.tree.get(id).unwrap().what { What::Element { attrs, .. } => attrs.clone(), _ => vec![] };
        let pair = |n: &str, v: &str| (n.to_string(), v.to_string());
        assert_eq!((attrs(&f, 3), attrs(&f, 5)), (vec![pair("class", "a")], vec![pair("type", "hidden"), pair("value", "")]));
        let set = |name: &str, v: &str| json!({ "nodeId": 3, "name": name, "value": v });
        assert!(f.hear("DOM.attributeModified", &set("data-theme", "light")).unwrap().changes.is_empty());
        f.hear("CSS.styleSheetAdded", &added("a", None)).unwrap();
        f.sheet("a", Some("[data-theme=light]{color:red}")).unwrap();
        assert_eq!(attrs(&f, 3), [pair("class", "a"), pair("data-theme", "light")]);
        f.hear("DOM.attributeModified", &set("data-theme", "dark")).unwrap();
        f.hear("DOM.attributeModified", &json!({ "nodeId": 5, "name": "value", "value": "another" })).unwrap();
        assert_eq!((attrs(&f, 3)[1].clone(), attrs(&f, 5)[1].clone()), (pair("data-theme", "dark"), pair("value", "")));
    }

    #[test]
    fn no_address_gets_out() {
        let img = |id, attrs: &[&str]| el(id, "img", attrs, vec![]);
        let choice = el(6, "picture", &[], vec![el(7, "source", &["srcset", "big.png"], vec![]), img(8, &["src", "c.png"])]);
        let body = el(2, "body", &[], vec![img(3, &["src", "me.png?key=secret"]), img(4, &["srcset", "a.png 1x, b.png 2x"]), el(5, "div", &["style", "background:url(d.png)"], vec![]), choice]);
        let mut f = Feed::default();
        let told = f.whole(&json!({ "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document", "localName": "", "baseURL": "https://a.example/deep/", "children": [body] } })).unwrap();
        assert_eq!(told.ask, [Ask::Chosen(4), Ask::Chosen(8)]);
        let value = |f: &Feed, id, name: &str| match &f.tree.get(id).unwrap().what { What::Element { attrs, .. } => attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()), _ => None };
        assert_eq!(f.address(&value(&f, 3, "src").unwrap()), Some("https://a.example/deep/me.png?key=secret"));
        assert!(value(&f, 5, "style").unwrap().starts_with("background:url(\"gryt:"));
        f.chosen(4, Some("https://a.example/deep/b.png")).unwrap();
        assert!(f.chosen(4, Some("https://a.example/deep/b.png")).unwrap().changes.is_empty());
        assert_eq!(f.address(&value(&f, 4, "src").unwrap()), Some("https://a.example/deep/b.png"));
        f.chosen(8, None).unwrap();
        let set = |id: i64, name: &str| json!({ "nodeId": id, "name": name, "value": "new.png" });
        assert_eq!(f.hear("DOM.attributeModified", &set(7, "srcset")).unwrap().ask, [Ask::Chosen(8)]);
        assert_eq!(f.hear("DOM.attributeModified", &set(4, "src")).unwrap(), Told { changes: vec![], ask: vec![Ask::Chosen(4)] });
        f.hear("DOM.attributeModified", &set(3, "src")).unwrap();
        assert_eq!(f.address(&value(&f, 3, "src").unwrap()), Some("https://a.example/deep/new.png"));
        assert!(f.hear("CSS.mediaQueryResultChanged", &json!({})).unwrap().ask.is_empty(), "both are on their way");
        f.chosen(8, Some("https://a.example/deep/big.png")).unwrap();
        assert_eq!(f.hear("CSS.mediaQueryResultChanged", &json!({})).unwrap().ask, [Ask::Chosen(8)]);
        f.hear("CSS.styleSheetAdded", &added("a", None)).unwrap();
        f.sheet("a", Some("p{background:url(q.png)}")).unwrap();
        assert!(!format!("{:?}", f.tree).contains(".png"));
    }

    #[test]
    fn something_it_never_heard_of_starts_the_page_over() {
        let mut f = feed(vec![]);
        assert!(f.hear("DOM.attributeModified", &json!({ "nodeId": 77, "name": "class", "value": "x" })).is_err());
        assert!(f.hear("DOM.documentUpdated", &json!({})).is_err());
        assert!(f.hear("CSS.fontsUpdated", &json!({})).unwrap() == Told::default());
    }
}
