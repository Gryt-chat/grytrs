//! `phosphorIcons.ts` and `cardIconPicker.tsx`: every Phosphor icon's regular weight, for the
//! card's icon pattern. `scripts/card-icons.mjs` writes the data from the same defs Gryt reads.

use std::sync::OnceLock;

use crate::card_pattern::Mark;

static DATA: &str = include_str!("../data/phosphor_regular.txt");

/// The icon a card with the icon pattern and no pick of its own strews.
pub const DEFAULT_ICON: &str = "star";
/// How many matches the chooser draws at once.
pub const SHOWN: usize = 48;

pub const TITLE: &str = "Pattern icon";
pub const TEXT: &str = "Search every Phosphor icon.";
pub const PLACEHOLDER: &str = "Search icons, like star or coffee";

pub fn choose(name: Option<&str>) -> String {
    format!("Choose icon \u{b7} {}", name.unwrap_or(DEFAULT_ICON))
}

pub fn footer(shown: usize) -> String {
    format!("{} icons from Phosphor. Showing {shown}; search to find the rest.", all().len())
}

fn all() -> &'static [(&'static str, &'static str)] {
    static ALL: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    ALL.get_or_init(|| DATA.lines().filter_map(|l| l.split_once('\t')).collect())
}

fn body(name: &str) -> Option<&'static str> {
    let list = all();
    list.binary_search_by(|(n, _)| n.cmp(&name)).ok().map(|i| list[i].1)
}

/// `loadIconMark`: the icon at 256 units, drawn in the pattern's ink. None for a name this
/// build lacks.
pub fn mark(name: &str) -> Option<Mark> {
    Some(Mark { view_box: "0 0 256 256".into(), body: body(name)?.into(), clip: None, mono: true, tint: true })
}

/// The icon as a standalone SVG in one colour, for the chooser's cells.
pub fn svg(name: &str, size: u32, fill: &str) -> Option<String> {
    Some(format!("<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 256 256' fill='{fill}'>{}</svg>", body(name)?))
}

/// What the chooser shows: the current icon first, then the names holding the query, with
/// spaces read as the hyphens the names use.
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
    fn the_wording() {
        assert_eq!(choose(None), "Choose icon \u{b7} star");
        assert!(footer(48).ends_with("icons from Phosphor. Showing 48; search to find the rest."));
    }
}
