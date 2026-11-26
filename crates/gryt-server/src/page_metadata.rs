//! `utils/pageMetadata.ts`: a page's card from its `<meta>` and `<link>` tags, by regex as TS
//! does it. JS's `\s` is spelled out, since Rust's differs, and the one lookahead becomes a
//! consumed character, chosen per pattern so the match can't change.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use serde_json::{Map, Value, json};

/// JS's `\s`: WhiteSpace and LineTerminator, `\u{feff}` in and `\u{85}` out.
pub(crate) const WS: &str = r"\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}";

fn attr_value() -> String {
    format!(r#"(?:"([^"]*)"|'([^']*)'|([^{WS}"'>]+))"#)
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

fn first_group(c: &regex::Captures) -> Option<String> {
    c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)).map(|m| m.as_str().to_string())
}

/// `Number.parseInt(s, radix)`: leading whitespace, a sign, then as many digits as there are.
fn parse_int(s: &str, radix: u32) -> Option<f64> {
    let t = crate::js::trim(s);
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits: String = t.chars().take_while(|c| c.is_digit(radix)).collect();
    if digits.is_empty() {
        return None;
    }
    let n = digits.chars().fold(0f64, |n, c| n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0)));
    Some(if neg { -n } else { n })
}

/// `decodeHtmlEntities`: numeric and a dozen named ones. Anything it can't place stays as written.
pub(crate) fn decode_entities(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let r = RE.get_or_init(|| re(r"(?i)&(#x?[0-9a-f]+|[a-z]+);"));
    r.replace_all(s, |c: &regex::Captures| {
        let whole = c[0].to_string();
        let body = &c[1];
        if let Some(num) = body.strip_prefix('#') {
            let (hex, digits) = match num.strip_prefix(['x', 'X']) {
                Some(d) => (true, d),
                None => (false, num),
            };
            let code = parse_int(digits, if hex { 16 } else { 10 });
            return match code {
                Some(n) if n > 0.0 && n <= 1_114_111.0 && !(55_296.0..=57_343.0).contains(&n) => char::from_u32(n as u32).map_or(whole, String::from),
                _ => whole,
            };
        }
        let named = match body.to_lowercase().as_str() {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" => "\u{a0}",
            "hellip" => "…",
            "mdash" => "—",
            "ndash" => "–",
            "lsquo" => "‘",
            "rsquo" => "’",
            "ldquo" => "“",
            "rdquo" => "”",
            _ => return whole,
        };
        named.to_string()
    })
    .into_owned()
}

/// `extractMeta`: `content` off the first `<meta>` naming `key`, in either attribute order.
fn meta(html: &str, key: &str) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<String, [Regex; 2]>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Mutex::default).lock().unwrap();
    let [a, b] = cache.entry(key.to_string()).or_insert_with(|| {
        let k = regex::escape(key);
        // `k(?=[\s>])`: where `content` follows, a `>` can never lead to a match, so only
        // whitespace is consumed there; where the key comes last, consuming either is harmless.
        let key = |end: &str| format!(r#"(?:property|name|itemprop)[{WS}]*=[{WS}]*(?:"{k}"|'{k}'|{k}[{end}])"#);
        let v = attr_value();
        [re(&format!(r"(?i)<meta[^>]*?{}[^>]*?content[{WS}]*=[{WS}]*{v}", key(WS))), re(&format!(r"(?i)<meta[^>]*?content[{WS}]*=[{WS}]*{v}[^>]*?{}", key(&format!("{WS}>"))))]
    });
    for pattern in [&*a, &*b] {
        if let Some(raw) = pattern.captures(html).as_ref().and_then(first_group).filter(|r| !r.is_empty()) {
            let decoded = crate::js::trim(&decode_entities(&raw)).to_string();
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn collapse(s: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| re(&format!("[{WS}]+"))).replace_all(s, " ").into_owned()
}

fn title_tag(html: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let m = RE.get_or_init(|| re(r"(?is)<title[^>]*>(.*?)</title>")).captures(html)?;
    let inner = m.get(1).map(|g| g.as_str()).filter(|s| !s.is_empty())?;
    let text = crate::js::trim(&decode_entities(&collapse(inner))).to_string();
    (!text.is_empty()).then_some(text)
}

fn link_tags(html: &str) -> Vec<&str> {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| re(r"(?i)<link\b[^>]*>")).find_iter(html).map(|m| m.as_str()).collect()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<String, Regex>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Mutex::default).lock().unwrap();
    let r = cache.entry(name.into()).or_insert_with(|| re(&format!(r"(?i)\b{name}[{WS}]*=[{WS}]*{}", attr_value())));
    r.captures(tag).as_ref().and_then(first_group)
}

/// `extractLinkHref`, a tag at a time so a rel and an href can't come from different tags.
fn link_href(html: &str, rels: &[&str]) -> Option<String> {
    for tag in link_tags(html) {
        let rel = attr(tag, "rel").unwrap_or_default().to_lowercase();
        if rel.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = rel.split(crate::js::is_space).filter(|t| !t.is_empty()).collect();
        let joined = tokens.join(" ");
        if !rels.contains(&joined.as_str()) && !tokens.iter().any(|t| rels.contains(t)) {
            continue;
        }
        if let Some(raw) = attr(tag, "href").filter(|r| !r.is_empty()) {
            return Some(crate::js::trim(&decode_entities(&raw)).to_string());
        }
    }
    None
}

fn absolute(href: Option<String>, base: &str) -> Option<String> {
    let href = href.filter(|h| !h.is_empty())?;
    url::Url::parse(base).ok()?.join(&href).ok().map(|u| u.to_string())
}

