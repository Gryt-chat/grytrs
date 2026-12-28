use quick_xml::events::{BytesStart, Event};

pub(crate) const MAX_SVG_BYTES: usize = 512 * 1024;
const MAX_DEPTH: usize = 1024;

const UNREADABLE: &str = "That SVG could not be read.";

pub(crate) enum Svg {
    Clean { svg: String, width: f64, height: f64 },
    Refused(String),
    Broken(String),
}

const ALLOWED_TAGS: &[&str] = &[
    "svg", "altglyph", "altglyphdef", "altglyphitem", "animatecolor", "animatemotion", "animatetransform", "circle", "clippath", "defs", "desc", "ellipse", "enterkeyhint", "exportparts", "filter", "font", "g", "glyph", "glyphref", "hkern", "inputmode", "line", "lineargradient", "marker", "mask", "metadata", "mpath", "part", "path", "pattern", "polygon", "polyline", "radialgradient", "rect", "stop", "style", "switch", "symbol", "text", "textpath", "title", "tref", "tspan", "view", "vkern",
    "feblend", "fecolormatrix", "fecomponenttransfer", "fecomposite", "feconvolvematrix", "fediffuselighting", "fedisplacementmap", "fedistantlight", "fedropshadow", "feflood", "fefunca", "fefuncb", "fefuncg", "fefuncr", "fegaussianblur", "feimage", "femerge", "femergenode", "femorphology", "feoffset", "fepointlight", "fespecularlighting", "fespotlight", "fetile", "feturbulence",
];
const ALLOWED_ATTR: &[&str] = &[
    "accent-height", "accumulate", "additive", "alignment-baseline", "amplitude", "ascent", "attributename", "attributetype", "azimuth", "basefrequency", "baseline-shift", "begin", "bias", "by", "class", "clip", "clippathunits", "clip-path", "clip-rule", "color", "color-interpolation", "color-interpolation-filters", "color-profile", "color-rendering", "cx", "cy", "d", "dx", "dy", "diffuseconstant", "direction", "display", "divisor", "dominant-baseline", "dur", "edgemode", "elevation", "end", "exponent", "fill", "fill-opacity", "fill-rule", "filter", "filterunits", "flood-color", "flood-opacity", "font-family", "font-size", "font-size-adjust", "font-stretch", "font-style", "font-variant", "font-weight", "fx", "fy", "g1", "g2", "glyph-name", "glyphref", "gradientunits", "gradienttransform", "height", "id", "image-rendering", "in", "in2", "intercept", "k", "k1", "k2", "k3", "k4", "kerning", "keypoints", "keysplines", "keytimes", "lang", "lengthadjust", "letter-spacing", "kernelmatrix", "kernelunitlength", "lighting-color", "local", "marker-end", "marker-mid", "marker-start", "markerheight", "markerunits", "markerwidth", "maskcontentunits", "maskunits", "max", "mask", "mask-type", "media", "method", "mode", "min", "name", "numoctaves", "offset", "operator", "opacity", "order", "orient", "orientation", "origin", "overflow", "paint-order", "path", "pathlength", "patterncontentunits", "patterntransform", "patternunits", "pointer-events", "points", "preservealpha", "preserveaspectratio", "primitiveunits", "r", "rx", "ry", "radius", "refx", "refy", "repeatcount", "repeatdur", "restart", "result", "rotate", "scale", "seed", "shape-rendering", "slope", "specularconstant", "specularexponent", "spreadmethod", "startoffset", "stddeviation", "stitchtiles", "stop-color", "stop-opacity", "stroke-dasharray", "stroke-dashoffset", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-opacity", "stroke", "stroke-width", "style", "surfacescale", "systemlanguage", "tabindex", "tablevalues", "targetx", "targety", "transform", "transform-origin", "text-anchor", "text-decoration", "text-orientation", "text-rendering", "textlength", "type", "u1", "u2", "unicode", "values", "vector-effect", "viewbox", "visibility", "version", "vert-adv-y", "vert-origin-x", "vert-origin-y", "width", "word-spacing", "wrap", "writing-mode", "xchannelselector", "ychannelselector", "x", "x1", "x2", "xmlns", "y", "y1", "y2", "z", "zoomandpan",
    "xml:id", "xlink:title", "xml:space", "xmlns:xlink",
];
const FORBID_ATTR: &[&str] = &["href", "xlink:href", "formaction", "ping"];
const URI_SAFE_ATTR: &[&str] = &["alt", "class", "for", "id", "label", "name", "pattern", "placeholder", "role", "summary", "title", "value", "style", "xmlns"];
const FORBID_CONTENTS: &[&str] = &[
    "annotation-xml", "audio", "colgroup", "desc", "foreignobject", "head", "iframe", "math", "mi", "mn", "mo", "ms", "mtext", "noembed", "noframes", "noscript", "plaintext", "script", "selectedcontent", "style", "svg", "template", "thead", "title", "video", "xmp",
];
const SVG_TAG_CASE: &[&str] = &[
    "altGlyph", "altGlyphDef", "altGlyphItem", "animateColor", "animateMotion", "animateTransform", "clipPath", "feBlend", "feColorMatrix", "feComponentTransfer", "feComposite", "feConvolveMatrix", "feDiffuseLighting", "feDisplacementMap", "feDistantLight", "feFlood", "feFuncA", "feFuncB", "feFuncG", "feFuncR", "feGaussianBlur", "feImage", "feMerge", "feMergeNode", "feMorphology", "feOffset", "fePointLight", "feSpecularLighting", "feSpotLight", "feTile", "feTurbulence", "foreignObject", "glyphRef", "linearGradient", "radialGradient", "textPath",
];
const SVG_ATTR_CASE: &[&str] = &[
    "attributeName", "attributeType", "baseFrequency", "baseProfile", "calcMode", "clipPathUnits", "diffuseConstant", "edgeMode", "filterUnits", "glyphRef", "gradientTransform", "gradientUnits", "kernelMatrix", "kernelUnitLength", "keyPoints", "keySplines", "keyTimes", "lengthAdjust", "limitingConeAngle", "markerHeight", "markerUnits", "markerWidth", "maskContentUnits", "maskUnits", "numOctaves", "pathLength", "patternContentUnits", "patternTransform", "patternUnits", "pointsAtX", "pointsAtY", "pointsAtZ", "preserveAlpha", "preserveAspectRatio", "primitiveUnits", "refX", "refY", "repeatCount", "repeatDur", "requiredExtensions", "requiredFeatures", "specularConstant", "specularExponent", "spreadMethod", "startOffset", "stdDeviation", "stitchTiles", "surfaceScale", "systemLanguage", "tableValues", "targetX", "targetY", "textLength", "viewBox", "viewTarget", "xChannelSelector", "yChannelSelector", "zoomAndPan",
];
const BREAKOUT: &[&str] = &[
    "b", "big", "blockquote", "body", "br", "center", "code", "dd", "div", "dl", "dt", "em", "embed", "h1", "h2", "h3", "h4", "h5", "h6", "head", "hr", "i", "img", "li", "listing", "menu", "meta", "nobr", "ol", "p", "pre", "ruby", "s", "small", "span", "strong", "strike", "sub", "sup", "table", "tt", "u", "ul", "var",
];
const HEAD_TAGS: &[&str] = &["base", "basefont", "bgsound", "link", "meta", "noframes", "script", "style", "template", "title"];
const CLOBBER_NAMES: &str = include_str!("svg_clobber_names.txt");
const C1: [u32; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

fn adjusted(lower: &str, table: &[&'static str]) -> Option<&'static str> {
    table.iter().copied().find(|t| t.eq_ignore_ascii_case(lower))
}

#[derive(Clone, Copy, PartialEq)]
enum Ns {
    Html,
    Svg,
    MathMl,
}

struct Frame {
    name: String,
    ns: Ns,
    integration: bool,
    dropped: bool,
    skip: bool,
    xlink: bool,
}

struct Walk {
    out: String,
    removed: Vec<String>,
    foreign: bool,
    frames: Vec<Frame>,
    body: bool,
    roots: usize,
    broken: Vec<(usize, &'static str)>,
    outside: Vec<usize>,
    unknown_ref: Option<usize>,
    root_attrs: Vec<(String, String)>,
}

fn reference(name: &str) -> Option<char> {
    let code = match name {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        "nbsp" => return Some('\u{A0}'),
        _ => match name.strip_prefix('#')? {
            hex if hex.starts_with(['x', 'X']) => u32::from_str_radix(&hex[1..], 16).ok()?,
            dec => dec.parse::<u32>().ok()?,
        },
    };
    Some(match code {
        0x80..=0x9F => char::from_u32(C1[(code - 0x80) as usize]).unwrap(),
        0 => '\u{FFFD}',
        _ => char::from_u32(code).unwrap_or('\u{FFFD}'),
    })
}

fn unescape(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let end = rest[i..].find(';')?;
        out.push(reference(&rest[i + 1..i + end])?);
        rest = &rest[i + end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{A0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\u{A0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

fn allowed_uri(value: &str) -> bool {
    let v: String = value.chars().filter(|&c| !(c <= ' ' || matches!(c, '\u{A0}' | '\u{1680}' | '\u{180E}' | '\u{205F}' | '\u{3000}') || ('\u{2000}'..='\u{2029}').contains(&c))).collect();
    let lower = v.to_ascii_lowercase();
    const SCHEMES: &[&str] = &["http:", "https:", "ftp:", "ftps:", "mailto:", "tel:", "callto:", "sms:", "cid:", "xmpp:", "matrix:"];
    if SCHEMES.iter().any(|s| lower.starts_with(s)) {
        return true;
    }
    match v.chars().next() {
        None => false,
        Some(c) if !c.is_ascii_alphabetic() => true,
        Some(_) => v.chars().find(|c| !(c.is_ascii_alphabetic() || matches!(c, '+' | '.' | '-'))) != Some(':'),
    }
}

fn valid_attr(lc_tag: &str, lc_name: &str, value: &str) -> bool {
    if FORBID_ATTR.contains(&lc_name) || lc_name == "patchsrc" || (lc_name == "for" && lc_tag != "label" && lc_tag != "output") {
        return false;
    }
    if (lc_name == "id" || lc_name == "name") && CLOBBER_NAMES.lines().any(|n| n == value) {
        return false;
    }
    if let Some(rest) = lc_name.strip_prefix("data-")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') || c >= '\u{B7}')
    {
        return true;
    }
    if let Some(rest) = lc_name.strip_prefix("aria-")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    {
        return true;
    }
    if !ALLOWED_ATTR.contains(&lc_name) {
        return false;
    }
    URI_SAFE_ATTR.contains(&lc_name) || allowed_uri(value) || value.is_empty()
}

fn closes_markup(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("-->") || lower.contains("--!>") || lower.contains("]>") || ["style", "script", "title", "xmp", "textarea", "noscript", "iframe", "noembed", "noframes"].iter().any(|t| lower.contains(&format!("</{t}")))
}

fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

impl Walk {
    fn text(&mut self, s: &str) {
        if self.frames.last().is_some_and(|f| f.skip) {
            return;
        }
        let s = if self.body { s } else { s.trim_start_matches(['\t', '\n', '\x0C', ' ']) };
        if s.is_empty() {
            return;
        }
        self.body = true;
        if self.frames.iter().all(|f| f.dropped) && !s.trim_matches(['\t', '\n', '\x0C', '\r', ' ']).is_empty() {
            self.outside.push(self.out.len());
        }
        escape_text(s, &mut self.out);
    }

    fn doctype_tail(&mut self, doctype: &str) -> Result<(), ()> {
        let Some(i) = doctype.find('>') else {
            return Ok(());
        };
        let tail = format!("{}>", &doctype[i + 1..]);
        let mut rest = tail.as_str();
        let mut text = String::new();
        while let Some(c) = rest.chars().next() {
            if c == '&' {
                return Err(());
            }
            if c != '<' {
                text.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            }
            self.text(&std::mem::take(&mut text));
            let name = rest.get(2..).unwrap_or("").split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("").to_ascii_lowercase();
            let end = if rest.starts_with("<!--") {
                rest.find("-->").map(|e| e + 3)
            } else if rest.starts_with("<!") || rest.starts_with("<?") {
                rest.find('>').map(|e| e + 1)
            } else if rest.starts_with("</") && name.starts_with(|c: char| c.is_ascii_alphabetic()) && self.frames.is_empty() && !["br", "p", "html", "head", "body"].contains(&name.as_str()) {
                rest.find('>').map(|e| e + 1)
            } else {
                None
            };
            let end = end.ok_or(())?;
            if rest.starts_with("<!") || rest.starts_with("<?") {
                self.comment();
            }
            rest = &rest[end..];
        }
        self.text(&text);
        Ok(())
    }

    fn comment(&mut self) {
        if self.body && !self.frames.last().is_some_and(|f| f.skip) {
            self.removed.push("#comment".into());
        }
    }

    fn start(&mut self, e: &BytesStart, empty: bool) -> Result<(), ()> {
        if self.frames.len() >= MAX_DEPTH {
            return Err(());
        }
        let lname = std::str::from_utf8(e.name().into_inner()).map_err(|_| ())?.to_ascii_lowercase();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for a in e.attributes().with_checks(false) {
            let a = a.map_err(|_| ())?;
            let key = std::str::from_utf8(a.key.into_inner()).map_err(|_| ())?.to_ascii_lowercase();
            if !seen.insert(key.clone()) {
                continue;
            }
            let value = unescape(std::str::from_utf8(&a.value).map_err(|_| ())?).ok_or(())?;
            attrs.push((key, value));
        }
        let parent = self.frames.last();
        let ns = match parent {
            Some(p) if p.ns == Ns::Svg && !p.integration => {
                let font_html = lname == "font" && attrs.iter().any(|(k, _)| matches!(k.as_str(), "color" | "face" | "size"));
                if font_html || BREAKOUT.contains(&lname.as_str()) { Ns::Html } else { Ns::Svg }
            }
            _ if lname == "svg" => Ns::Svg,
            _ if lname == "math" => Ns::MathMl,
            _ => Ns::Html,
        };
        let head = !self.body && parent.is_none() && HEAD_TAGS.contains(&lname.as_str());
        if head && !empty && ["base", "basefont", "bgsound", "link", "meta"].contains(&lname.as_str()) {
            return Err(());
        }
        if parent.is_some_and(|p| p.skip) || head {
            self.foreign |= !head && ns != Ns::Svg;
            if !empty {
                self.frames.push(Frame { name: lname, ns: if head { Ns::Html } else { ns }, integration: false, dropped: true, skip: true, xlink: false });
            }
            return Ok(());
        }
        self.body = true;

        let name = match ns {
            Ns::Svg => adjusted(&lname, SVG_TAG_CASE).map_or(lname.clone(), String::from),
            Ns::Html => lname.to_ascii_uppercase(),
            Ns::MathMl => lname.clone(),
        };
        if ns == Ns::Svg {
            for (k, _) in &mut attrs {
                if let Some(a) = adjusted(k, SVG_ATTR_CASE) {
                    *k = a.into();
                }
            }
        }

        let lc_tag = name.to_lowercase();
        self.foreign |= ns != Ns::Svg;
        let removed = ns != Ns::Svg || !ALLOWED_TAGS.contains(&lc_tag.as_str()) || !(lc_tag == "svg" || parent.is_some_and(|p| p.ns == Ns::Svg));
        if removed {
            self.removed.push(name.clone());
        }

        let mut kept = vec![true; attrs.len()];
        for (i, (k, v)) in attrs.iter_mut().enumerate().rev() {
            let lc = k.to_lowercase();
            let trimmed = if k == "value" { v.as_str() } else { crate::js::trim(v) };
            let bad = closes_markup(trimmed) || (lc == "attributename" && trimmed.contains("href")) || !valid_attr(&lc_tag, &lc, trimmed);
            if bad {
                self.removed.push(k.clone());
                kept[i] = false;
            } else if trimmed.len() != v.len() {
                *v = trimmed.to_string();
                self.removed.pop();
            }
        }
        let attrs: Vec<(String, String)> = attrs.into_iter().zip(kept).filter_map(|(a, k)| k.then_some(a)).collect();

        let mut xlink = parent.is_some_and(|p| p.xlink);
        if !removed {
            let at = self.out.len();
            if self.frames.iter().all(|f| f.dropped) {
                self.roots += 1;
                if self.roots == 1 {
                    self.root_attrs = attrs.clone();
                } else {
                    self.broken.push((at + name.len() + 2, "documents may contain only one root."));
                }
            }
            xlink |= attrs.iter().any(|(k, _)| k == "xmlns:xlink");
            let unbound = !xlink && attrs.iter().any(|(k, _)| k.starts_with("xlink:"));
            self.out.push('<');
            self.out.push_str(&name);
            for (k, v) in &attrs {
                self.out.push(' ');
                self.out.push_str(k);
                self.out.push_str("=\"");
                escape_attr(v, &mut self.out);
                self.out.push('"');
            }
            self.out.push('>');
            if let Some(i) = self.out[at + 1..].find('<') {
                self.broken.push((at + i + 2, "disallowed character."));
            }
            if let Some(i) = self.out[at..].find(" xmlns:xlink=\"\"") {
                self.broken.push((at + i + 15, "invalid attempt to undefine prefix in XML 1.0"));
            }
            if unbound {
                self.broken.push((self.out.len(), "unbound namespace prefix: \"xlink\"."));
            }
        }
        let frame = Frame { integration: ns == Ns::Svg && matches!(lc_tag.as_str(), "desc" | "title" | "foreignobject"), skip: removed && FORBID_CONTENTS.contains(&lc_tag.as_str()), dropped: removed, xlink, name, ns };
        if empty {
            self.end_frame(frame);
        } else {
            self.frames.push(frame);
        }
        Ok(())
    }

    fn end_frame(&mut self, f: Frame) {
        if !f.dropped {
            self.out.push_str("</");
            self.out.push_str(&f.name);
            self.out.push('>');
        }
    }
}

pub(crate) fn sanitize(bytes: &[u8]) -> Svg {
    if bytes.len() > MAX_SVG_BYTES {
        return Svg::Refused(format!("That SVG is too large (max {}KB).", MAX_SVG_BYTES / 1024));
    }
    let source = String::from_utf8_lossy(bytes);
    let looks_like_svg = source.match_indices('<').any(|(i, _)| {
        let rest = &source[i + 1..];
        rest.get(..3).is_some_and(|n| n.eq_ignore_ascii_case("svg")) && rest[3..].chars().next().is_some_and(|c| c == '>' || crate::js::is_space(c))
    });
    if !looks_like_svg {
        return Svg::Refused("That file is not an SVG.".into());
    }
    match walk(&source) {
        Ok(svg) => svg,
        Err(()) => Svg::Refused(UNREADABLE.into()),
    }
}

fn walk(source: &str) -> Result<Svg, ()> {
    let leading = &source[..source.len() - source.trim_start_matches(['\r', '\n', '\t', ' ']).len()];
    let text = source.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "\u{FFFD}");
    let (bom, text) = match text.strip_prefix('\u{FEFF}') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let mut w = Walk { out: String::new(), removed: vec!["BODY".into()], foreign: false, frames: Vec::new(), body: false, roots: 0, broken: Vec::new(), outside: Vec::new(), unknown_ref: None, root_attrs: Vec::new() };
    if bom {
        w.out.push('\u{FEFF}');
        w.body = true;
    }
    let mut reader = quick_xml::Reader::from_str(text);
    reader.config_mut().check_end_names = true;
    loop {
        match reader.read_event().map_err(|_| ())? {
            Event::Eof => break,
            Event::Start(e) => w.start(&e, false)?,
            Event::Empty(e) => w.start(&e, true)?,
            Event::End(_) => {
                let f = w.frames.pop().ok_or(())?;
                w.end_frame(f);
            }
            Event::Text(t) => w.text(&t.decode().map_err(|_| ())?),
            Event::GeneralRef(r) => {
                let name = r.decode().map_err(|_| ())?;
                match reference(&name) {
                    Some(c) => w.text(c.encode_utf8(&mut [0; 4])),
                    None => {
                        w.unknown_ref.get_or_insert(w.out.len());
                        w.text(&format!("&{name};"));
                    }
                }
            }
            Event::CData(c) => {
                let in_svg = w.frames.last().is_some_and(|f| f.ns == Ns::Svg && !f.integration);
                if in_svg {
                    w.text(&c.decode().map_err(|_| ())?);
                } else {
                    w.comment();
                }
            }
            Event::Comment(_) | Event::PI(_) | Event::Decl(_) => w.comment(),
            Event::DocType(d) => w.doctype_tail(&d.decode().map_err(|_| ())?)?,
        }
    }
    if !w.frames.is_empty() {
        return Err(());
    }

    let removed: Vec<&String> = w.removed.iter().filter(|r| !r.eq_ignore_ascii_case("body")).collect();
    if removed.is_empty() && w.foreign {
        return Ok(Svg::Refused(UNREADABLE.into()));
    }
    if !removed.is_empty() {
        let mut unique: Vec<&str> = Vec::new();
        for r in removed {
            if unique.len() < 3 && !unique.contains(&r.as_str()) {
                unique.push(r);
            }
        }
        let names = unique.join(", ");
        return Ok(Svg::Refused(format!(
            "That SVG contains things that can run code or call out to other sites ({names}), so it was not accepted. Export it again without scripting or interactivity, or upload a PNG."
        )));
    }
    let clean = format!("{leading}{}", w.out);
    if crate::js::trim(&clean).is_empty() {
        return Ok(Svg::Refused("Nothing was left of that SVG after removing unsafe content.".into()));
    }
    let outside: Vec<usize> = w.outside.iter().filter_map(|&start| outside_root_end(&w.out, start)).collect();
    w.broken.extend(outside.into_iter().map(|end| (end, "text data outside of root node.")));
    if let Some(i) = w.out.find("&nbsp;") {
        w.broken.push((i + 6, "undefined entity."));
    }
    if let Some((i, c)) = w.out.char_indices().find(|&(_, c)| !xml_char(c)) {
        w.broken.push((i + c.len_utf8(), "disallowed character."));
    }
    if w.roots == 0 {
        w.broken.push((w.out.len(), "document must contain a root element."));
    }
    if let Some(&(end, msg)) = w.broken.iter().min_by_key(|(i, _)| *i)
        && w.unknown_ref.is_none_or(|u| end <= u)
    {
        return Ok(Svg::Broken(format!("about:blank:{}: {msg}", line_column(&clean[..leading.len() + end]))));
    }
    if w.unknown_ref.is_some() {
        return Ok(Svg::Refused(UNREADABLE.into()));
    }
    let attr = |n: &str| w.root_attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    let Some((width, height)) = dimensions(attr("viewBox"), attr("width"), attr("height")) else {
        return Ok(Svg::Refused("That SVG has no viewBox or size, so it cannot be displayed reliably.".into()));
    };
    Ok(Svg::Clean { svg: clean, width, height })
}

fn outside_root_end(out: &str, start: usize) -> Option<usize> {
    let mut non_space = false;
    for (i, c) in out[start..].char_indices() {
        match c {
            '&' => return Some(start + i + 1),
            '<' if non_space => return Some(start + i + 1),
            '<' => return None,
            '\t' | '\n' | '\r' | ' ' => {}
            _ => non_space = true,
        }
    }
    non_space.then_some(out.len())
}

fn line_column(read: &str) -> String {
    let (mut line, mut column, mut cr) = (1, 0, false);
    for c in read.chars() {
        match c {
            '\n' if cr => {}
            '\n' | '\r' => (line, column) = (line + 1, 0),
            _ => column += 1,
        }
        cr = c == '\r';
    }
    format!("{line}:{column}")
}

fn split_runs(s: &str) -> Vec<&str> {
    let (mut parts, mut start, mut in_sep) = (Vec::new(), 0, false);
    for (i, c) in s.char_indices() {
        let sep = crate::js::is_space(c) || c == ',';
        if sep && !in_sep {
            parts.push(&s[start..i]);
        }
        if !sep && in_sep {
            start = i;
        }
        in_sep = sep;
    }
    parts.push(if in_sep { "" } else { &s[start..] });
    parts
}

fn dimensions(view_box: Option<&str>, width: Option<&str>, height: Option<&str>) -> Option<(f64, f64)> {
    if let Some(vb) = view_box.filter(|v| !v.is_empty()) {
        let parts: Vec<f64> = split_runs(crate::js::trim(vb)).into_iter().map(crate::js::number).collect();
        if parts.len() == 4 && parts.iter().all(|p| p.is_finite()) && parts[2] > 0.0 && parts[3] > 0.0 {
            return Some((crate::js::round(parts[2]), crate::js::round(parts[3])));
        }
    }
    let w = crate::js::parse_float(width.unwrap_or(""));
    let h = crate::js::parse_float(height.unwrap_or(""));
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then(|| (crate::js::round(w), crate::js::round(h)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use serde_json::Value;

    #[test]
    fn matches_dompurify_on_the_corpus() {
        let extra = std::env::var("SVG_CORPUS").ok().map(|p| std::fs::read_to_string(p).unwrap());
        let d: Value = serde_json::from_str(extra.as_deref().unwrap_or(include_str!("svg_corpus.json"))).unwrap();
        let mut diffs = Vec::new();
        for case in d.as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let input = base64::engine::general_purpose::STANDARD.decode(case["input"].as_str().unwrap()).unwrap();
            let got = match sanitize(&input) {
                Svg::Clean { svg, width, height } => serde_json::json!({ "valid": true, "svg": svg, "width": width, "height": height }),
                Svg::Refused(reason) => serde_json::json!({ "valid": false, "reason": reason }),
                Svg::Broken(b) => serde_json::json!({ "threw": b }),
            };
            let want = &case["out"];
            let same = match (want.get("threw"), got.get("threw")) {
                (Some(w), Some(g)) => w == g,
                _ => want["valid"] == got["valid"] && want["reason"] == got["reason"] && want["svg"] == got["svg"] && want["width"].as_f64() == got["width"].as_f64() && want["height"].as_f64() == got["height"].as_f64(),
            };
            let known = case.get("rust").and_then(Value::as_str);
            let rust_only = known.is_some() || (got["valid"] == false && want["valid"] != true);
            if extra.is_some() && !same && rust_only {
                continue;
            }
            if !same && known.is_none_or(|k| got.get("reason").and_then(Value::as_str) != Some(k)) {
                diffs.push(format!("{name}: want {want} got {got}"));
            }
        }
        assert!(diffs.is_empty(), "{} diffs:\n{}", diffs.len(), diffs.join("\n"));
    }

    #[test]
    fn many_unknown_names_are_reported_by_the_first_three() {
        let body: String = (0..50_000).map(|i| format!("<t{i}/>")).collect();
        let began = std::time::Instant::now();
        let Svg::Refused(why) = sanitize(format!("<svg viewBox=\"0 0 1 1\">{body}</svg>").as_bytes()) else { panic!("kept") };
        assert!(why.contains("(t0, t1, t2)"), "{why}");
        assert!(began.elapsed().as_secs() < 2, "{:?}", began.elapsed());
    }

    #[test]
    fn hostile_input_stays_bounded() {
        let d: Value = serde_json::from_str(include_str!("svg_corpus.json")).unwrap();
        let mut inputs: Vec<Vec<u8>> = vec![
            format!("<svg viewBox=\"0 0 1 1\">{}</svg>", "<g>".repeat(MAX_DEPTH + 1) + &"</g>".repeat(MAX_DEPTH + 1)).into_bytes(),
            format!("<svg viewBox=\"0 0 1 1\"><rect {}/></svg>", (0..45_000).map(|i| format!("a{i}=\"\"")).collect::<Vec<_>>().join(" ")).into_bytes(),
            format!("<svg viewBox=\"0 0 1 1\">{}</svg>", "<rect id=\"x\" fill=\" red \"/>".repeat(16_000)).into_bytes(),
        ];
        for case in d.as_array().unwrap() {
            let b = base64::engine::general_purpose::STANDARD.decode(case["input"].as_str().unwrap()).unwrap();
            for i in (0..b.len()).step_by(7) {
                inputs.push(b[..i].to_vec());
                let mut m = b.clone();
                m[i] = b"<>&\"'/ \0;"[i % 9];
                inputs.push(m);
            }
        }
        for input in inputs {
            if let Svg::Clean { svg, .. } = sanitize(&input) {
                let mut r = quick_xml::Reader::from_str(svg.trim_start_matches('\u{feff}'));
                loop {
                    match r.read_event() {
                        Ok(Event::Eof) => break,
                        Ok(Event::Start(e) | Event::Empty(e)) => {
                            let name = String::from_utf8_lossy(e.name().into_inner()).to_lowercase();
                            assert!(ALLOWED_TAGS.contains(&name.as_str()), "{svg}");
                            for a in e.attributes() {
                                let k = String::from_utf8_lossy(a.unwrap().key.into_inner()).to_lowercase();
                                assert!(!k.starts_with("on") && !k.contains("href"), "{svg}");
                            }
                        }
                        Ok(Event::Comment(_) | Event::PI(_) | Event::CData(_)) => panic!("{svg}"),
                        Ok(_) => {}
                        Err(e) => panic!("{e} {svg}"),
                    }
                }
            }
        }
    }
}
