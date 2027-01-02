use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicUsize, Ordering};

use servo_arc::Arc;
use style::author_styles::AuthorStyles;
use style::context::QuirksMode;
use style::data::ElementDataWrapper;
use style::properties::declaration_block::{PropertyDeclarationBlock, parse_style_attribute};
use style::shared_lock::{Locked, SharedRwLock};
use style::stylesheets::{CssRuleType, DocumentStyleSheet, UrlExtraData};
use style::values::AtomIdent;
use style::{Atom, LocalName, Namespace};
use stylo_dom::ElementState;

use gryt_core::page_tree::{Id, Space, Tree, What};

use crate::hints;

pub const HTML: &str = "http://www.w3.org/1999/xhtml";

// A node by its place in `Page::nodes`.
pub type At = u32;

pub struct Node {
    pub id: Id,
    pub at: At,
    pub(crate) page: AtomicPtr<Page>,
    pub parent: Option<At>,
    pub prev: Option<At>,
    pub next: Option<At>,
    pub first: Option<At>,
    pub last: Option<At>,
    pub kind: Kind,
    // What selectors asked about this node and its children, so a change there is known to matter.
    flags: AtomicUsize,
}

pub enum Kind {
    Page(Vec<String>),
    Shadow(Shadow),
    Element(Box<Element>),
    Text(String),
    Hidden,
}

pub struct Shadow {
    pub host: At,
    // The sheets that code gave it.
    pub given: Vec<String>,
    pub styles: AuthorStyles<DocumentStyleSheet>,
}

pub struct Element {
    pub name: LocalName,
    pub space: Namespace,
    pub what: Space,
    pub attrs: Vec<(LocalName, String)>,
    pub id: Option<Atom>,
    pub classes: Vec<AtomIdent>,
    pub style: Option<Arc<Locked<PropertyDeclarationBlock>>>,
    // What its attributes say about its look, weaker than any style.
    pub hints: Option<Arc<Locked<PropertyDeclarationBlock>>>,
    pub state: ElementState,
    pub shadow: Option<At>,
    // The slot it's shown in, and for a slot the nodes shown there.
    pub slot: Option<At>,
    pub slotted: Vec<At>,
    pub sheets: Vec<String>,
    pub(crate) data: ElementDataWrapper,
    pub(crate) has_data: AtomicBool,
    pub(crate) dirty: AtomicBool,
    // How much room there is in it, for the styles that ask. In 64ths of a pixel, and below zero when it isn't known.
    pub(crate) room: [AtomicI32; 2],
    // An animation was started on it once.
    pub(crate) moves: AtomicBool,
}

// SAFETY: `data` is the only part that isn't Sync, and Stylo hands each element to one thread at a time.
unsafe impl Sync for Element {}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| &**n == name).map(|(_, v)| v.as_str())
    }

    // Whether its look has been worked out.
    pub fn looked_at(&self) -> bool {
        self.has_data.load(Ordering::Relaxed)
    }

    pub fn is(&self, name: &str) -> bool {
        self.what == Space::Html && &*self.name == name
    }
}

pub struct Page {
    pub nodes: Vec<Node>,
    pub at: HashMap<Id, At>,
    pub quirks: QuirksMode,
    pub lock: SharedRwLock,
    pub url: UrlExtraData,
}

impl Page {
    pub fn new(tree: &Tree) -> Page {
        Page::with_lock(tree, SharedRwLock::new())
    }

