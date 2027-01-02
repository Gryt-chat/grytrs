use gryt_core::page_list::{Fit, Rect, What, cross};
use gryt_core::page_tree::Space;
use style::computed_values::object_fit::T as O;
use style::computed_values::visibility::T::Visible;
use style::properties::ComputedValues;
use style::values::computed::Appearance;
use style::values::computed::svg::SVGPaint;
use style::values::generics::svg::SVGPaintKind;

use crate::draw::{Draw, around, rgba};
use crate::page::{At, Element, Kind};
use crate::sizes::edges;

// What isn't a box with words: pictures, drawings and the fields of a form.
impl Draw<'_, '_> {
    pub(crate) fn thing(&mut self, i: usize, fade: f32) {
        let x = &self.b.all[i];
        let (r, clip, look) = (self.rect(i), self.clips[i], x.look.clone());
        let Some(at) = x.node.filter(|_| look.get_inherited_box().visibility == Visible) else { return };
        let Some(e) = self.looks.page.element(at) else { return };
        let (pad, [t, rt, bt, lt]) = (&x.layout.padding, edges(&look));
        let inner = [r[0] + lt + pad.left, r[1] + t + pad.top, r[2] - lt - rt - pad.left - pad.right, r[3] - t - bt - pad.top - pad.bottom];
        if e.what == Space::Html && ["input", "textarea", "select"].contains(&&**e.name) {
            let words: Vec<_> = x.laid.iter().flat_map(|l| l.words.clone()).collect();
            self.field(e, &look, r, clip, fade);
            for w in words {
                self.words(&w, [w.at[0] + r[0], w.at[1] + r[1], w.at[2], w.at[3]], cross(clip, around(self.now, inner)), fade, false);
            }
        }
        let round = self.round(&look, r);
        if let Some(what) = self.picture(at, e, &look, round).filter(|_| inner[2] > 0.0 && inner[3] > 0.0) {
            self.push(inner, clip, fade, what);
        }
    }

    // Boxes to tick, and the arrow that a list opens with, when the site leaves them to us.
    fn field(&mut self, e: &Element, s: &ComputedValues, r: Rect, clip: Rect, fade: f32) {
        if s.get_box().appearance == Appearance::None {
            return;
        }
        let kind = e.attr("type").unwrap_or_default().to_ascii_lowercase();
        let svg = |body: &str| format!("svg:<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\">{body}</svg>");
        let on = e.state.intersects(stylo_dom::ElementState::CHECKED);
        if e.is("select") {
            let at = [r[0] + r[2] - 18.0, r[1] + (r[3] - 12.0) / 2.0, 12.0, 12.0];
            let color = rgba(s.resolve_color(&s.get_inherited_text()._webkit_text_fill_color));
            let arrow = svg(&format!("<path d=\"M3 6l5 5 5-5\" fill=\"none\" stroke=\"#{color:08x}\" stroke-width=\"2\"/>"));
            self.push(at, clip, fade, What::Picture { round: [0.0; 4], picture: arrow, fit: Fit::Stretch });
        } else if kind == "checkbox" || kind == "radio" {
            let round = [if kind == "radio" { r[2].min(r[3]) / 2.0 } else { 2.5 }; 4];
            let blue = 0x0075_ffff;
            self.push(r, clip, fade, What::Box { round, fill: if on && kind == "checkbox" { blue } else { 0xffff_ffff } });
            self.push(r, clip, fade, What::Border { round, wide: [1.0; 4], color: [if on { blue } else { 0x7676_76ff }; 4] });
            if on {
                let mark = if kind == "radio" { format!("<circle cx=\"8\" cy=\"8\" r=\"4.5\" fill=\"#{blue:08x}\"/>") } else { "<path d=\"M3.5 8.5l3 3 6-7\" fill=\"none\" stroke=\"#fff\" stroke-width=\"2\"/>".into() };
                self.push(r, clip, fade, What::Picture { round: [0.0; 4], picture: svg(&mark), fit: Fit::Stretch });
            }
        }
    }

    fn picture(&self, at: At, e: &Element, s: &ComputedValues, round: [f32; 4]) -> Option<What> {
        let fit = match s.get_position().object_fit {
            O::Cover => Fit::Cover,
            O::Contain | O::ScaleDown => Fit::Contain,
            _ => Fit::Stretch,
        };
        if e.what == Space::Svg {
            return Some(What::Picture { round, picture: format!("svg:{}", self.drawing(at)), fit: Fit::Stretch });
        }
        let src = e.attr("src").filter(|s| !s.is_empty())?;
        (e.is("img") || e.is("input")).then(|| What::Picture { round, picture: src.into(), fit })
    }

