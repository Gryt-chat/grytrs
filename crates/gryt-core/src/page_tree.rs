use std::collections::HashMap;

use serde::{Deserialize, Serialize};

// Chromium's number for a node, the same for as long as the page is there.
pub type Id = i64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Space {
    #[default]
    Html,
    Svg,
    Math,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    // True for a page in quirks mode, which has other rules for its layout.
    Page { quirks: bool },
    Element { tag: String, space: Space, attrs: Vec<(String, String)> },
    Shadow,
    Text(String),
    // Nobody sees it, but what comes after it has to know where it is.
    Hidden,
}

// A node with everything in it, as it's sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub id: Id,
    pub what: What,
    // What's shown instead of its children: a shadow root, or a frame's own page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<Box<Branch>>,
    // The sheets it brings with it, in order: its own, or the ones code gave a page or a shadow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kids: Vec<Branch>,
}

// One thing the site's own code did to the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Change {
    Whole(Branch),
    // After this one among its parent's children, or first.
    In { parent: Id, after: Option<Id>, branch: Branch },
    Out(Id),
    Kids { parent: Id, kids: Vec<Branch> },
    Inside { host: Id, root: Option<Branch> },
    Attr { id: Id, name: String, value: Option<String> },
    Text { id: Id, text: String },
    Uses { id: Id, sheets: Vec<String> },
    Sheet { id: String, css: String },
    // Everything but the first `start` and the last `end` bytes is another text now.
    SheetEdit { id: String, start: usize, end: usize, css: String },
    SheetOut(String),
}

// What's between what two texts have in common, as in SheetEdit.
pub fn edit<'a>(old: &str, new: &'a str) -> (usize, usize, &'a str) {
    let same = |a: &mut dyn Iterator<Item = (char, char)>| a.take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum::<usize>();
    let start = same(&mut old.chars().zip(new.chars()));
    let end = same(&mut old[start..].chars().rev().zip(new[start..].chars().rev()));
    (start, end, &new[start..new.len() - end])
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub parent: Option<Id>,
    pub what: What,
    pub inside: Option<Id>,
    pub sheets: Vec<String>,
    pub kids: Vec<Id>,
}

// A change for something that isn't here. The whole page has to be asked for again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lost(pub Id);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub root: Option<Id>,
    nodes: HashMap<Id, Node>,
    pub sheets: HashMap<String, String>,
}