    // What's been read from styles can only be used by pages with the same lock.
    pub fn with_lock(tree: &Tree, lock: SharedRwLock) -> Page {
        let quirks = tree.root.and_then(|r| tree.get(r)).is_some_and(|n| n.what == What::Page { quirks: true });
        let mut page = Page {
            nodes: Vec::with_capacity(tree.len()),
            at: HashMap::with_capacity(tree.len()),
            quirks: if quirks { QuirksMode::Quirks } else { QuirksMode::NoQuirks },
            lock,
            url: UrlExtraData(Arc::new(url::Url::parse("about:blank").unwrap())),
        };
        let mut left: Vec<(Id, Option<At>, bool)> = tree.root.map(|r| (r, None, false)).into_iter().collect();
        while let Some((id, parent, inside)) = left.pop() {
            let Some(n) = tree.get(id) else { continue };
            let Some(kind) = page.kind(&n.what, &n.sheets, parent.filter(|_| inside)) else { continue };
            let at = page.nodes.len() as At;
            page.at.insert(id, at);
            page.nodes.push(Node { id, at, page: AtomicPtr::new(std::ptr::null_mut()), parent: parent.filter(|_| !inside), prev: None, next: None, first: None, last: None, kind, flags: AtomicUsize::new(0) });
            if let Some(p) = parent {
                if inside {
                    if let Kind::Element(e) = &mut page.nodes[p as usize].kind {
                        e.shadow = Some(at);
                    }
                } else if let Some(before) = page.nodes[p as usize].last.replace(at) {
                    page.nodes[before as usize].next = Some(at);
                    page.nodes[at as usize].prev = Some(before);
                } else {
                    page.nodes[p as usize].first = Some(at);
                }
            }
            left.extend(n.kids.iter().rev().map(|k| (*k, Some(at), false)));
            left.extend(n.inside.map(|i| (i, Some(at), true)));
        }
        page.fill_slots();
        page
    }

    // None for a page within a frame, which is a page of its own.
    fn kind(&self, what: &What, sheets: &[String], host: Option<At>) -> Option<Kind> {
        Some(match what {
            What::Page { .. } if host.is_some() => return None,
            What::Page { .. } => Kind::Page(sheets.to_vec()),
            What::Shadow => Kind::Shadow(Shadow { host: host?, given: sheets.to_vec(), styles: AuthorStyles::new() }),
            What::Text(t) => Kind::Text(t.clone()),
            What::Hidden => Kind::Hidden,
            What::Element { tag, space, attrs } => {
                let get = |name: &str| attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
                let parse = |css: &str| Arc::new(self.lock.wrap(parse_style_attribute(css, &self.url, None, self.quirks, CssRuleType::Style)));
                let hints = hints::of(tag, *space, attrs);
                let space_name = match space {
                    Space::Html => HTML,
                    Space::Svg => "http://www.w3.org/2000/svg",
                    Space::Math => "http://www.w3.org/1998/Math/MathML",
                };
                Kind::Element(Box::new(Element {
                    name: LocalName::from(tag.as_str()),
                    space: Namespace::from(space_name),
                    what: *space,
                    attrs: attrs.iter().map(|(n, v)| (LocalName::from(n.as_str()), v.clone())).collect(),
                    id: get("id").filter(|i| !i.is_empty()).map(Atom::from),
                    classes: get("class").unwrap_or_default().split_ascii_whitespace().map(AtomIdent::from).collect(),
                    style: match (get("style"), get(" moves").and_then(|m| m.lines().next())) {
                        // What the site's code moves, after the style so that it wins.
                        (style, Some(moves)) => Some(parse(&format!("{};{moves}", style.unwrap_or_default()))),
                        (style, None) => style.map(parse),
                    },
                    hints: Some(hints).filter(|h| !h.is_empty()).map(|h| parse(&h)),
                    state: state(tag, *space, &get),
                    shadow: None,
                    slot: None,
                    slotted: vec![],
                    sheets: sheets.to_vec(),
                    data: ElementDataWrapper::default(),
                    has_data: AtomicBool::new(false),
                    dirty: AtomicBool::new(true),
                    room: [AtomicI32::new(-1), AtomicI32::new(-1)],
                    moves: false.into(),
                }))
            }
        })
    }

    pub fn element(&self, at: At) -> Option<&Element> {
        match &self.nodes[at as usize].kind {
            Kind::Element(e) => Some(e),
            _ => None,
        }
    }

    // The sheets that code gave this page or shadow.
    pub fn given(&self, root: At) -> &[String] {
        match &self.nodes[root as usize].kind {
            Kind::Page(s) | Kind::Shadow(Shadow { given: s, .. }) => s,
            _ => &[],
        }
    }

