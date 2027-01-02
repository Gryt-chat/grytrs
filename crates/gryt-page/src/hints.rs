use gryt_core::page_tree::Space;

// Attributes of a drawing that are also styles.
#[rustfmt::skip]
const DRAWING: [&str; 42] = [
    "alignment-baseline", "baseline-shift", "clip-path", "clip-rule", "color", "color-interpolation", "color-interpolation-filters", "cursor",
    "direction", "display", "dominant-baseline", "fill", "fill-opacity", "fill-rule", "filter", "flood-color", "flood-opacity", "font-family",
    "font-stretch", "font-style", "font-weight", "marker-end", "marker-mid", "marker-start", "mask", "opacity", "overflow", "pointer-events",
    "shape-rendering", "stop-color", "stop-opacity", "stroke", "stroke-dasharray", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit",
    "stroke-opacity", "text-anchor", "text-decoration", "text-rendering", "transform", "visibility",
];

// The same, where a number on its own is in pixels.
const DRAWING_LONG: [&str; 13] = ["cx", "cy", "font-size", "height", "letter-spacing", "r", "rx", "ry", "stroke-dashoffset", "stroke-width", "width", "x", "y"];

fn length(v: &str) -> Option<String> {
    let v = v.trim();
    let end = v.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(v.len());
    let n: f32 = v[..end].parse().ok()?;
    Some(if v[end..].starts_with('%') { format!("{n}%") } else { format!("{n}px") })
}

fn color(v: &str) -> String {
    if v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()) { format!("#{v}") } else { v.into() }
}

// The styles that an element's attributes stand for, as HTML and SVG say.
pub fn of(tag: &str, space: Space, attrs: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut set = |name: &str, v: &str| out += &format!("{name}:{v};");
    for (name, v) in attrs {
        if space == Space::Svg {
            if name == "d" {
                set(name, &format!("path(\"{v}\")"));
            } else if DRAWING.contains(&name.as_str()) {
                set(name, v);
            } else if DRAWING_LONG.contains(&name.as_str()) {
                let bare = v.trim().bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'%');
                set(name, &length(v).filter(|_| bare).unwrap_or(v.clone()));
            }
            continue;
        }
        let table = ["table", "thead", "tbody", "tfoot", "tr", "td", "th", "col", "colgroup"].contains(&tag);
        match (name.as_str(), tag) {
            ("width" | "height", "img" | "video" | "canvas" | "iframe" | "embed" | "object" | "table" | "td" | "th" | "col" | "hr" | "tr") => {
                if let Some(l) = length(v) {
                    set(name, &l);
                }
            }
            ("hidden", _) if v != "until-found" => set("display", "none"),
            ("bgcolor", _) => set("background-color", &color(v)),
            ("color", "font") => set("color", &color(v)),
            ("text", "body") => set("color", &color(v)),
            ("face", "font") => set("font-family", v),
            ("nowrap", "td" | "th") => set("white-space", "nowrap"),
            ("align", "img" | "iframe" | "table") if v == "left" || v == "right" => set("float", v),
            ("align", "table") if v == "center" => set("margin-inline", "auto"),
            ("align", _) if ["left", "right", "center", "justify"].contains(&v.as_str()) => set("text-align", if v == "center" && !table { "-webkit-center" } else { v }),
            ("valign", _) if table => set("vertical-align", v),
            ("cellspacing", "table") => {
                if let Some(l) = length(v) {
                    set("border-spacing", &l);
                }
            }
            // Its cells read it in html.css.
            ("cellpadding", "table") => {
                if let Some(l) = length(v) {
                    set("--gryt-cellpadding", &l);
                }
            }
            ("border", "table") => set("border", &format!("{} outset", length(v).unwrap_or("1px".into()))),
            ("border", "img") => set("border", &format!("{} solid", length(v).unwrap_or("0px".into()))),
            ("type", "ol") => {
                let kind = match v.as_str() {
                    "a" => "lower-alpha",
                    "A" => "upper-alpha",
                    "i" => "lower-roman",
                    "I" => "upper-roman",
                    _ => "decimal",
                };
                set("list-style-type", kind);
            }
            ("dir", _) if v == "rtl" || v == "ltr" => set("direction", v),
            _ => {}
        }
    }
    let side = |name: &str| attrs.iter().find(|(n, _)| n == name).and_then(|(_, v)| v.trim().parse::<f32>().ok());
    if ["img", "video", "canvas"].contains(&tag) && let (Some(w), Some(h)) = (side("width"), side("height")) {
        out += &format!("aspect-ratio:auto {w} / {h};");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(tag: &str, attrs: &[(&str, &str)]) -> String {
        of(tag, Space::Html, &attrs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect::<Vec<_>>())
    }

    #[test]
    fn old_attributes_are_styles() {
        for (tag, attrs, want) in [
            ("td", vec![("width", "20%"), ("bgcolor", "ffcc00")], "width:20%;background-color:#ffcc00;"),
            ("img", vec![("width", "30"), ("height", "20px")], "width:30px;height:20px;"),
            ("img", vec![("width", "30"), ("height", "20")], "width:30px;height:20px;aspect-ratio:auto 30 / 20;"),
            ("p", vec![("align", "center"), ("hidden", "")], "text-align:-webkit-center;display:none;"),
            ("div", vec![("width", "30"), ("class", "x")], ""),
            ("ol", vec![("type", "a")], "list-style-type:lower-alpha;"),
        ] {
            assert_eq!(html(tag, &attrs), want, "{tag} {attrs:?}");
        }
    }

    #[test]
    fn numbers_in_a_drawing_are_pixels() {
        let attrs = [("width", "16"), ("fill", "red"), ("stroke-width", "1.5"), ("d", "M0 0h1"), ("viewBox", "0 0 1 1")].map(|(n, v)| (n.to_string(), v.to_string()));
        assert_eq!(of("path", Space::Svg, &attrs), "width:16px;fill:red;stroke-width:1.5px;d:path(\"M0 0h1\");");
    }
}
