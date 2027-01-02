use gryt_core::page_list::{Field, Fit, Rect, SELECTED, Text, What, cross};
use gryt_core::page_tree::Space;
use style::computed_values::object_fit::T as O;
use style::computed_values::visibility::T::Visible;
use style::properties::{ComputedValues, LonghandId, PropertyDeclarationId};
use style::values::computed::Appearance;
use style::values::computed::svg::SVGPaint;
use style::values::generics::color::GenericColorOrAuto as ColorOrAuto;
use style::values::generics::svg::SVGPaintKind;

use crate::draw::{Draw, around, rgba, said};
use crate::page::{At, Element, Kind};
use crate::sizes::edges;

// How lines and shapes in a drawing are, and what they are when nobody says anything.
const LINES: [(&str, LonghandId, &str); 8] = [
    ("stroke-width", LonghandId::StrokeWidth, "1px"),
    ("stroke-linecap", LonghandId::StrokeLinecap, "butt"),
    ("stroke-linejoin", LonghandId::StrokeLinejoin, "miter"),
    ("stroke-dasharray", LonghandId::StrokeDasharray, "none"),
    ("stroke-dashoffset", LonghandId::StrokeDashoffset, "0px"),
    ("stroke-opacity", LonghandId::StrokeOpacity, "1"),
    ("fill-opacity", LonghandId::FillOpacity, "1"),
    ("fill-rule", LonghandId::FillRule, "nonzero"),
];