    pub fn kids(&self, at: At) -> impl Iterator<Item = At> + '_ {
        std::iter::successors(self.nodes[at as usize].first, |k| self.nodes[*k as usize].next)
    }

    // Every node from here down, in the order they're written, and not what's in a shadow.
    pub fn all_in(&self, root: At) -> impl Iterator<Item = At> + '_ {
        let mut left = vec![root];
        std::iter::from_fn(move || {
            let at = left.pop()?;
            let n = &self.nodes[at as usize];
            if at != root {
                left.extend(n.next);
            }
            left.extend(n.first);
            Some(at)
        })
    }

    // Gives each child of a host the first slot with its name.
    fn fill_slots(&mut self) {
        for host in 0..self.nodes.len() as At {
            let Some(shadow) = self.element(host).and_then(|e| e.shadow) else { continue };
            let mut slots: HashMap<String, At> = HashMap::new();
            for at in self.all_in(shadow) {
                if let Some(e) = self.element(at).filter(|e| e.is("slot")) {
                    slots.entry(e.attr("name").unwrap_or_default().into()).or_insert(at);
                }
            }
            for kid in self.kids(host).collect::<Vec<_>>() {
                let name = match &self.nodes[kid as usize].kind {
                    Kind::Element(e) => e.attr("slot").unwrap_or_default(),
                    Kind::Text(_) => "",
                    _ => continue,
                };
                let Some(slot) = slots.get(name).copied() else { continue };
                if let Kind::Element(e) = &mut self.nodes[kid as usize].kind {
                    e.slot = Some(slot);
                }
                if let Kind::Element(e) = &mut self.nodes[slot as usize].kind {
                    e.slotted.push(kid);
                }
            }
        }
    }

    // The one it's shown in, which is the one its look comes down from.
    pub fn shown_in(&self, at: At) -> Option<At> {
        let parent = self.nodes[at as usize].parent?;
        match &self.nodes[parent as usize].kind {
            Kind::Shadow(s) => Some(s.host),
            Kind::Element(e) if e.shadow.is_some() => match &self.nodes[at as usize].kind {
                Kind::Element(kid) => kid.slot,
                _ => None,
            },
            Kind::Element(_) => Some(parent),
            _ => None,
        }
    }

    // What's shown in it, first to last.
    pub fn shows(&self, at: At) -> Vec<At> {
        match self.element(at) {
            Some(Element { shadow: Some(s), .. }) => self.kids(*s).collect(),
            Some(e) if !e.slotted.is_empty() => e.slotted.clone(),
            _ => self.kids(at).collect(),
        }
    }

    pub fn flags(&self, at: At) -> usize {
        self.nodes[at as usize].flags.load(Ordering::Relaxed)
    }

    pub fn add_flags(&self, at: At, flags: usize) {
        self.nodes[at as usize].flags.fetch_or(flags, Ordering::Relaxed);
    }
}

