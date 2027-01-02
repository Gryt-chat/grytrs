use std::ops::Range;

use crate::page_list::{Item, What};

const MOST: usize = 2000;

// One place where the words are: which things on the page have them, and which part of each.
pub type Hit = Vec<(usize, Range<usize>)>;

// Every place on a page with these words, top to bottom as they're read. Capitals don't matter.
pub fn find(items: &[Item], what: &str) -> Vec<Hit> {
    let want: Vec<char> = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().flat_map(char::to_lowercase).collect();
    if want.is_empty() {
        return vec![];
    }
    // All the words after each other, and where every letter came from.
    let mut all: Vec<(char, Option<(usize, usize, usize)>)> = vec![];
    let mut last: Option<[f32; 4]> = None;
    for (i, item) in items.iter().enumerate() {
        let What::Text(t) = &item.what else { continue };
        if let Some([x, y, w, h]) = last {
            let same = item.at[1] < y + h && y < item.at[1] + item.at[3];
            let apart = item.at[0] - (x + w);
            // Words in bold are things of their own. Something further off isn't the same sentence.
            if !same || !(-1.0..=1.0).contains(&apart) {
                all.push((if same && apart.abs() > h * 1.5 { '\n' } else { ' ' }, None));
            }
        }
        last = Some(item.at);
        for (at, c) in t.text.char_indices() {
            all.extend(c.to_lowercase().map(|l| (if l.is_whitespace() { ' ' } else { l }, Some((i, at, at + c.len_utf8())))));
        }
    }
    all.dedup_by(|b, a| a.0 == ' ' && b.0 == ' ');
    let (mut out, mut at) = (vec![], 0);
    while at + want.len() <= all.len() && out.len() < MOST {
        if !all[at..at + want.len()].iter().zip(&want).all(|(a, w)| a.0 == *w) {
            at += 1;
            continue;
        }
        let mut hit: Hit = vec![];
        for (_, from) in &all[at..at + want.len()] {
            let Some((i, a, b)) = from else { continue };
            match hit.last_mut().filter(|(j, _)| j == i) {
                Some((_, r)) => r.end = *b,
                None => hit.push((*i, *a..*b)),
            }
        }
        out.push(hit);
        at += want.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_list::Text;

    fn words(all: &[(&str, f32, f32, f32)]) -> Vec<Item> {
        all.iter().map(|(t, x, y, w)| Item { at: [*x, *y, *w, 16.0], clip: [0.0; 4], fade: 1.0, fixed: false, sticky: None, turn: None, inner: None, thing: None, what: What::Text(Text { text: t.to_string(), family: String::new(), size: 16.0, weight: 400, italic: false, color: 0, under: None, cut: false, loose: false }) }).collect()
    }

    #[test]
    fn words_are_found_across_bold_ones_and_lines() {
        let page = words(&[("Owls are ", 0.0, 0.0, 60.0), ("birds", 60.0, 0.0, 40.0), (" of", 100.0, 0.0, 20.0), ("the night. OWLS", 0.0, 20.0, 90.0), ("Menu", 600.0, 20.0, 40.0)]);
        assert_eq!(find(&page, "owls"), [vec![(0, 0..4)], vec![(3, 11..15)]]);
        assert_eq!(find(&page, "are  birds of the"), [vec![(0, 5..9), (1, 0..5), (2, 0..3), (3, 0..3)]]);
        assert!(find(&page, "owls menu").is_empty(), "that's another part of the page");
        assert!(find(&page, "  ").is_empty() && find(&[], "x").is_empty() && find(&page, "owlsare").is_empty());
    }

    #[test]
    fn letters_longer_than_one_byte_keep_their_place() {
        let page = words(&[("Bl\u{e5}b\u{e6}r og \u{130}s", 0.0, 0.0, 90.0)]);
        assert_eq!(find(&page, "BL\u{c5}B\u{c6}R"), [vec![(0, 0..8)]]);
        assert_eq!(find(&page, "og").len(), 1);
    }
}