// How many parts from elsewhere a drawing can have, as they can point to each other.
const MOST_PARTS: usize = 50;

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
            let caret = x.laid.as_ref().and_then(|l| l.caret);
            self.field(e, &look, r, clip, fade);
            let clip = cross(clip, around(self.now, inner));
            let ink = match &look.get_inherited_ui().caret_color.0 {
                ColorOrAuto::Color(c) => rgba(look.resolve_color(c)),
                ColorOrAuto::Auto => rgba(look.get_inherited_text().color),
            };
            if let Some([to, from]) = caret.map(|c| c.map(|c| [c[0] + r[0], c[1] + r[1], c[2], c[3]])) {
                // shortcut: only marked words on one line, until each line says where it starts and ends.
                if from != to && from[1] == to[1] {
                    self.push([from[0].min(to[0]), to[1], (to[0] - from[0]).abs(), to[3]], clip, fade, What::Box { round: [0.0; 4], fill: SELECTED });
                }
                self.cursor = self.placed(to, clip, fade, What::Box { round: [0.0; 4], fill: ink });
            }
            // The app can't draw many lines itself, so it's told what's in there and lays it out again.
            if let Some(written) = e.attr(" caret").filter(|_| e.is("textarea") && e.attr(" value").is_none_or(|v| v.len() < 20_000)) {
                self.writing = Some(Field { many: true, ..self.being_written(e, written, &look, [inner, clip], inner, ink) });
            }
            if let Some(written) = e.attr(" caret").filter(|_| !e.is("textarea")) {
                let first = words.iter().find(|_| e.attr(" value").is_some_and(|v| !v.is_empty())).map(|w| [w.at[1] + r[1], w.at[3]]);
                self.write(e, written, &look, [inner, clip], first, ink, fade);
                // What it says when it's empty is there until something is.
                if first.is_some() {
                    return;
                }
            }
            for w in words {
                self.words(&w, [w.at[0] + r[0], w.at[1] + r[1], w.at[2], w.at[3]], clip, fade, false);
            }
        }
        // The app puts there what the browser has for it, which moves without the page changing.
        if e.what == Space::Html && ["video", "canvas", "iframe"].contains(&&**e.name) {
            let of = self.looks.page.nodes[at as usize].id;
            let hole = self.placed(inner, clip, fade, What::Canvas { id: String::new(), picture: None, busy: false });
            self.out.extend(hole.filter(|i| i.at[2] > 0.0 && i.at[3] > 0.0).map(|i| gryt_core::page_list::Item { thing: Some(of), ..i }));
            return;
        }
        let round = self.round(&look, r);
        if let Some(what) = self.picture(at, e, &look, round).filter(|_| inner[2] > 0.0 && inner[3] > 0.0) {
            self.push(inner, clip, fade, what);
        }
    }

    // A line that somebody writes in. The app draws it with what its own person typed, also before the server has heard it.
    fn write(&mut self, e: &Element, caret: &str, look: &ComputedValues, [inner, room]: [Rect; 2], line: Option<[f32; 2]>, ink: u32, fade: f32) {
        let tall = look.get_font().font_size.computed_size().px() * 1.2;
        let [top, tall] = line.unwrap_or([inner[1] + (inner[3] - tall) / 2.0, tall]);
        let at = [inner[0], top, inner[2], tall];
        let field = self.being_written(e, caret, look, [inner, room], at, ink);
        let words = field.words.clone();
        self.writing = Some(field);
        if !words.text.is_empty() {
            // A line that's too long is shown from where it has scrolled to.
            let gone = e.attr(" gone").and_then(|g| g.split(' ').next()?.parse().ok()).unwrap_or(0.0);
            self.push([at[0] - gone, at[1], at[2], at[3]], room, fade, What::Text(words));
        }
    }

    fn being_written(&self, e: &Element, caret: &str, look: &ComputedValues, [_, room]: [Rect; 2], at: Rect, ink: u32) -> Field {
        let color = rgba(look.resolve_color(&look.get_inherited_text()._webkit_text_fill_color));
        let words = Text { text: e.attr(" value").unwrap_or_default().into(), loose: true, ..said(look, color) };
        let mut chosen = caret.split(' ').filter_map(|n| n.parse().ok());
        let (from, secret) = (chosen.next().unwrap_or(0), e.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("password")));
        Field { room, at: around(self.now, at), fixed: self.stays, words, chosen: [from, chosen.next().unwrap_or(from)], ink, secret, many: false, inner: self.with[0], sticky: self.with[1] }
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
            // It keeps its shape in a box of another one, unless it says that it doesn't.
            let fit = match e.attr("preserveAspectRatio").unwrap_or_default() {
                _ if e.attr("viewBox").is_none() => Fit::Stretch,
                a if a.trim().starts_with("none") => Fit::Stretch,
                a if a.contains("slice") => Fit::Cover,
                _ => Fit::Contain,
            };
            return Some(What::Picture { round, picture: format!("svg:{}", self.drawing(at)), fit });
        }
        let src = e.attr("src").filter(|s| !s.is_empty())?;
        (e.is("img") || e.is("input")).then(|| What::Picture { round, picture: src.into(), fit })
    }

    // A drawing in the page, written out with the looks its styles give it.
    fn drawing(&self, root: At) -> String {
        let ink = self.looks.look(root).map_or(0xff, |s| rgba(s.get_inherited_text().color));
        // What it points to elsewhere in the page comes along, in the colour it's used in.
        let mut wanted = vec![];
        let mut out = self.written(root, None, ink, &mut wanted);
        let mut parts = String::new();
        let mut n = 0;
        while let Some((at, name, ink)) = wanted.get(n).cloned() {
            parts += &self.written(at, Some(&name), ink, &mut wanted);
            n += 1;
        }
        if n > 0 && let Some(end) = out.rfind("</") {
            out.insert_str(end, &format!("<defs>{parts}</defs>"));
        }
        out
    }

    // `part` is the name for something that another drawing points to.
    fn written(&self, root: At, part: Option<&str>, ink: u32, wanted: &mut Vec<(At, String, u32)>) -> String {
        let page = &self.looks.page;
        let mut out = String::new();
        let mut left = vec![(root, false)];
        let view: Vec<f32> = page.element(root).and_then(|e| e.attr("viewBox")).unwrap_or_default().split([' ', ',']).filter_map(|n| n.parse().ok()).collect();
        let whole = [0.0, 0.0, view.get(2).copied().unwrap_or(0.0), view.get(3).copied().unwrap_or(0.0)];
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
            if let Some(name) = part.filter(|_| at == root) {
                out += &format!(" id=\"{name}\"");
            } else if at == root {
                out += " xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\"";
            }
            // A drawing's parts are turned around a place in the whole of it.
            let turned = self.looks.look(at).filter(|_| at != root).and_then(|s| crate::draw::moved(&s, whole));
            if let Some(m) = turned {
                out += &format!(" transform=\"matrix({} {} {} {} {} {})\"", m[0], m[1], m[2], m[3], m[4], m[5]);
            }
            // A part has its colours from the drawing it's used in.
            let look = self.looks.look(at).filter(|_| part.is_none() || at != root);
            let here = look.as_ref().map_or(ink, |s| rgba(s.get_inherited_text().color));
            let target = (&*e.name == "use").then(|| e.attr("href").or(e.attr("xlink:href"))).flatten().and_then(|h| h.strip_prefix('#'));
            let found = target.filter(|_| wanted.len() < MOST_PARTS).and_then(|id| (0..page.nodes.len() as At).find(|n| page.element(*n).is_some_and(|e| e.attr("id") == Some(id))));
            if let Some(found) = found {
                let name = format!("gryt-{}", wanted.len());
                out += &format!(" href=\"#{name}\"");
                wanted.push((found, name, here));
            }
            for (n, v) in e.attrs.iter().filter(|(n, _)| plain(n) && !n.starts_with("xmlns")).filter(|(n, _)| !(found.is_some() && ["href", "xlink:href"].contains(&&***n)) && !(part.is_some() && at == root && &***n == "id")).filter(|(n, _)| !["class", "style", "fill", "stroke", "opacity", "display"].contains(&&***n) && !LINES.iter().any(|l| look.is_some() && l.0 == &***n) && !(&***n == "transform" && turned.is_some()) && !(at == root && ["width", "height"].contains(&&***n))) {
                out += &format!(" {}=\"{}\"", &***n, safe(v));
            }
            if look.is_none() {
                // Nobody has worked out how it looks, as it isn't shown where it's written.
                let own = ["fill", "stroke", "stroke-width", "opacity", "display", "style"].iter().filter_map(|n| Some((n, e.attr(n)?)));
                own.for_each(|(n, v)| out += &format!(" {n}=\"{}\"", safe(&v.replace("currentColor", &format!("#{:08x}", ink)).replace("currentcolor", &format!("#{:08x}", ink)))));
            }
            if let Some(s) = look {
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
                for (name, id, usual) in LINES {
                    let v = s.computed_value_to_string(PropertyDeclarationId::Longhand(id));
                    if v != usual {
                        out += &format!(" {name}=\"{}\"", safe(&v));
                    }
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
    use gryt_core::page_list::{Fit, SELECTED, What};
    use gryt_core::page_tree::{Branch, Space, What as Told};

    use crate::boxes::tests::{el, with, words};
    use crate::draw::tests::drawn;

    #[test]
    fn a_drawing_is_written_out_with_the_looks_its_styles_give_it() {
        let circle = with(3, Space::Svg, "circle", &[("class", "c"), ("r", "4"), ("a\"b", "x"), ("id", "\"<&")], vec![]);
        let odd = with(4, Space::Svg, "x<y", &[], vec![]);
        let svg = with(50, Space::Svg, "svg", &[("xmlns:xlink", "x"), ("viewBox", "0 0 8 8")], vec![circle, odd]);
        let all = drawn(".c{fill:#f00;stroke:none}", vec![svg]);
        let [What::Picture { picture, fit: Fit::Contain, .. }] = &all.iter().skip(1).map(|i| i.what.clone()).collect::<Vec<_>>()[..] else { panic!("{all:?}") };
        assert_eq!(picture.matches("xmlns:xlink").count(), 1, "twice is an error, and then there's no picture");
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
    fn a_part_of_a_drawing_is_turned_and_faded_once() {
        let part = with(51, Space::Svg, "path", &[("opacity", ".5"), ("transform", "scale(3)"), ("class", "p")], vec![]);
        let all = drawn(".p{transform:scale(.5);transform-origin:center}", vec![with(50, Space::Svg, "svg", &[("viewBox", "0 0 24 24"), ("width", "24")], vec![part])]);
        let What::Picture { picture, .. } = &all[1].what else { panic!("{all:?}") };
        assert!(picture.matches("opacity=").count() == 1 && picture.contains(" transform=\"matrix(0.5 0 0 0.5 6 6)\"") && !picture.contains("scale"), "{picture}");
    }

    #[test]
    fn a_drawing_has_the_lines_its_styles_say() {
        let path = |id, attrs: &[(&str, &str)]| with(id, Space::Svg, "path", attrs, vec![]);
        let all = drawn(".thin{stroke-width:0} .in{stroke-linecap:round}", vec![with(50, Space::Svg, "svg", &[("viewBox", "0 0 8 8"), ("class", "in")], vec![path(51, &[("class", "thin"), ("stroke-width", "3")]), path(52, &[("stroke-width", "2"), ("fill-rule", "evenodd")])])]);
        let What::Picture { picture, .. } = &all[1].what else { panic!("{all:?}") };
        let parts: Vec<&str> = picture.split("<path").skip(1).collect();
        assert!(parts[0].contains("stroke-width=\"0px\"") && parts[0].contains("stroke-linecap=\"round\"") && parts[0].matches("stroke-width").count() == 1, "{picture}");
        assert!(parts[1].contains("stroke-width=\"2px\"") && parts[1].matches("fill-rule=\"evenodd\"").count() == 1, "{picture}");
    }

    #[test]
    fn an_icon_from_a_collection_elsewhere_in_the_page_comes_along() {
        let path = with(61, Space::Svg, "path", &[("d", "M0 0h8v8z"), ("fill", "currentColor")], vec![]);
        let again = with(62, Space::Svg, "use", &[("href", "#owl")], vec![]);
        let all = with(60, Space::Svg, "svg", &[("class", "none")], vec![with(63, Space::Svg, "symbol", &[("id", "owl"), ("viewBox", "0 0 8 8")], vec![path, again])]);
        let icon = with(50, Space::Svg, "svg", &[("viewBox", "0 0 8 8"), ("class", "i")], vec![with(51, Space::Svg, "use", &[("xlink:href", "#owl")], vec![])]);
        let all = drawn(".none{display:none} .i{color:#f00}", vec![all, icon]);
        let What::Picture { picture, .. } = &all[1].what else { panic!("{all:?}") };
        assert!(picture.contains("<use href=\"#gryt-0\"") && picture.contains("<defs><symbol id=\"gryt-0\" viewBox=\"0 0 8 8\">") && picture.contains("d=\"M0 0h8v8z\" fill=\"#ff0000ff\""), "{picture}");
        assert!(picture.ends_with("</defs></svg>") && picture.matches("<symbol").count() == 50, "one that points to itself ends too");
    }

    #[test]
    fn a_film_leaves_a_hole_with_its_number() {
        let odd = Branch { id: 50, what: Told::Element { tag: "video".into(), space: Space::Html, attrs: vec![] }, inside: None, sheets: vec![], kids: vec![] };
        let all = drawn("", vec![odd]);
        assert_eq!((all[1].thing, all[1].at, all[0].thing), (Some(50), [0.0, 0.0, 40.0, 20.0], None));
    }

    fn field_of(attrs: &[(&str, &str)], tag: &str, kids: Vec<Branch>) -> (Vec<gryt_core::page_list::Item>, Option<gryt_core::page_list::Field>) {
        let css = "input,textarea,select{font:10px/1 x;border:0;padding:0;margin:0;color:#00f;width:60px} input:focus{background:#ff0} input::placeholder{color:#0f0}";
        let all: Vec<_> = attrs.iter().copied().chain([("placeholder", "Say")]).collect();
        crate::boxes::tests::laid(css, vec![el(2, "div", "", vec![with(50, Space::Html, tag, &all, kids)])], |b, l| { let d = crate::draw::page(b, l, [200.0, 100.0]); (d.items, d.field) })
    }

    fn said(all: &[gryt_core::page_list::Item]) -> Vec<(String, u32)> {
        all.iter().filter_map(|i| if let What::Text(t) = &i.what { Some((t.text.clone(), t.color)) } else { None }).collect()
    }

    #[test]
    fn a_field_shows_what_is_written_instead_of_its_hint() {
        assert_eq!(said(&field_of(&[], "input", vec![]).0), [("Say".into(), 0x00ff_00ff)]);
        assert_eq!(said(&field_of(&[(" value", "two  owls")], "input", vec![]).0), [("two\u{a0}\u{a0}owls".into(), 0x0000_ffff)]);
        let (all, field) = field_of(&[(" value", "owl"), (" caret", "1 3")], "input", vec![]);
        let f = field.unwrap();
        assert_eq!((f.words.text.as_str(), f.chosen, f.ink, f.at[0], f.room[2]), ("owl", [1, 3], 0x0000_ffff, 0.0, 60.0));
        assert!(all.iter().any(|i| i.at == f.at && matches!(&i.what, What::Text(t) if t.loose)), "the app draws this one itself");
        assert!(all.iter().any(|i| matches!(i.what, What::Box { fill: 0xffff_00ff, .. })), "its style when it's written in");
        let last = all.last().unwrap();
        assert_eq!((last.at[0], last.at[2], matches!(last.what, What::Box { fill: 0x0000_ffff, .. })), (15.0, 1.5, true), "the cursor comes last");
        assert!(all.iter().any(|i| matches!(i.what, What::Box { fill: SELECTED, .. }) && i.at[0] == 5.0 && i.at[2] == 10.0), "and two letters are marked");
        let (all, field) = field_of(&[(" caret", "0 0")], "input", vec![]);
        assert_eq!((said(&all).len(), field.unwrap().words.text.as_str()), (1, ""));
    }

    #[test]
    fn a_list_shows_the_one_that_was_chosen() {
        let option = |id, t: &str| with(id, Space::Html, "option", &[], vec![words(id + 1, t)]);
        let all = field_of(&[(" chosen", "1")], "select", vec![option(60, "owl"), option(70, "crow")]).0;
        assert_eq!(said(&all), [("crow".into(), 0x0000_ffff)]);
    }

    #[test]
    fn the_cursor_stands_on_its_line_in_a_field_of_many() {
        let at = |value: &str, n: usize| {
            let (all, field) = field_of(&[(" value", value), (" caret", &format!("{n} {n}"))], "textarea", vec![]);
            assert!(field.is_some_and(|f| f.many));
            all.iter().find(|i| i.at[2] == 1.5).map(|i| [i.at[0], i.at[1] - all.iter().find(|i| matches!(i.what, What::Text(_))).map_or(0.0, |i| i.at[1])])
        };
        assert_eq!([at("owl\ncrow", 2), at("owl\ncrow", 6), at("owl\n", 4), at("", 0)], [Some([10.0, 0.0]), Some([10.0, 10.0]), Some([0.0, 10.0]), Some([0.0, 0.0])]);
    }

    #[test]
    fn a_ticked_box_is_told_by_what_it_says_now() {
        let ticked = |attrs: &[(&str, &str)]| {
            let all: Vec<_> = attrs.iter().copied().chain([("type", "checkbox")]).collect();
            drawn("", vec![el(2, "div", "", vec![with(50, Space::Html, "input", &all, vec![])])]).iter().any(|i| matches!(i.what, What::Picture { .. }))
        };
        assert_eq!([ticked(&[("checked", "")]), ticked(&[("checked", ""), (" checked", "0")]), ticked(&[(" checked", "1")]), ticked(&[])], [true, false, true, false]);
    }
}