fn state<'a>(tag: &str, space: Space, get: &impl Fn(&str) -> Option<&'a str>) -> ElementState {
    let mut s = ElementState::DEFINED;
    let has = |name: &str| get(name).is_some();
    if ["a", "area"].contains(&tag) && (has("href") || has("xlink:href")) {
        s |= ElementState::UNVISITED;
    }
    // Somebody's cursor is on it.
    for (name, on) in [(" hover", ElementState::HOVER), (" active", ElementState::ACTIVE)] {
        if has(name) {
            s |= on;
        }
    }
    if space != Space::Html {
        return s;
    }
    if ["button", "input", "select", "textarea", "optgroup", "option", "fieldset"].contains(&tag) {
        s |= if has("disabled") { ElementState::DISABLED } else { ElementState::ENABLED };
    }
    // What a field says now comes under names with a space first, and what the site wrote counts until then.
    match get(" checked") {
        Some("mixed") => s |= ElementState::INDETERMINATE,
        Some("1") => s |= ElementState::CHECKED,
        None if (tag == "input" && has("checked")) || (tag == "option" && has("selected")) => s |= ElementState::CHECKED,
        _ => {}
    }
    if has(" caret") {
        s |= ElementState::FOCUS | ElementState::FOCUSRING;
    }
    if ["input", "select", "textarea"].contains(&tag) {
        s |= if has("required") { ElementState::REQUIRED } else { ElementState::OPTIONAL_ };
    }
    if ["input", "textarea"].contains(&tag) && has("placeholder") && get(" value").unwrap_or_default().is_empty() {
        s |= ElementState::PLACEHOLDER_SHOWN;
    }
    if ["details", "dialog"].contains(&tag) && has("open") {
        s |= ElementState::OPEN;
    }
    let text = match get("type").unwrap_or("text") {
        "button" | "checkbox" | "color" | "file" | "hidden" | "image" | "radio" | "range" | "reset" | "submit" => tag == "textarea",
        _ => ["input", "textarea"].contains(&tag),
    };
    let edit = get("contenteditable").is_some_and(|v| v != "false");
    s | if (text && !has("readonly") && !has("disabled")) || edit { ElementState::READWRITE } else { ElementState::READONLY }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_tree::{Branch, Change};

    use super::*;

    fn el(id: Id, tag: &str, attrs: &[(&str, &str)], kids: Vec<Branch>) -> Branch {
        let attrs = attrs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        Branch { id, what: What::Element { tag: tag.into(), space: Space::Html, attrs }, inside: None, sheets: vec![], kids }
    }

    fn page(kids: Vec<Branch>) -> Page {
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids })).unwrap();
        Page::new(&t)
    }

    fn ids(p: &Page, at: impl IntoIterator<Item = At>) -> Vec<Id> {
        at.into_iter().map(|a| p.nodes[a as usize].id).collect()
    }

    #[test]
    fn everybody_knows_their_neighbours() {
        let p = page(vec![el(2, "ul", &[], vec![el(3, "li", &[], vec![]), el(4, "li", &[], vec![el(5, "b", &[], vec![])]), el(6, "li", &[], vec![])])]);
        let ul = p.at[&2];
        assert_eq!((ids(&p, p.kids(ul)), ids(&p, p.all_in(ul))), (vec![3, 4, 6], vec![2, 3, 4, 5, 6]));
        let li = &p.nodes[p.at[&4] as usize];
        assert_eq!(ids(&p, [li.parent, li.prev, li.next, li.first, li.last].map(Option::unwrap)), [2, 3, 6, 5, 5]);
    }

    #[test]
    fn a_child_is_shown_in_the_slot_with_its_name() {
        let mut host = el(2, "x-card", &[], vec![el(3, "h1", &[("slot", "title")], vec![]), el(4, "p", &[], vec![]), el(5, "i", &[("slot", "gone")], vec![])]);
        host.inside = Some(Box::new(Branch { id: 10, what: What::Shadow, inside: None, sheets: vec!["s".into()], kids: vec![el(11, "slot", &[("name", "title")], vec![]), el(12, "slot", &[], vec![el(13, "em", &[], vec![])])] }));
        let p = page(vec![host]);
        let shows = |id| ids(&p, p.shows(p.at[&id]));
        assert_eq!((shows(2), shows(11), shows(12)), (vec![11, 12], vec![3], vec![4]));
        let shown_in = |id| p.shown_in(p.at[&id]).map(|a| p.nodes[a as usize].id);
        assert_eq!((shown_in(3), shown_in(4), shown_in(5), shown_in(11)), (Some(11), Some(12), None, Some(2)));
        assert_eq!(p.given(p.at[&10]), ["s"]);
    }

    #[test]
    fn a_page_in_a_frame_is_another_page() {
        let mut frame = el(2, "iframe", &[], vec![]);
        frame.inside = Some(Box::new(Branch { id: 3, what: What::Page { quirks: true }, inside: None, sheets: vec![], kids: vec![el(4, "p", &[], vec![])] }));
        let p = page(vec![frame]);
        assert_eq!((p.at.contains_key(&3), p.at.contains_key(&4)), (false, false));
    }

    #[test]
    fn fields_and_links_say_how_they_are() {
        let one = |tag, attrs: &[(&str, &str)]| { let p = page(vec![el(2, tag, attrs, vec![])]); p.element(p.at[&2]).unwrap().state };
        assert!(one("a", &[("href", "")]).contains(ElementState::UNVISITED) && !one("a", &[]).contains(ElementState::UNVISITED));
        assert!(one("input", &[("type", "checkbox"), ("checked", "")]).contains(ElementState::CHECKED | ElementState::READONLY));
        assert!(one("input", &[("placeholder", "x")]).contains(ElementState::PLACEHOLDER_SHOWN | ElementState::READWRITE | ElementState::ENABLED));
        assert!(one("button", &[("disabled", "")]).contains(ElementState::DISABLED));
    }
}