    // A drawing in the page, written out with the looks its styles give it.
    fn drawing(&self, root: At) -> String {
        let page = &self.looks.page;
        let mut out = String::new();
        let mut left = vec![(root, false)];
        let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
        while let Some((at, end)) = left.pop() {
            let e = match &page.nodes[at as usize].kind {
                Kind::Element(e) => e,
                Kind::Text(t) => {
                    out += &safe(t);
                    continue;
                }
                _ => continue,
            };
            // A page can name these as it likes, and not every name can be written out.
            let plain = |n: &str| n.chars().all(|c| c.is_ascii_alphanumeric() || "-_:.".contains(c));
            if !plain(&e.name) {
                continue;
            }
            if end {
                out += &format!("</{}>", &*e.name);
                continue;
            }
            out += &format!("<{}", &*e.name);
            if at == root {
                out += " xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"";
            }
            for (n, v) in e.attrs.iter().filter(|(n, _)| plain(n)).filter(|(n, _)| !["class", "style", "xmlns", "fill", "stroke"].contains(&&***n) && !(at == root && ["width", "height"].contains(&&***n))) {
                out += &format!(" {}=\"{}\"", &***n, safe(v));
            }
            if let Some(s) = self.looks.look(at) {
                let svg = s.get_inherited_svg();
                let paint = |p: &SVGPaint| match &p.kind {
                    SVGPaintKind::None => Some("none".to_string()),
                    SVGPaintKind::Color(c) => Some(format!("#{:08x}", rgba(s.resolve_color(c)))),
                    _ => None,
                };
                for (name, p) in [("fill", &svg.fill), ("stroke", &svg.stroke)] {
                    let v = paint(p).or_else(|| e.attr(name).map(safe)).unwrap_or_default();
                    out += &format!(" {name}=\"{v}\"");
                }
                if s.get_box().display.is_none() && at != root && !["defs", "clipPath", "mask", "linearGradient", "radialGradient", "symbol", "stop"].contains(&&**e.name) {
                    out += " display=\"none\"";
                }
                if s.get_effects().opacity < 1.0 && at != root {
                    out += &format!(" opacity=\"{}\"", s.get_effects().opacity);
                }
            }
            out.push('>');
            left.push((at, true));
            left.extend(page.kids(at).collect::<Vec<_>>().into_iter().rev().map(|k| (k, false)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_list::{Fit, What};
    use gryt_core::page_tree::{Branch, Space, What as Told};

    use crate::boxes::tests::{el, with, words};
    use crate::draw::tests::drawn;

    #[test]
    fn a_drawing_is_written_out_with_the_looks_its_styles_give_it() {
        let circle = with(3, Space::Svg, "circle", &[("class", "c"), ("r", "4"), ("a\"b", "x"), ("id", "\"<&")], vec![]);
        let odd = with(4, Space::Svg, "x<y", &[], vec![]);
        let svg = with(50, Space::Svg, "svg", &[("viewBox", "0 0 8 8")], vec![circle, odd]);
        let all = drawn(".c{fill:#f00;stroke:none}", vec![svg]);
        let [What::Picture { picture, fit: Fit::Stretch, .. }] = &all.iter().skip(1).map(|i| i.what.clone()).collect::<Vec<_>>()[..] else { panic!("{all:?}") };
        assert!(picture.starts_with("svg:<svg xmlns=") && picture.contains(" viewBox=\"0 0 8 8\""), "{picture}");
        assert!(picture.contains("<circle r=\"4\" id=\"&quot;&lt;&amp;\" fill=\"#ff0000ff\" stroke=\"none\"></circle></svg>"), "{picture}");
    }

    #[test]
    fn a_picture_stays_inside_its_border_and_a_hidden_one_isnt_there() {
        let img = |id, class: &str| with(id, Space::Html, "img", &[("class", class), ("src", "gryt:a")], vec![]);
        let css = ".p{border:2px solid #000;padding:3px;object-fit:cover;width:40px;height:20px} .h{visibility:hidden}";
        let all = drawn(css, vec![el(2, "div", "", vec![img(50, "p")]), el(3, "div", "", vec![img(51, "h")])]);
        let pictures: Vec<_> = all.iter().filter(|i| matches!(i.what, What::Picture { .. })).collect();
        assert_eq!((pictures.len(), pictures[0].at), (1, [5.0, 5.0, 40.0, 20.0]));
        assert!(matches!(&pictures[0].what, What::Picture { picture, fit: Fit::Cover, .. } if picture == "gryt:a"));
    }

    #[test]
    fn a_box_to_tick_is_ours_until_the_site_draws_its_own() {
        let tick = |id, class: &str| with(id, Space::Html, "input", &[("type", "checkbox"), ("class", class)], vec![]);
        let count = |class| drawn(".own{appearance:none;border:0}", vec![el(2, "div", "", vec![tick(50, class), words(9, "x")])]).iter().filter(|i| matches!(i.what, What::Box { .. })).count();
        assert_eq!((count(""), count("own")), (2, 1));
    }

    #[test]
    fn a_film_isnt_drawn_yet() {
        let odd = Branch { id: 50, what: Told::Element { tag: "video".into(), space: Space::Html, attrs: vec![] }, inside: None, sheets: vec![], kids: vec![] };
        assert_eq!(drawn("", vec![odd]).len(), 1);
    }
}
