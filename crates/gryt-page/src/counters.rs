use std::collections::HashMap;

use style::properties::ComputedValues;
use style::selector_parser::PseudoElement;
use style::values::generics::counters::{GenericContent, GenericContentItem as Item, GenericCounterPair as Pair};

use crate::looks::Looks;
use crate::markers::counted;
use crate::page::{At, Kind};

// What each ::before and ::after says that has a number in it. True for an ::after.
pub(crate) type Said = HashMap<(At, bool), String>;

fn counts(s: &ComputedValues) -> bool {
    let GenericContent::Items(items) = &s.get_counters().content else { return false };
    items.items[..items.alt_start].iter().any(|i| matches!(i, Item::Counter(..) | Item::Counters(..)))
}

// The words of a ::before or an ::after. `number` says what a counter is at, from the outermost one in.
pub(crate) fn text(s: &ComputedValues, number: &dyn Fn(&str) -> Vec<i32>) -> Option<String> {
    let GenericContent::Items(items) = &s.get_counters().content else { return None };
    Some(items.items[..items.alt_start].iter().map(|i| match i {
        Item::String(s) => s.to_string(),
        Item::OpenQuote => "“".into(),
        Item::CloseQuote => "”".into(),
        Item::Counter(name, kind) => counted(&style_traits::ToCss::to_css_string(kind), number(&name.0).last().copied().unwrap_or(0)).unwrap_or_default(),
        Item::Counters(name, between, kind) => {
            let all = number(&name.0);
            let all = if all.is_empty() { vec![0] } else { all };
            all.into_iter().filter_map(|n| counted(&style_traits::ToCss::to_css_string(kind), n)).collect::<Vec<_>>().join(between)
        }
        _ => String::new(),
    }).collect())
}

struct Walk<'a> {
    looks: &'a Looks,
    // Each counter's numbers, from the outermost in, with the element whose end is the end of it.
    now: HashMap<String, Vec<(At, i32)>>,
    said: Said,
}

impl Walk<'_> {
    fn apply(&mut self, s: &ComputedValues, home: At) {
        let c = s.get_counters();
        for Pair { name, value, .. } in c.counter_reset.iter() {
            let all = self.now.entry(name.0.to_string()).or_default();
            // Another one beside it takes over.
            if all.last().is_some_and(|l| l.0 == home) {
                all.pop();
            }
            all.push((home, *value));
        }
        let mut change = |name: &str, to: &dyn Fn(i32) -> i32| {
            let all = self.now.entry(name.to_string()).or_default();
            if all.is_empty() {
                all.push((home, 0));
            }
            if let Some(l) = all.last_mut() {
                l.1 = to(l.1);
            }
        };
        c.counter_increment.iter().for_each(|p| change(&p.name.0, &|n| n.saturating_add(p.value)));
        c.counter_set.iter().for_each(|p| change(&p.name.0, &|_| p.value));
    }

    fn pseudo(&mut self, at: At, after: bool) {
        let Some(s) = self.looks.pseudo(at, if after { PseudoElement::After } else { PseudoElement::Before }) else { return };
        if s.get_box().display.is_none() {
            return;
        }
        self.apply(&s, at);
        if counts(&s) && let Some(t) = text(&s, &|name| self.now.get(name).into_iter().flatten().map(|n| n.1).collect()) {
            self.said.insert((at, after), t);
        }
    }

    fn walk(&mut self, at: At, home: At) {
        let Some(s) = self.looks.look(at).filter(|s| !s.get_box().display.is_none()) else { return };
        self.apply(&s, home);
        self.pseudo(at, false);
        for k in self.looks.page.shows(at) {
            if matches!(self.looks.page.nodes[k as usize].kind, Kind::Element(_)) {
                self.walk(k, at);
            }
        }
        self.pseudo(at, true);
        // Those that began in here end here.
        self.now.values_mut().for_each(|all| all.retain(|n| n.0 != at));
    }
}

// Nothing when no style on the page asks for a number, which is most often.
pub(crate) fn all(looks: &Looks, root: At) -> Said {
    let asks = |at: At| [PseudoElement::Before, PseudoElement::After].into_iter().any(|p| looks.pseudo(at, p).is_some_and(|s| counts(&s)));
    if !(0..looks.page.nodes.len() as At).any(asks) {
        return Said::new();
    }
    let mut w = Walk { looks, now: HashMap::new(), said: Said::new() };
    w.walk(root, root);
    w.said
}

#[cfg(test)]
mod tests {
    use gryt_core::page_list::What;
    use gryt_core::page_tree::Branch;

    use crate::boxes::tests::{el, words};
    use crate::draw::tests::drawn;

    fn said(css: &str, kids: Vec<Branch>) -> Vec<String> {
        drawn(css, kids).iter().filter_map(|i| if let What::Text(t) = &i.what { Some(t.text.trim().to_string()) } else { None }).collect()
    }

    #[test]
    fn a_style_can_count_and_start_over() {
        let css = ".s{counter-reset:a} a{counter-increment:a} a::after{content:counter(a,lower-alpha)}";
        let link = |id| el(id, "a", "", vec![]);
        assert_eq!(said(css, vec![el(2, "p", "s", vec![link(3), link(4)]), el(5, "p", "s", vec![link(6)])]).concat(), "aba");
    }

    #[test]
    fn numbers_inside_numbers() {
        let css = "ol{counter-reset:n;list-style:none;margin:0} li{counter-increment:n} li::before{content:counters(n,'.') ' '}";
        let li = |id, kids| el(id, "li", "", kids);
        let all = said(css, vec![el(2, "ol", "", vec![li(3, vec![]), li(4, vec![el(5, "ol", "", vec![li(6, vec![]), li(7, vec![])])]), li(8, vec![words(9, "owl")])])]);
        assert_eq!(all.join("|"), "1|2|2.1|2.2|3|owl");
    }
}
