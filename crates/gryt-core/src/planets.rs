//! DiceBear's Planets (CC0), which Gryt draws for a server with no icon:
//! `generatedServerIconUrl` is `new Avatar(planets, { seed })`. This is the
//! part of `@dicebear/core` 10 that Planets uses: its PRNG, resolver and
//! renderer, over the style exported into `planets_data.rs`. The output
//! matches the real library byte for byte for the fixtures in
//! `tests/planets_fixtures.tsv`.

use crate::planets_data as data;

pub enum Attr {
    Str(&'static str),
    Color(&'static str),
    Var(&'static str),
}

pub enum El {
    Element { name: &'static str, attrs: &'static [(&'static str, Attr)], children: &'static [El] },
    Component { name: &'static str, attrs: &'static [(&'static str, Attr)] },
    Text { value: &'static str },
}

pub struct Variant {
    pub name: &'static str,
    pub weight: f64,
    pub elements: &'static [El],
}

pub struct Component {
    pub name: &'static str,
    pub extends: Option<&'static str>,
    pub width: f64,
    pub height: f64,
    pub probability: f64,
    pub rotate: Option<(f64, f64)>,
    pub scale: Option<(f64, f64)>,
    pub translate_x: Option<(f64, f64)>,
    pub translate_y: Option<(f64, f64)>,
    pub variants: &'static [Variant],
}

fn component(name: &str) -> Option<&'static Component> {
    data::COMPONENTS.iter().find(|c| c.name == name)
}

/// An alias takes everything but its name from the component it extends.
fn source(c: &'static Component) -> &'static Component {
    c.extends.and_then(component).unwrap_or(c)
}

fn fnv1a(input: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for unit in input.encode_utf16() {
        h ^= unit as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

struct Mulberry32(u32);

impl Mulberry32 {
    fn next_float(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let z = self.0;
        let mut t = (z ^ (z >> 15)).wrapping_mul(z | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}

fn js_round(x: f64) -> f64 {
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}

struct Prng<'a>(&'a str);

impl Prng<'_> {
    fn value(&self, key: &str) -> f64 {
        Mulberry32(fnv1a(&format!("{}:{key}", self.0))).next_float()
    }

    fn bool(&self, key: &str, likelihood: f64) -> bool {
        self.value(key) * 100.0 < likelihood
    }

    fn float(&self, key: &str, (a, b): (f64, f64)) -> f64 {
        let (min, max) = (a.min(b), a.max(b));
        js_round((min + self.value(key) * (max - min)) * 10000.0) / 10000.0
    }

    fn weighted_pick(&self, key: &str, weights: &[(&'static str, f64)]) -> Option<&'static str> {
        match weights.len() {
            0 => return None,
            1 => return Some(weights[0].0),
            _ => {}
        }
        let mut sorted = weights.to_vec();
        sorted.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
        let total: f64 = sorted.iter().map(|(_, w)| w).sum();
        let threshold = self.value(key) * total;
        let mut cumulative = 0.0;
        for (k, w) in &sorted {
            cumulative += w;
            if threshold < cumulative {
                return Some(k);
            }
        }
        sorted.last().map(|(k, _)| *k)
    }

    fn shuffle(&self, key: &str, items: Vec<String>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for i in items {
            if !out.contains(&i) {
                out.push(i);
            }
        }
        if out.len() <= 1 {
            return out;
        }
        out.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let mut rng = Mulberry32(fnv1a(&format!("{}:{key}", self.0)));
        for i in (1..out.len()).rev() {
            let j = (rng.next_float() * (i + 1) as f64).floor() as usize;
            out.swap(i, j);
        }
        out
    }
}

/// `Number.format`: five decimals at most, trailing zeros dropped.
fn num(v: f64) -> String {
    let scaled = js_round(v * 100000.0);
    let sign = if scaled < 0.0 { "-" } else { "" };
    let scaled = scaled.abs() as u64;
    let fraction = format!("{:05}", scaled % 100000);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{sign}{}", scaled / 100000)
    } else {
        format!("{sign}{}.{fraction}", scaled / 100000)
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('\'', "&apos;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `Color.toHex`, for the six-digit values Planets carries.
fn to_hex(c: &str) -> String {
    format!("#{}", c.trim_start_matches('#').to_lowercase())
}

struct Renderer<'a> {
    prng: Prng<'a>,
    hash: String,
    defs: Vec<(String, String)>,
}

impl Renderer<'_> {
    fn set_def(&mut self, key: String, value: String) {
        match self.defs.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = value,
            None => self.defs.push((key, value)),
        }
    }

    fn color(&self, name: &str) -> Option<String> {
        let values = data::COLORS.iter().find(|(k, _)| *k == name)?.1;
        let hexes: Vec<String> = values.iter().map(|v| to_hex(v)).collect();
        self.prng.shuffle(&format!("{name}Color"), hexes).into_iter().next()
    }

    fn attr_value(&self, a: &Attr) -> String {
        match a {
            Attr::Str(s) => s.to_string(),
            Attr::Color(name) => self.color(name).unwrap_or_else(|| "none".into()),
            Attr::Var(_) => String::new(),
        }
    }

    fn attrs(&self, list: &[(&str, String)]) -> String {
        list.iter().map(|(k, v)| format!(" {k}=\"{}\"", escape(v))).collect()
    }

    fn elements(&mut self, els: &'static [El]) -> String {
        els.iter().map(|e| self.element(e)).collect()
    }

    fn element(&mut self, e: &'static El) -> String {
        match e {
            El::Text { value } => escape(value),
            El::Component { name, attrs } => self.component(name, attrs),
            El::Element { name, attrs, children } => {
                if *name == "defs" {
                    for child in children.iter() {
                        let rendered = self.element(child);
                        if !rendered.is_empty() {
                            let id = match child {
                                El::Element { attrs, .. } => attrs.iter().find_map(|(k, v)| match (k, v) {
                                    (&"id", Attr::Str(s)) => Some(s.to_string()),
                                    _ => None,
                                }),
                                _ => None,
                            };
                            let key = id.unwrap_or_else(|| format!("_{}", self.defs.len()));
                            self.set_def(key, rendered);
                        }
                    }
                    return String::new();
                }
                let list: Vec<(&str, String)> = attrs.iter().map(|(k, v)| (*k, self.attr_value(v))).collect();
                let a = self.attrs(&list);
                let inner = self.elements(children);
                if inner.is_empty() { format!("<{name}{a}/>") } else { format!("<{name}{a}>{inner}</{name}>") }
            }
        }
    }

    fn component(&mut self, name: &str, user: &[(&str, Attr)]) -> String {
        let Some(c) = component(name) else { return String::new() };
        let base = source(c);
        if !self.prng.bool(&format!("{name}Probability"), base.probability) {
            return String::new();
        }
        let weights: Vec<(&'static str, f64)> = base.variants.iter().map(|v| (v.name, v.weight)).collect();
        let Some(variant_name) = self.prng.weighted_pick(&format!("{name}Variant"), &weights) else {
            return String::new();
        };
        let Some(variant) = base.variants.iter().find(|v| v.name == variant_name) else { return String::new() };
        let id = format!("{}-{variant_name}-{}", base.name, self.hash);
        if !self.defs.iter().any(|(k, _)| *k == id) {
            let body = self.elements(variant.elements);
            self.set_def(id.clone(), format!("<g id=\"{id}\">{body}</g>"));
        }
        let float = |key: &str, r: Option<(f64, f64)>, fallback: f64| r.map_or(fallback, |r| self.prng.float(key, r));
        let rotate = float(&format!("{name}Rotate"), base.rotate, 0.0);
        let tx = float(&format!("{name}TranslateX"), base.translate_x, 0.0);
        let ty = float(&format!("{name}TranslateY"), base.translate_y, 0.0);
        let scale = float(&format!("{name}Scale"), base.scale, 1.0);
        let mut transforms = Vec::new();
        if !(tx == 0.0 && ty == 0.0 && rotate == 0.0 && scale == 1.0) {
            let (cx, cy) = (base.width / 2.0, base.height / 2.0);
            if tx != 0.0 || ty != 0.0 {
                transforms.push(format!("translate({}, {})", num(tx / 100.0 * base.width), num(ty / 100.0 * base.height)));
            }
            if rotate != 0.0 {
                transforms.push(format!("rotate({}, {}, {})", num(rotate), num(cx), num(cy)));
            }
            if scale != 1.0 {
                transforms.push(format!(
                    "translate({}, {}) scale({}) translate({}, {})",
                    num(cx), num(cy), num(scale), num(-cx), num(-cy)
                ));
            }
        }
        let mut list: Vec<(&str, String)> = user.iter().map(|(k, v)| (*k, self.attr_value(v))).collect();
        if !transforms.is_empty() {
            let joined = transforms.join(" ");
            match list.iter_mut().find(|(k, _)| *k == "transform") {
                Some(t) if !t.1.is_empty() => t.1 = format!("{} {joined}", t.1),
                Some(t) => t.1 = joined,
                None => list.push(("transform", joined)),
            }
        }
        format!("<use{} href=\"#{id}\"/>", self.attrs(&list))
    }
}

/// `License.text` and `License.xml` for this style's meta.
fn metadata() -> String {
    let mut title = format!("\u{201c}{}\u{201d}", data::SOURCE_NAME);
    if !data::SOURCE_URL.is_empty() {
        title += &format!(" ({})", data::SOURCE_URL);
    }
    let mut rights = String::new();
    if data::LICENSE_NAME != "MIT" && data::CREATOR != "DiceBear" {
        rights += "Remix of ";
    }
    rights += &format!("{title} by \u{201c}{}\u{201d}", data::CREATOR);
    rights += &format!(", licensed under \u{201c}{}\u{201d}", data::LICENSE_NAME);
    if !data::LICENSE_URL.is_empty() {
        rights += &format!(" ({})", data::LICENSE_URL);
    }
    let mut fields = format!("<dc:title>{}</dc:title><dc:creator>{}</dc:creator>", escape(data::SOURCE_NAME), escape(data::CREATOR));
    if !data::SOURCE_URL.is_empty() {
        fields += &format!("<dc:source xsi:type=\"dcterms:URI\">{}</dc:source>", escape(data::SOURCE_URL));
    }
    if !data::LICENSE_URL.is_empty() {
        fields += &format!("<dcterms:license xsi:type=\"dcterms:URI\">{}</dcterms:license>", escape(data::LICENSE_URL));
    }
    fields += &format!("<dc:rights>{}</dc:rights>", escape(&rights));
    format!(
        "<metadata xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\"><rdf:RDF><rdf:Description>{fields}</rdf:Description></rdf:RDF></metadata>"
    )
}

/// `new Avatar(planets, { seed }).toString()`.
pub fn svg(seed: &str) -> String {
    let hash = format!("{:08x}", fnv1a(&format!("{}:{seed}", data::SOURCE_NAME)));
    let mut r = Renderer { prng: Prng(seed), hash: hash.clone(), defs: Vec::new() };
    let (w, h) = (num(data::WIDTH), num(data::HEIGHT));
    let background = r
        .color("background")
        .map(|c| format!("<rect width=\"{w}\" height=\"{h}\" fill=\"{}\"/>", escape(&c)))
        .unwrap_or_default();
    let body = r.elements(data::CANVAS);
    let clip = format!("clip-{hash}");
    r.set_def(clip.clone(), format!("<clipPath id=\"{clip}\"><rect width=\"{w}\" height=\"{h}\" rx=\"0\" ry=\"0\"/></clipPath>"));
    let body = format!("<g clip-path=\"url(#{clip})\">{background}{body}</g>");
    let defs: String = r.defs.iter().map(|(_, v)| v.as_str()).collect();
    let root: Vec<(&str, String)> = data::ROOT_ATTRS.iter().map(|(k, v)| (*k, r.attr_value(v))).collect();
    let root = r.attrs(&root);
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\"{root} aria-hidden=\"true\"><!-- Generated by DiceBear (https://www.dicebear.com) -->{}<defs>{defs}</defs>{body}</svg>",
        metadata()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_format_like_dicebear() {
        assert_eq!(num(100.0), "100");
        assert_eq!(num(-12.345678), "-12.34568");
        assert_eq!(num(0.5), "0.5");
    }
}