impl Tree {
    pub fn get(&self, id: Id) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    // Every element with one of these tags, in no order.
    pub fn tagged<'a>(&'a self, tags: &'a [&str]) -> impl Iterator<Item = Id> + 'a {
        self.nodes.iter().filter(move |(_, n)| matches!(&n.what, What::Element { tag, space: Space::Html, .. } if tags.contains(&tag.as_str()))).map(|(id, _)| *id)
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    // A root that was given this sheet by code, and which of its sheets it is.
    pub fn adopted(&self, sheet: &str) -> Option<(Id, usize)> {
        self.nodes.iter().filter(|(_, n)| !matches!(n.what, What::Element { .. })).find_map(|(id, n)| Some((*id, n.sheets.iter().position(|s| s == sheet)?)))
    }

    fn node(&mut self, id: Id) -> Result<&mut Node, Lost> {
        self.nodes.get_mut(&id).ok_or(Lost(id))
    }

    // Goes by a list and not by itself, as a site decides how deep its page is.
    fn plant(&mut self, parent: Option<Id>, branch: Branch) -> Id {
        let top = branch.id;
        let mut left = vec![(parent, branch)];
        while let Some((parent, b)) = left.pop() {
            self.cut(b.id);
            let (inside, kids) = (b.inside.as_ref().map(|s| s.id), b.kids.iter().map(|k| k.id).collect());
            left.extend(b.inside.into_iter().map(|s| (Some(b.id), *s)));
            left.extend(b.kids.into_iter().map(|k| (Some(b.id), k)));
            self.nodes.insert(b.id, Node { parent, what: b.what, inside, sheets: b.sheets, kids });
        }
        top
    }

    // Takes it out with everything in it. The one it was in still counts it among its children.
    fn cut(&mut self, id: Id) {
        let mut left = vec![id];
        while let Some(id) = left.pop() {
            if let Some(n) = self.nodes.remove(&id) {
                left.extend(n.inside.into_iter().chain(n.kids));
            }
        }
    }

    // Everything there is, for somebody who wasn't here from the start. One level at a time, as a site decides how deep its page is.
    pub fn told(&self) -> Vec<Change> {
        let Some(root) = self.root else { return vec![] };
        let alone = |id: &Id| self.nodes.get(id).map(|n| Branch { id: *id, what: n.what.clone(), inside: None, sheets: n.sheets.clone(), kids: vec![] });
        let sheets = self.sheets.iter().map(|(id, css)| Change::Sheet { id: id.clone(), css: css.clone() });
        let mut out: Vec<Change> = sheets.chain(alone(&root).map(Change::Whole)).collect();
        let mut left = vec![root];
        while let Some(id) = left.pop() {
            let Some(n) = self.nodes.get(&id) else { continue };
            if !n.kids.is_empty() {
                out.push(Change::Kids { parent: id, kids: n.kids.iter().filter_map(alone).collect() });
            }
            out.extend(n.inside.map(|i| Change::Inside { host: id, root: alone(&i) }));
            left.extend(n.inside.iter().chain(&n.kids));
        }
        out
    }

    pub fn apply(&mut self, change: Change) -> Result<(), Lost> {
        match change {
            Change::Whole(branch) => {
                self.nodes.clear();
                self.root = Some(self.plant(None, branch));
            }
            Change::In { parent, after, branch } => {
                if let Some(a) = after.filter(|a| self.nodes.get(&parent).is_none_or(|n| !n.kids.contains(a))) {
                    return Err(Lost(a));
                }
                self.node(parent)?;
                // One that's moved is told as new, and can still be where it was.
                if let Some(old) = self.nodes.get(&branch.id).and_then(|n| n.parent) {
                    self.node(old)?.kids.retain(|k| *k != branch.id);
                }
                let id = self.plant(Some(parent), branch);
                let kids = &mut self.node(parent)?.kids;
                let at = after.and_then(|a| kids.iter().position(|k| *k == a)).map_or(0, |i| i + 1);
                kids.insert(at, id);
            }
            Change::Out(id) => {
                let parent = self.node(id)?.parent;
                self.cut(id);
                if let Some(p) = parent {
                    self.node(p)?.kids.retain(|k| *k != id);
                }
            }
            Change::Kids { parent, kids } => {
                let old = std::mem::take(&mut self.node(parent)?.kids);
                old.into_iter().for_each(|k| self.cut(k));
                let new = kids.into_iter().map(|k| self.plant(Some(parent), k)).collect();
                self.node(parent)?.kids = new;
            }
            Change::Inside { host, root } => {
                if let Some(old) = self.node(host)?.inside.take() {
                    self.cut(old);
                }
                let new = root.map(|r| self.plant(Some(host), r));
                self.node(host)?.inside = new;
            }
            Change::Attr { id, name, value } => {
                let What::Element { attrs, .. } = &mut self.node(id)?.what else { return Err(Lost(id)) };
                match (attrs.iter().position(|(n, _)| *n == name), value) {
                    (Some(i), Some(v)) => attrs[i].1 = v,
                    (Some(i), None) => drop(attrs.remove(i)),
                    (None, Some(v)) => attrs.push((name, v)),
                    (None, None) => {}
                }
            }
            Change::Text { id, text } => match &mut self.node(id)?.what {
                What::Text(t) => *t = text,
                _ => return Err(Lost(id)),
            },
            Change::Uses { id, sheets } => self.node(id)?.sheets = sheets,
            // They stay when the page is read again, as they're told by themselves.
            Change::Sheet { id, css } => drop(self.sheets.insert(id, css)),
            Change::SheetEdit { id, start, end, css } => {
                let old = &mut self.sheets.get_mut(&id).ok_or(Lost(0))?;
                let to = old.len().checked_sub(end).filter(|to| *to >= start).ok_or(Lost(0))?;
                if !old.is_char_boundary(start) || !old.is_char_boundary(to) {
                    return Err(Lost(0));
                }
                old.replace_range(start..to, &css);
            }
            Change::SheetOut(id) => drop(self.sheets.remove(&id)),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(id: Id, tag: &str, kids: Vec<Branch>) -> Branch {
        Branch { id, what: What::Element { tag: tag.into(), space: Space::Html, attrs: vec![] }, inside: None, sheets: vec![], kids }
    }

    fn text(id: Id, t: &str) -> Branch {
        Branch { id, what: What::Text(t.into()), inside: None, sheets: vec![], kids: vec![] }
    }

    fn tree() -> Tree {
        let mut t = Tree::default();
        let page = Branch { id: 1, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(2, "body", vec![el(3, "p", vec![text(4, "owl")]), el(5, "ul", vec![])])] };
        t.apply(Change::Whole(page)).unwrap();
        t
    }

    fn kids(t: &Tree, id: Id) -> Vec<Id> {
        t.get(id).unwrap().kids.clone()
    }

    #[test]
    fn things_come_and_go_where_the_site_puts_them() {
        let mut t = tree();
        t.apply(Change::In { parent: 2, after: Some(3), branch: el(6, "hr", vec![]) }).unwrap();
        t.apply(Change::In { parent: 2, after: None, branch: el(7, "nav", vec![text(8, "menu")]) }).unwrap();
        assert_eq!(kids(&t, 2), [7, 3, 6, 5]);
        t.apply(Change::Out(7)).unwrap();
        assert_eq!((kids(&t, 2), t.get(8)), (vec![3, 6, 5], None));
        t.apply(Change::Kids { parent: 5, kids: vec![el(9, "li", vec![]), el(10, "li", vec![])] }).unwrap();
        t.apply(Change::Kids { parent: 5, kids: vec![el(10, "li", vec![text(11, "one")])] }).unwrap();
        assert_eq!((kids(&t, 5), t.get(9).is_none(), t.len()), (vec![10], true, 8));
    }

    #[test]
    fn one_that_is_moved_is_only_in_its_new_place() {
        let mut t = tree();
        t.apply(Change::In { parent: 5, after: None, branch: el(3, "p", vec![text(4, "owl")]) }).unwrap();
        assert_eq!((kids(&t, 2), kids(&t, 5), t.get(3).unwrap().parent, t.len()), (vec![5], vec![3], Some(5), 5));
    }

    #[test]
    fn one_can_change_places_among_its_own() {
        let mut t = tree();
        t.apply(Change::In { parent: 2, after: Some(5), branch: el(3, "p", vec![]) }).unwrap();
        assert_eq!(kids(&t, 2), [5, 3]);
    }

    #[test]
    fn attributes_words_and_shadows() {
        let mut t = tree();
        let attr = |v: Option<&str>| Change::Attr { id: 3, name: "class".into(), value: v.map(String::from) };
        let attrs = |t: &Tree| match &t.get(3).unwrap().what { What::Element { attrs, .. } => attrs.clone(), _ => vec![] };
        t.apply(attr(Some("a"))).unwrap();
        t.apply(attr(Some("b"))).unwrap();
        assert_eq!(attrs(&t), [("class".to_string(), "b".to_string())]);
        t.apply(attr(None)).unwrap();
        assert!(attrs(&t).is_empty());
        t.apply(Change::Text { id: 4, text: "two owls".into() }).unwrap();
        assert_eq!(t.get(4).unwrap().what, What::Text("two owls".into()));
        let root = |id| Branch { id, what: What::Shadow, inside: None, sheets: vec![], kids: vec![text(id + 1, "inside")] };
        t.apply(Change::Inside { host: 5, root: Some(root(20)) }).unwrap();
        t.apply(Change::Inside { host: 5, root: Some(root(30)) }).unwrap();
        assert_eq!((t.get(5).unwrap().inside, t.get(21).is_none(), t.get(31).is_some()), (Some(30), true, true));
        t.apply(Change::Sheet { id: "s".into(), css: "a{}".into() }).unwrap();
        t.apply(Change::Uses { id: 30, sheets: vec!["s".into()] }).unwrap();
        let mut late = Tree::default();
        t.told().into_iter().for_each(|c| late.apply(c).unwrap());
        assert_eq!(late, t, "somebody who comes later gets all of it");
        t.apply(Change::Out(5)).unwrap();
        assert!(t.get(31).is_none(), "a shadow goes with the one it's in");
    }

    #[test]
    fn a_sheet_is_told_once_and_then_only_what_is_new_in_it() {
        let mut t = tree();
        t.apply(Change::Sheet { id: "s".into(), css: "a{}b{}".into() }).unwrap();
        t.apply(Change::Uses { id: 2, sheets: vec!["s".into()] }).unwrap();
        for new in ["a{}x{}b{}", "a{}x{}b{}", "é{}x{}bb{}", "è{}x{}bb{}", "", "aa", "aaa", "a"] {
            let (start, end, css) = edit(&t.sheets["s"], new);
            t.apply(Change::SheetEdit { id: "s".into(), start, end, css: css.into() }).unwrap();
            assert_eq!(t.sheets["s"], new);
        }
        assert_eq!(edit("a{}b{}", "a{}x{}b{}"), (3, 3, "x{}"));
        let wrong = |t: &mut Tree, start, end| t.apply(Change::SheetEdit { id: "s".into(), start, end, css: String::new() });
        assert_eq!((wrong(&mut t, 2, 0), wrong(&mut t, 1, 1), wrong(&mut t, 0, 9)), (Err(Lost(0)), Err(Lost(0)), Err(Lost(0))));
        t.apply(Change::SheetOut("s".into())).unwrap();
        assert!(t.sheets.is_empty());
    }

    #[test]
    fn a_change_for_something_unknown_is_told() {
        let mut t = tree();
        assert_eq!(t.apply(Change::Out(99)), Err(Lost(99)));
        assert_eq!(t.apply(Change::In { parent: 2, after: Some(98), branch: text(12, "") }), Err(Lost(98)));
        assert_eq!(t.apply(Change::Text { id: 3, text: String::new() }), Err(Lost(3)));
        assert_eq!(t, tree(), "and changes nothing");
    }

    #[test]
    fn a_page_can_be_as_deep_as_it_likes() {
        let mut t = Tree::default();
        t.apply(Change::Whole(el(1, "div", vec![]))).unwrap();
        (2..200_000).for_each(|id| t.apply(Change::In { parent: id - 1, after: None, branch: el(id, "div", vec![]) }).unwrap());
        let mut late = Tree::default();
        t.told().into_iter().for_each(|c| late.apply(c).unwrap());
        assert!(late == t);
        t.apply(Change::Out(2)).unwrap();
        assert_eq!(t.len(), 1);
    }
}
