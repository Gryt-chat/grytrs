use gryt_core::page_tree::Space;
use style::computed_values::list_style_position::T as Side;
use style::properties::ComputedValues;
use style::servo_arc::Arc;

use crate::boxes::{Boxes, What};
use crate::lines::{Words, span};
use crate::page::At;

// How far a dot and a number stand from the words, as a part of their size.
const GAPS: [f32; 2] = [0.6, 0.3];

// The same as a, b, c, and then aa.
fn letters(mut n: i32, first: u8) -> String {
    let mut out = vec![];
    while n > 0 {
        out.insert(0, first + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    String::from_utf8(out).unwrap_or_default()
}

fn roman(mut n: i32) -> String {
    const ALL: [(i32, &str); 13] = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut out = String::new();
    for (worth, sign) in ALL {
        while n >= worth {
            out += sign;
            n -= worth;
        }
    }
    out
}

// shortcut: a picture as the dot is drawn as a dot, and any other way to count as plain numbers.
pub(crate) fn counted(kind: &str, n: i32) -> Option<String> {
    Some(match kind {
        "none" => return None,
        "disc" => "\u{2022}".into(),
        "circle" => "\u{25e6}".into(),
        "square" => "\u{25aa}".into(),
        "disclosure-closed" => "\u{25b8}".into(),
        "disclosure-open" => "\u{25be}".into(),
        "lower-alpha" | "lower-latin" if n > 0 => letters(n, b'a'),
        "upper-alpha" | "upper-latin" if n > 0 => letters(n, b'A'),
        "lower-roman" if (1..4000).contains(&n) => roman(n),
        "upper-roman" if (1..4000).contains(&n) => roman(n).to_uppercase(),
        "decimal-leading-zero" => format!("{n:02}"),
        k if k.starts_with(['"', '\'']) => k[1..].trim_end_matches(['"', '\'']).into(),
        _ => n.to_string(),
    })
}

fn written(kind: &str, n: i32) -> Option<String> {
    let t = counted(kind, n)?;
    Some(if t.ends_with(|c: char| c.is_ascii_alphanumeric()) { t + "." } else { t })
}

impl Boxes<'_> {
    // Which one it is in its list, as the site counts them.
    fn number(&self, at: At) -> i32 {
        let page = &self.looks.page;
        let said = |at: At, name: &str| page.element(at)?.attr(name)?.trim().parse::<i32>().ok();
        let Some(list) = page.nodes[at as usize].parent else { return 1 };
        let items: Vec<At> = page.kids(list).filter(|k| page.element(*k).is_some_and(|e| e.what == Space::Html && e.is("li"))).collect();
        let back = page.element(list).is_some_and(|e| e.attr("reversed").is_some());
        let mut n = said(list, "start").unwrap_or(if back { items.len() as i32 } else { 1 });
        for k in items {
            n = said(k, "value").unwrap_or(n);
            if k == at {
                break;
            }
            n = n.saturating_add(if back { -1 } else { 1 });
        }
        n
    }

    // What stands in front of this one. None when it isn't in a list, or its list shows nothing there.
    pub(crate) fn marker(&self, at: At, look: &Arc<ComputedValues>, side: Side) -> Option<String> {
        let list = look.get_list();
        if !look.get_box().display.is_list_item() || list.list_style_position != side {
            return None;
        }
        written(&style_traits::ToCss::to_css_string(&list.list_style_type), self.number(at))
    }

    // Left of the item, on its first line.
    pub(crate) fn mark(&mut self, i: usize) {
        let Some(at) = self.all[i].node else { return };
        let look = self.all[i].look.clone();
        let Some(text) = self.marker(at, &look, Side::Outside) else { return };
        let s = span(None, look.clone(), None, self.letters);
        let wide = self.letters.shape(s.font, &text).iter().map(|(_, w)| w).sum::<f32>();
        let l = &self.all[i].layout;
        let top = self.first_line(i).unwrap_or(l.border.top + l.padding.top + s.up - s.m.up);
        let gap = look.get_font().font_size.computed_size().px() * GAPS[usize::from(text.ends_with('.'))];
        self.all[i].marker = Some(Words { node: None, at: [l.border.left - gap - wide, top, wide, s.m.up + s.m.down], text, look });
    }

    fn first_line(&self, i: usize) -> Option<f32> {
        let b = &self.all[i];
        if let Some(w) = b.laid.as_ref().and_then(|l| l.words.first()) {
            return Some(w.at[1]);
        }
        let kids = b.kids.iter().map(|k| usize::from(*k)).filter(|k| !self.all[*k].style.position.is_out_of_flow());
        kids.filter(|k| !matches!(self.all[*k].what, What::Thing(_))).find_map(|k| Some(self.first_line(k)? + self.all[k].layout.location.y))
    }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_list::What;
    use gryt_core::page_tree::Branch;

    use super::*;
    use crate::boxes::tests::{el, words};
    use crate::draw::tests::drawn;

    fn said(css: &str, kids: Vec<Branch>) -> Vec<(String, [f32; 2])> {
        drawn(css, kids).iter().filter_map(|i| if let What::Text(t) = &i.what { Some((t.text.clone(), [i.at[0], i.at[1]])) } else { None }).collect()
    }

    #[test]
    fn a_list_has_its_dots_and_numbers_left_of_the_words() {
        let item = |id| el(id, "li", "", vec![words(id + 100, "owl")]);
        let all = said("ul,ol{margin:0}", vec![el(2, "ul", "", vec![item(3)]), el(4, "ol", "", vec![item(5), item(6)])]);
        // A letter is half as wide as it's tall here, and a dot stands six of ten away.
        assert_eq!(all[0], ("\u{2022}".into(), [40.0 - 6.0 - 5.0, 0.0]));
        assert_eq!(all.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["\u{2022}", "owl", "1.", "owl", "2.", "owl"]);
        assert!(all[1].1 == [40.0, 0.0] && all[4].1 == [40.0 - 3.0 - 10.0, 20.0], "{all:?}");
    }

    #[test]
    fn a_list_without_them_has_none_and_they_can_stand_among_the_words() {
        let list = || vec![el(2, "ul", "a", vec![el(3, "li", "", vec![words(4, "owl")])])];
        assert_eq!(said(".a{list-style:none}", list()).len(), 1);
        assert_eq!(said(".a{list-style:square inside;margin:0;padding:0}", list())[0].1, [0.0, 0.0]);
    }

    #[test]
    fn they_count_as_a_site_asks() {
        let all = [("lower-alpha", 28), ("upper-roman", 1994), ("decimal", 7), ("\"- \"", 1)].map(|(k, n)| written(k, n).unwrap());
        assert_eq!(all, ["ab.", "MCMXCIV.", "7.", "- "]);
    }
}
