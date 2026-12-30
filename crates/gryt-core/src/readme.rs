use crate::lang::{Msg, msg, tr};
use std::collections::BTreeMap;

use serde::Deserialize;

pub type Switches = BTreeMap<String, bool>;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Banner {
    #[serde(default)]
    pub scene: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default, deserialize_with = "crate::links::palette")]
    pub palette: Vec<crate::links::PalettePoint>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub nested: bool,
    pub own: Switches,
    pub banner: Option<Banner>,
    pub gate: bool,
    pub changed_by: Option<String>,
    pub changed_at: Option<String>,
    // Some(true): somebody left unpublished changes. None: the server can't edit together.
    pub draft: Option<bool>,
}

impl Page {
    pub fn is_rules(&self) -> bool {
        self.kind == "rules"
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Book {
    pub defaults: Switches,
    pub banner: Option<Banner>,
    pub pages: Vec<Page>,
}

// The rules somebody has to agree to before they can write or talk.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Gate {
    pub channel_id: String,
    pub page_id: String,
}

pub const PAGE_SWITCHES: [(&str, Msg); 4] = [("pic", msg("Banner")), ("toc", msg("Contents")), ("next", msg("Next and previous")), ("by", msg("Who changed it last"))];

// What every page follows unless it chose for itself.
pub fn channel_switches() -> impl Iterator<Item = (&'static str, &'static str)> {
    [("front", tr("Front page")), ("cover", tr("Banner on the front page"))].into_iter().chain(PAGE_SWITCHES.map(|(k, l)| (k, if k == "pic" { tr("Banner on pages") } else { tr(l) })))
}

impl Book {
    // The page's own choice, else the channel's, else ours: everything but a banner on each page.
    pub fn on(&self, page: Option<&Page>, key: &str) -> bool {
        page.and_then(|p| p.own.get(key)).or(self.defaults.get(key)).copied().unwrap_or(key != "pic")
    }

    // One page needs no front page to choose from.
    pub fn has_front(&self) -> bool {
        self.pages.len() > 1 && self.on(None, "front")
    }

    // None is the front page.
    pub fn shown(&self, picked: Option<&str>) -> Option<usize> {
        picked.and_then(|id| self.pages.iter().position(|p| p.id == id)).or((!self.has_front() && !self.pages.is_empty()).then_some(0))
    }

    // The page before, and the one after. The last page leads back to the start. None inside either is the front page.
    pub fn turn(&self, at: usize) -> (Option<Option<usize>>, Option<usize>) {
        let front = self.has_front();
        let before = if at > 0 { Some(Some(at - 1)) } else { front.then_some(None) };
        (before, if at + 1 < self.pages.len() { Some(at + 1) } else { (!front).then_some(0) })
    }

    pub fn banner_of<'a>(&'a self, page: Option<&'a Page>) -> Option<&'a Banner> {
        page.and_then(|p| p.banner.as_ref()).or(self.banner.as_ref())
    }

    // The pages in the order they get when one moves a step. The first page is never nested.
    pub fn moved(&self, page_id: &str, up: bool) -> Option<Vec<(String, bool)>> {
        let at = self.pages.iter().position(|p| p.id == page_id)?;
        let to = if up { at.checked_sub(1)? } else { (at + 1 < self.pages.len()).then_some(at + 1)? };
        let mut order: Vec<(String, bool)> = self.pages.iter().map(|p| (p.id.clone(), p.nested)).collect();
        order.swap(at, to);
        order[0].1 = false;
        Some(order)
    }

    // Every page as it looks now, on every page. For undo, each page's own choices before.
    pub fn apply_to_all(&self, page: &Page) -> (BTreeMap<String, Switches>, BTreeMap<String, Switches>) {
        let now: Switches = PAGE_SWITCHES.iter().map(|(k, _)| (k.to_string(), self.on(Some(page), k))).collect();
        (self.pages.iter().map(|p| (p.id.clone(), now.clone())).collect(), self.pages.iter().map(|p| (p.id.clone(), p.own.clone())).collect())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    // Each rule and what it says about itself.
    Rules(Vec<(String, String)>),
    Link(String),
    File(String),
}

fn file_line(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix('!').unwrap_or(line.trim()).strip_prefix('[')?;
    let id = rest.split_once("](file:")?.1.strip_suffix(')')?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| id.to_string())
}

pub fn file_mark(name: &str, id: &str) -> String {
    let name: String = name.chars().filter(|c| !matches!(c, '[' | ']' | '\n')).collect();
    format!("[{name}](file:{id})")
}

fn numbered(line: &str) -> Option<&str> {
    let (n, rest) = line.split_once(". ")?;
    (!n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())).then(|| rest.trim())
}