fn dimension(raw: Option<String>) -> Option<i64> {
    parse_int(&raw?, 10).filter(|n| *n > 0.0 && *n <= 20000.0).map(|n| n as i64)
}

/// `extractFavicon`: a touch icon first, since `/favicon.ico` is often 16px or an HTML 404.
fn favicon(html: &str, base: &str) -> Option<String> {
    let href = link_href(html, &["apple-touch-icon", "apple-touch-icon-precomposed"]).or_else(|| link_href(html, &["icon", "shortcut icon"])).or_else(|| link_href(html, &["mask-icon"]));
    absolute(href, base).or_else(|| url::Url::parse(base).ok().map(|u| format!("{}://{}/favicon.ico", u.scheme(), &u[url::Position::BeforeHost..url::Position::AfterPort])))
}

/// `sanitizeThemeColor`: only what can go straight into CSS.
fn theme_color(raw: Option<String>) -> Option<String> {
    static RES: OnceLock<[Regex; 4]> = OnceLock::new();
    let [hex, rgb, hsl, named] = RES.get_or_init(|| [re(r"(?i)^#[0-9a-f]{3,8}$"), re(&format!(r"(?i)^rgba?\([\d.{WS},%/]+\)$")), re(&format!(r"(?i)^hsla?\([\d.{WS},%/a-z]+\)$")), re(r"(?i)^[a-z]{3,20}$")]);
    let v = crate::js::trim(&raw?).to_string();
    if hex.is_match(&v) || rgb.is_match(&v) || hsl.is_match(&v) {
        return Some(v);
    }
    named.is_match(&v).then(|| v.to_lowercase())
}

fn oembed_href(html: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let ty = RE.get_or_init(|| re(&format!(r#"(?i)type[{WS}]*=[{WS}]*["']?application/json\+oembed"#)));
    link_tags(html).into_iter().filter(|t| ty.is_match(t)).find_map(|t| attr(t, "href").filter(|r| !r.is_empty()).map(|r| crate::js::trim(&decode_entities(&r)).to_string()))
}

/// `parsePageMetadata`, in the key order TS returns.
pub(crate) fn parse(html: &str, base: &str) -> Map<String, Value> {
    let m = |k: &str| meta(html, k);
    let title = m("og:title").or_else(|| m("twitter:title")).or_else(|| title_tag(html));
    let description = m("og:description").or_else(|| m("twitter:description")).or_else(|| m("description"));
    let image = absolute(m("og:image:secure_url").or_else(|| m("og:image:url")).or_else(|| m("og:image")).or_else(|| m("twitter:image")).or_else(|| m("twitter:image:src")), base);
    let mut out = Map::new();
    for (k, v) in [
        ("title", json!(title)),
        ("description", json!(description)),
        ("image", json!(image)),
        ("imageWidth", json!(dimension(m("og:image:width")))),
        ("imageHeight", json!(dimension(m("og:image:height")))),
        ("imageAlt", json!(m("og:image:alt").or_else(|| m("twitter:image:alt")))),
        ("siteName", json!(m("og:site_name").or_else(|| m("application-name")))),
        ("favicon", json!(favicon(html, base))),
        ("type", json!(m("og:type"))),
        ("themeColor", json!(theme_color(m("theme-color")))),
        ("oembedUrl", json!(absolute(oembed_href(html), base))),
        ("author", json!(m("article:author").or_else(|| m("author")))),
        ("publishedAt", json!(m("article:published_time").or_else(|| m("datePublished")))),
    ] {
        out.insert(k.into(), v);
    }
    out
}

/// `charsetFromContentType`. shortcut: of the charsets TextDecoder knows, only UTF-8 and
/// windows-1252 (with its latin1 labels) decode here; the rest read as UTF-8.
pub(crate) fn decode(bytes: &[u8], content_type: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let label = RE.get_or_init(|| re(r#"(?i)charset[\t\n\x0B\x0C\r ]*=[\t\n\x0B\x0C\r ]*["']?([A-Za-z0-9_-]+)"#)).captures(content_type).map(|c| c[1].to_lowercase());
    let latin = matches!(label.as_deref(), Some("windows-1252" | "latin1" | "iso-8859-1" | "iso8859-1" | "iso88591" | "iso_8859-1" | "l1" | "cp1252" | "x-cp1252" | "ascii" | "us-ascii" | "cp819" | "ibm819" | "csisolatin1" | "iso-ir-100" | "iso_8859-1:1987" | "ansi_x3.4-1968"));
    if !latin {
        let text = String::from_utf8_lossy(bytes);
        return text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
    }
    // windows-1252: latin1 but for 0x80-0x9f.
    const HIGH: [u32; 32] = [
        0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc,
        0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
    ];
    bytes.iter().map(|&b| if (0x80..0xa0).contains(&b) { char::from_u32(HIGH[usize::from(b - 0x80)]).unwrap_or('\u{fffd}') } else { char::from(b) }).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// Made by `scripts/server-parity/page-metadata-corpus.cjs` against the TS parser.
    #[test]
    fn matches_ts_page_by_page() {
        let cases: Value = serde_json::from_str(include_str!("page_metadata_corpus.json")).unwrap();
        let mut bad = Vec::new();
        for c in cases.as_array().unwrap() {
            let got = Value::Object(super::parse(c["html"].as_str().unwrap(), c["base"].as_str().unwrap()));
            if got != c["meta"] {
                bad.push(format!("{}\n  want {}\n  got  {}", c["html"], c["meta"], got));
            }
        }
        assert!(bad.is_empty(), "{} of {} differ:\n{}", bad.len(), cases.as_array().unwrap().len(), bad.join("\n"));
    }
}
