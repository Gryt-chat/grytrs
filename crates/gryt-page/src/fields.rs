use gryt_core::page_tree::Space;
use style::properties::ComputedValues;
use style::servo_arc::Arc;
use style::values::computed::Appearance;

use crate::boxes::Boxes;
use crate::lines::span;
use crate::page::{At, Element, Kind};

// How big a thing is by itself, and how wide it is for each bit it's tall, when it keeps that.
pub(crate) type Own = ([f32; 2], Option<f32>);

// The four numbers of a viewBox, as its width and height.
fn view_box(e: &Element) -> Option<[f32; 2]> {
    let n: Vec<f32> = e.attr("viewBox")?.split([' ', ',']).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
    n.get(2..4).map(|s| [s[0], s[1]]).filter(|s| s[0] > 0.0 && s[1] > 0.0)
}

impl Boxes<'_> {
    pub(crate) fn kind_of(e: &Element) -> String {
        e.attr("type").unwrap_or("text").to_ascii_lowercase()
    }

    // The words on a button, or the one that's chosen in a list.
    pub(crate) fn said(&self, at: At, e: &Element) -> String {
        let page = &self.looks.page;
        if e.is("input") {
            let plain = match &*Self::kind_of(e) { "submit" => "Submit", "reset" => "Reset", _ => "" };
            return e.attr("value").unwrap_or(plain).into();
        }
        let all: Vec<At> = page.all_in(at).filter(|k| page.element(*k).is_some_and(|e| e.is("option"))).collect();
        let chosen = e.attr(" chosen").and_then(|n| n.parse::<usize>().ok()).and_then(|n| all.get(n));
        let one = chosen.or_else(|| all.iter().find(|k| page.element(**k).is_some_and(|e| e.attr("selected").is_some()))).or(all.first());
        one.map_or_else(String::new, |k| self.words_in(*k))
    }

    fn words_in(&self, at: At) -> String {
        let page = &self.looks.page;
        page.all_in(at).filter_map(|t| if let Kind::Text(t) = &page.nodes[t as usize].kind { Some(t.trim()) } else { None }).collect()
    }

    // As Chromium has them. A picture's size comes with the picture.
    pub(crate) fn own_size(&mut self, at: At, look: &Arc<ComputedValues>) -> Own {
        let page = &self.looks.page;
        let Some(e) = page.element(at) else { return ([0.0; 2], None) };
        let known = self.natural.get(&page.nodes[at as usize].id).copied();
        let ratio = |s: [f32; 2]| Some(s[0] / s[1]).filter(|r| r.is_finite() && *r > 0.0);
        if e.what == Space::Svg {
            let view = view_box(e);
            return (view.map_or([300.0, 150.0], |v| [300.0, 300.0 * v[1] / v[0]]), view.and_then(ratio));
        }
        let em = look.get_font().font_size.computed_size().px();
        let side = |n: &str, other: f32| e.attr(n).and_then(|v| v.trim().parse::<f32>().ok()).filter(|n| *n > 0.0).unwrap_or(other);
        match &**e.name {
            "img" => return (known.unwrap_or_default(), known.and_then(ratio)),
            "video" | "canvas" => {
                let size = known.unwrap_or([300.0, 150.0]);
                return (size, ratio(size));
            }
            "iframe" | "object" => return ([300.0, 150.0], None),
            "audio" => return (if e.attr("controls").is_some() { [300.0, 54.0] } else { [0.0; 2] }, None),
            "progress" => return ([em * 10.0, em], None),
            "meter" => return ([em * 5.0, em], None),
            _ => {}
        }
        let kind = Self::kind_of(e);
        let (columns, rows) = if e.is("textarea") { (side("cols", 20.0), side("rows", 2.0)) } else { (side("size", 20.0), 1.0) };
        let words = self.said(at, e);
        let ours = look.get_box().appearance != Appearance::None;
        let s = span(None, look.clone(), None, self.letters);
        let tall = s.up + s.down;
        let mut wide = |t: &str| self.letters.shape(s.font, t).iter().map(|(_, w)| w).sum::<f32>();
        let size = match (&**e.name, &*kind) {
            // Room for the scrollbar that it may get.
            ("textarea", _) => [columns * wide("0").round() + 15.0, rows * tall],
            ("select", _) if ours => [wide(&words).ceil() + 20.0, tall + 2.0],
            ("select", _) => [wide(&words).ceil(), tall],
            ("input", "checkbox" | "radio") => [13.0, 13.0],
            ("input", "range") => [129.0, 16.0],
            ("input", "color") => [44.0, 23.0],
            ("input", "submit" | "reset" | "button") => [wide(&words), tall],
            ("input", "image") => known.unwrap_or_default(),
            // shortcut: about as wide as in Chromium, until these are drawn by us.
            ("input", "file") => [em * 18.0, tall + 6.0],
            ("input", "date" | "datetime-local" | "month" | "week" | "time") => [em * 9.0, tall + 2.0],
            ("input", _) => [columns * wide("0").round(), tall],
            _ => [0.0; 2],
        };
        (size, None)
    }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_tree::{Branch, Space};

    use crate::boxes::tests::{el, places, with, words};

    fn field(id: i64, tag: &str, attrs: &[(&str, &str)], kids: Vec<Branch>) -> Branch {
        with(id as _, Space::Html, tag, attrs, kids)
    }

    // Letters are half as wide as they're tall here, and lines as tall as the font.
    const CSS: &str = "input,select,textarea{font:20px/1 x;padding:0;border:0;margin:0;vertical-align:top}";

    #[test]
    fn fields_are_as_big_as_what_goes_in_them() {
        let at = places(CSS, vec![
            field(2, "input", &[("size", "4")], vec![]),
            field(3, "textarea", &[("rows", "3"), ("cols", "5")], vec![]),
            field(4, "input", &[("type", "SUBMIT"), ("value", "owl")], vec![]),
            field(5, "input", &[("type", "checkbox")], vec![]),
            field(6, "select", &[], vec![field(7, "option", &[], vec![words(8, "a")]), field(9, "option", &[("selected", "")], vec![words(10, "owls")])]),
        ]);
        let size = |id| [at(id)[2], at(id)[3]];
        assert_eq!([size(2), size(3), size(4), size(5), size(6)], [[40.0, 20.0], [65.0, 60.0], [30.0, 20.0], [13.0, 13.0], [60.0, 22.0]]);
    }

    #[test]
    fn a_drawing_fills_its_line_unless_it_has_a_size() {
        let svg = |id, attrs: &[(&str, &str)]| el(id + 100, "div", "", vec![with(id, Space::Svg, "svg", attrs, vec![])]);
        let at = places("svg{display:block}", vec![svg(2, &[("viewBox", "0 0 24 12")]), svg(3, &[("viewBox", "0,0,24,12"), ("width", "20")]), svg(4, &[("width", "20")]), svg(5, &[("viewBox", "0 0 24 12"), ("height", "20")])]);
        let size = |id| [at(id)[2], at(id)[3]];
        assert_eq!([size(2), size(3), size(4), size(5)], [[200.0, 100.0], [20.0, 10.0], [20.0, 150.0], [40.0, 20.0]]);
    }
}