// A link, a file or a list of rules on lines of their own is drawn as one. The rest is text as chat writes it.
pub fn parts(text: &str, rules: bool) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    let mut plain = String::new();
    let mut fenced = false;
    let flush = |plain: &mut String, out: &mut Vec<Part>| {
        if !plain.trim().is_empty() {
            out.push(Part::Text(plain.trim_matches('\n').to_string()));
        }
        plain.clear();
    };
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let word = line.trim();
        if word.starts_with("```") {
            fenced = !fenced;
        }
        let alone = !fenced && !word.starts_with("```");
        if alone && (word.starts_with("https://") || word.starts_with("http://")) && !word.contains(char::is_whitespace) {
            flush(&mut plain, &mut out);
            out.push(Part::Link(word.to_string()));
        } else if let Some(id) = alone.then(|| file_line(line)).flatten() {
            flush(&mut plain, &mut out);
            out.push(Part::File(id));
        } else if let Some(title) = (alone && rules).then(|| numbered(line)).flatten() {
            let mut about: Vec<&str> = Vec::new();
            while let Some(next) = lines.peek().filter(|l| !l.trim().is_empty() && numbered(l).is_none() && l.starts_with(char::is_whitespace)) {
                about.push(next.trim());
                lines.next();
            }
            let rule = (title.to_string(), about.join(" "));
            let blank = plain.trim().is_empty();
            match out.last_mut() {
                Some(Part::Rules(list)) if blank => list.push(rule),
                _ => {
                    flush(&mut plain, &mut out);
                    out.push(Part::Rules(vec![rule]));
                }
            }
            plain.clear();
        } else {
            plain.push_str(line);
            plain.push('\n');
        }
    }
    flush(&mut plain, &mut out);
    out
}

// A page on the top level takes its sub-pages with it when dragged, as a folder does its channels.
pub fn carried(order: &[(String, bool)], from: usize) -> usize {
    if order.get(from).is_none_or(|p| p.1) {
        return 1;
    }
    1 + order[from + 1..].iter().take_while(|p| p.1).count()
}

// Pulled sideways past the same threshold as a channel into a folder, a page goes under the one above or back out.
pub fn lands_nested(order: &[(String, bool)], from: usize, over: usize, side: f32) -> bool {
    let span = carried(order, from);
    let at = if over > from { over + 1 - span } else { over };
    if span > 1 || at == 0 {
        return false;
    }
    if side >= crate::sidebar::NEST_THRESHOLD_PX {
        true
    } else if side <= -crate::sidebar::NEST_THRESHOLD_PX {
        false
    } else {
        let mut rest = order.to_vec();
        rest.remove(from);
        // Dropped among another page's sub-pages, it becomes one of them.
        order[from].1 || rest.get(at).is_some_and(|p| p.1)
    }
}

pub fn drop_page(order: &[(String, bool)], from: usize, over: usize, side: f32) -> Vec<(String, bool)> {
    let (span, nested) = (carried(order, from), lands_nested(order, from, over, side));
    let mut rest = order.to_vec();
    let mut moved: Vec<(String, bool)> = rest.drain(from..from + span).collect();
    moved[0].1 = nested;
    let at = if over > from { over + 1 - span } else { over };
    rest.splice(at..at, moved);
    if let Some(first) = rest.first_mut() {
        first.1 = false;
    }
    rest
}

// A rules page as the editor holds it: the text around the rules, and each rule as (title, description).
pub fn split_rules(text: &str) -> (String, Vec<(String, String)>) {
    let (mut rest, mut rules, mut fenced) = (Vec::new(), Vec::new(), false);
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let word = line.trim();
        if word.starts_with("```") {
            fenced = !fenced;
        }
        match (!fenced && !word.starts_with("```")).then(|| numbered(line)).flatten() {
            Some(title) => {
                let mut about: Vec<&str> = Vec::new();
                while let Some(next) = lines.peek().filter(|l| !l.trim().is_empty() && numbered(l).is_none() && l.starts_with(char::is_whitespace)) {
                    about.push(next.trim());
                    lines.next();
                }
                rules.push((title.to_string(), about.join(" ")));
            }
            None => rest.push(line),
        }
    }
    (rest.join("\n").trim().to_string(), rules)
}

pub fn join_rules(intro: &str, rules: &[(String, String)]) -> String {
    let list: Vec<String> = rules
        .iter()
        .filter(|(title, _)| !title.trim().is_empty())
        .enumerate()
        .map(|(i, (title, about))| {
            let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
            if about.is_empty() { format!("{}. {}", i + 1, title.trim()) } else { format!("{}. {}\n   {about}", i + 1, title.trim()) }
        })
        .collect();
    [intro.trim().to_string(), list.join("\n")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
}

// The first words of a page, under its name on the front page. A page of tables goes by its headings.
pub fn summary(text: &str) -> String {
    let mut fenced = false;
    let mut heads: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with("```") {
            fenced = !fenced;
        } else if fenced || line.is_empty() || line.starts_with(['|', '>']) || line.starts_with("http") || file_line(line).is_some() {
            continue;
        } else if line.starts_with('#') {
            heads.push(line.trim_start_matches('#').trim());
        } else {
            return numbered(line).unwrap_or(line.trim_start_matches("- ")).to_string();
        }
    }
    heads.join(", ")
}

