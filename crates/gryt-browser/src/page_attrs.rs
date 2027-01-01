use gryt_core::page_tree::Space;

// Those Chromium's own styles and the layout go by, whatever the site's styles say.
#[rustfmt::skip]
const DRAWN_BY: [&str; 63] = [
    "align", "alt", "bgcolor", "border", "bordercolor", "cellpadding", "cellspacing", "checked", "class", "clear", "color", "cols", "colspan",
    "contenteditable", "controls", "dir", "disabled", "exportparts", "face", "frameborder", "height", "hidden", "high", "href", "hspace", "id", "inert",
    "label", "lang", "low", "marginheight", "marginwidth", "max", "media", "min", "multiple", "name", "noshade", "nowrap", "open", "optimum",
    "part", "placeholder", "popover", "readonly", "rel", "required", "reversed", "rows", "rowspan", "rules", "scrolling", "selected", "size",
    "slot", "span", "start", "style", "text", "type", "valign", "value", "width",
];

// These can say who the browser is signed in as, or let somebody else act as them.
const KEPT_BACK: [&str; 15] =
    ["action", "background", "cite", "content", "data", "formaction", "imagesrcset", "integrity", "manifest", "nonce", "ping", "poster", "src", "srcdoc", "srcset"];

// Fields where the value is the words on a button, or how far something is.
const SHOWN: [&str; 5] = ["button", "color", "range", "reset", "submit"];

pub fn drawn_by(space: Space, tag: &str, name: &str) -> bool {
    picture(tag, name) || (space != Space::Html && !name.starts_with("data-")) || DRAWN_BY.contains(&name)
}

// Where the address of something that's drawn is. It gets a name instead.
pub fn picture(tag: &str, name: &str) -> bool {
    matches!((tag, name), ("img" | "input", "src") | ("image" | "use" | "feImage", "href" | "xlink:href") | ("body" | "table" | "td" | "th", "background"))
}

// The value as the apps may have it. An empty one is still there, for a style that only asks if it is.
pub fn clean(tag: &str, kind: Option<&str>, name: &str, value: &str) -> String {
    match name {
        _ if KEPT_BACK.contains(&name) => "",
        "xlink:href" => "",
        "href" => value.split(['?', '#']).next().unwrap_or_default(),
        "value" if tag == "input" && !kind.is_some_and(|k| SHOWN.iter().any(|s| k.eq_ignore_ascii_case(s))) => "",
        _ => value,
    }
    .into()
}

// The attributes that a style asks for. It can find a few too many.
pub fn asked_for(css: &str) -> impl Iterator<Item = String> {
    let name = |after: &str| {
        let after = after.trim_start().trim_start_matches(['*', '|']);
        let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').unwrap_or(after.len());
        after[..end].to_ascii_lowercase()
    };
    let places = css.match_indices('[').map(|(i, _)| i + 1).chain(css.match_indices("attr(").map(|(i, _)| i + 5));
    places.map(move |i| name(&css[i..])).filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_in_the_page_stays_on_the_server() {
        for (tag, kind, name, value) in [
            ("input", Some("hidden"), "value", "csrf-1234"),
            ("input", Some("password"), "value", "1234"),
            ("input", None, "value", "1234"),
            ("img", None, "src", "https://cdn.example/me?key=1234"),
            ("form", None, "action", "/out?key=1234"),
            ("meta", None, "content", "1234"),
        ] {
            assert_eq!(clean(tag, kind, name, value), "", "{tag} {name}");
        }
        assert_eq!(clean("a", None, "href", "/out?key=1234#x"), "/out");
        assert_eq!(clean("input", Some("Submit"), "value", "Search"), "Search");
        assert_eq!(clean("li", None, "value", "3"), "3");
    }

    #[test]
    fn a_style_says_which_attributes_it_asks_for() {
        let css = r#"a[href^="http"], [data-theme=dark] b, [ aria-hidden ] , x[*|Lang]{content:attr(data-tip)} p{grid-template-columns:[full-start] 1fr}"#;
        assert_eq!(asked_for(css).collect::<Vec<_>>(), ["href", "data-theme", "aria-hidden", "lang", "full-start", "data-tip"]);
    }

    #[test]
    fn a_picture_is_known_by_its_place() {
        assert!(picture("img", "src") && picture("use", "href") && !picture("a", "href") && !picture("iframe", "src"));
    }

    #[test]
    fn a_drawing_keeps_its_shape() {
        assert!(drawn_by(Space::Svg, "svg", "viewBox") && drawn_by(Space::Html, "p", "class") && !drawn_by(Space::Svg, "svg", "data-user"));
    }
}
