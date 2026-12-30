use crate::trf;
use crate::lang::{Msg, msg};
use std::sync::OnceLock;

use crate::card_pattern::Mark;

static DATA: &str = include_str!("../data/phosphor_regular.txt");
static FILL: &str = include_str!("../data/phosphor_fill.txt");

pub const DEFAULT_ICON: &str = "star";
pub const SHOWN: usize = 48;

pub const TITLE: Msg = msg("Pattern icon");
pub const TEXT: Msg = msg("Search every Phosphor icon.");
pub const PLACEHOLDER: Msg = msg("Search icons, like star or coffee");

pub fn choose(name: Option<&str>) -> String {
    trf!("Choose icon \u{b7} {icon}", icon = name.unwrap_or(DEFAULT_ICON))
}

pub fn footer(shown: usize) -> String {
    trf!("{total} icons from Phosphor. Showing {shown}; search to find the rest.", total = all().len(), shown)
}

fn all() -> &'static [(&'static str, &'static str)] {
    static ALL: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    ALL.get_or_init(|| DATA.lines().filter_map(|l| l.split_once('\t')).collect())
}

fn body(name: &str) -> Option<&'static str> {
    let list = all();
    list.binary_search_by(|(n, _)| n.cmp(&name)).ok().map(|i| list[i].1)
}

fn filled() -> &'static [(&'static str, &'static str)] {
    static ALL: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    ALL.get_or_init(|| FILL.lines().filter_map(|l| l.split_once('\t')).collect())
}

fn fill_at(name: &str) -> Option<&'static (&'static str, &'static str)> {
    let list = filled();
    list.binary_search_by(|(n, _)| n.cmp(&name)).ok().map(|i| &list[i])
}

pub fn known(name: &str) -> Option<&'static str> {
    fill_at(name).map(|(n, _)| *n)
}

pub fn fill_svg(name: &str) -> Option<String> {
    Some(format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 256 256' fill='#000'>{}</svg>", fill_at(name)?.1))
}

// Only the path data, for an app that draws its own shapes.
pub fn path(name: &str) -> Option<String> {
    Some(fill_at(name)?.1.split(" d=\"").skip(1).filter_map(|p| p.split('"').next()).collect::<Vec<_>>().join(" ")).filter(|d| !d.is_empty())
}

fn in_order(query: &str, name: &str) -> bool {
    let mut rest = name.chars();
    query.chars().filter(|c| *c != '-').all(|q| rest.any(|c| c == q))
}

// Best first: the name itself, its start, a word's start, any part, a typo, then the letters in order.
pub fn search(query: &str, limit: usize) -> Vec<&'static str> {
    let q = query.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    let rank = |n: &str| match n {
        _ if n == q => Some(0),
        _ if n.starts_with(&q) => Some(1),
        _ if n.contains(&format!("-{q}")) => Some(2),
        _ if n.contains(&q) => Some(3),
        _ if q.split('-').all(|w| n.contains(w) || crate::user_settings::fuzzy(w, n)) => Some(4),
        _ if in_order(&q, n) => Some(5),
        _ => None,
    };
    let mut found: Vec<(u8, usize, &'static str)> = filled().iter().filter_map(|(n, _)| Some((rank(n)?, if q.is_empty() { 0 } else { n.len() }, *n))).collect();
    found.sort_unstable();
    found.into_iter().take(limit).map(|(_, _, n)| n).collect()
}

pub fn mark(name: &str) -> Option<Mark> {
    Some(Mark { view_box: "0 0 256 256".into(), body: body(name)?.into(), clip: None, mono: true, tint: true })
}

pub fn svg(name: &str, size: u32, fill: &str) -> Option<String> {
    Some(format!("<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 256 256' fill='{fill}'>{}</svg>", body(name)?))
}

pub fn matches(query: &str, current: &str) -> Vec<&'static str> {
    let q = query.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    let current = all().iter().find(|(n, _)| *n == current).map(|(n, _)| *n);
    current
        .into_iter()
        .chain(all().iter().map(|(n, _)| *n).filter(|n| n.contains(&q) && Some(*n) != current))
        .take(SHOWN)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_reads() {
        assert!(all().len() > 1500);
        assert!(all().windows(2).all(|w| w[0].0 < w[1].0), "sorted, for the lookup");
        let star = mark(DEFAULT_ICON).expect("star");
        assert!(star.body.starts_with("<path d=\"M"));
        assert!(star.mono && star.tint);
        assert!(mark("not-an-icon").is_none());
    }

    #[test]
    fn the_current_icon_comes_first() {
        let found = matches("coffee", "star");
        assert_eq!(found[0], "star");
        assert!(found.contains(&"coffee"));
        assert!(found[1..].iter().all(|n| n.contains("coffee")));
        assert_eq!(matches("", "star").len(), SHOWN);
        assert_eq!(matches("flying saucer", "star"), ["star", "flying-saucer"]);
        assert_eq!(matches("coffee", "gone")[0], "coffee");
    }

    #[test]
    fn a_search_finds_names_parts_and_typos() {
        assert_eq!(search("robot", 5)[0], "robot");
        assert_eq!(search("game con", 5)[0], "game-controller");
        assert!(search("contrller", 5).contains(&"game-controller"), "{:?}", search("contrller", 5));
        assert!(search("mgphn", 5).contains(&"megaphone"));
        assert!(search("zzzzqq", 5).is_empty());
        assert_eq!(search("", 7).len(), 7);
    }

    #[test]
    fn every_icon_has_a_filled_one() {
        assert_eq!(filled().len(), all().len());
        assert!(filled().windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(known("robot"), Some("robot"));
        assert!(known("../robot").is_none() && fill_svg("robot").unwrap().contains("<path"));
    }

    #[test]
    fn the_wording() {
        assert_eq!(choose(None), "Choose icon \u{b7} star");
        assert!(footer(48).ends_with("icons from Phosphor. Showing 48; search to find the rest."));
    }
}