pub fn files_in(text: &str) -> Vec<String> {
    parts(text, false).into_iter().filter_map(|p| if let Part::File(id) = p { Some(id) } else { None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(n: usize) -> Book {
        Book { pages: (0..n).map(|i| Page { id: format!("p{i}"), ..Default::default() }).collect(), ..Default::default() }
    }

    #[test]
    fn a_page_goes_by_its_own_switch_then_the_channels() {
        let mut b = book(2);
        assert!(b.on(Some(&b.pages[0]), "toc") && !b.on(Some(&b.pages[0]), "pic"));
        b.defaults.insert("toc".into(), false);
        assert!(!b.on(Some(&b.pages[0]), "toc"));
        b.pages[1].own.insert("toc".into(), true);
        assert!(b.on(Some(&b.pages[1]), "toc"));
        let (after, before) = b.apply_to_all(&b.pages[1]);
        assert_eq!((after["p0"]["toc"], after["p0"]["pic"], before["p0"].len()), (true, false, 0));
    }

    #[test]
    fn the_last_page_leads_back_to_the_start() {
        let mut b = book(3);
        assert_eq!((b.shown(None), b.shown(Some("p1")), b.shown(Some("gone"))), (None, Some(1), None));
        assert_eq!((b.turn(0), b.turn(1), b.turn(2)), ((Some(None), Some(1)), (Some(Some(0)), Some(2)), (Some(Some(1)), None)));
        b.defaults.insert("front".into(), false);
        assert_eq!((b.shown(None), b.turn(0), b.turn(2)), (Some(0), (None, Some(1)), (Some(Some(1)), Some(0))));
        assert_eq!((book(1).shown(None), book(0).shown(None)), (Some(0), None));
    }

    #[test]
    fn a_dragged_page_takes_its_sub_pages_and_can_nest() {
        let order: Vec<(String, bool)> = [("a", false), ("a1", true), ("b", false), ("c", false)].map(|(id, n)| (id.to_string(), n)).to_vec();
        let ids = |o: &[(String, bool)]| o.iter().map(|(id, n)| format!("{id}{}", if *n { "^" } else { "" })).collect::<Vec<_>>().join(" ");
        assert_eq!(ids(&drop_page(&order, 0, 2, 0.0)), "b a a1^ c");
        assert_eq!(ids(&drop_page(&order, 3, 1, 0.0)), "a c^ a1^ b");
        assert_eq!(ids(&drop_page(&order, 3, 3, 30.0)), "a a1^ b c^");
        assert_eq!(ids(&drop_page(&order, 1, 1, -30.0)), "a a1 b c");
        assert_eq!(ids(&drop_page(&order, 1, 0, 30.0)), "a1 a b c");
        assert!(!lands_nested(&order, 0, 2, 30.0));
    }

    #[test]
    fn rules_come_apart_and_back_together() {
        let text = "Read these first.\n\n1. Be nice\n   In voice too.\n2. No spam";
        let (intro, rules) = split_rules(text);
        assert_eq!(intro, "Read these first.");
        assert_eq!(rules, [("Be nice".into(), "In voice too.".into()), ("No spam".into(), "".into())]);
        assert_eq!(join_rules(&intro, &rules), text);
        assert_eq!(parts(&join_rules(&intro, &rules), true)[1], Part::Rules(rules));
    }

    #[test]
    fn empty_rules_are_dropped_and_the_rest_renumbered() {
        let rules = [("".into(), "x".into()), ("Be nice".into(), "Two\nlines".into())];
        assert_eq!(join_rules("", &rules), "1. Be nice\n   Two lines");
    }

    #[test]
    fn links_files_and_rules_stand_on_their_own() {
        let text = "Hello\n\nhttps://a.b/c\nmore https://a.b/c here\n[x.png](file:ab-1)\n```\nhttps://a.b\n```";
        assert_eq!(parts(text, false), [
            Part::Text("Hello".into()), Part::Link("https://a.b/c".into()), Part::Text("more https://a.b/c here".into()), Part::File("ab-1".into()), Part::Text("```\nhttps://a.b\n```".into()),
        ]);
        let rules = "1. Be nice\n   In voice too.\n   Always.\n\n2. No spam\nThanks";
        assert_eq!(parts(rules, true), [Part::Rules(vec![("Be nice".into(), "In voice too. Always.".into()), ("No spam".into(), "".into())]), Part::Text("Thanks".into())]);
        assert_eq!(files_in(&file_mark("a]b.png", "f-1")), ["f-1"]);
        assert_eq!(file_line("[x](file:../a)"), None);
    }

    #[test]
    fn a_summary_is_the_first_plain_line() {
        assert_eq!(summary("## Mouse\n\nhttps://a.b\n1. **Be** nice\n   ok"), "**Be** nice");
        assert_eq!(summary("## Mouse\n| a | b |\n## My config\n```\nfps 0\n```"), "Mouse, My config");
        assert_eq!(summary("| a | b |"), "");
    }
}
