use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use serde_json::{Map, Value, json};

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

fn meta(html: &str, key: &str) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<String, [Regex; 2]>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Mutex::default).lock().unwrap();
    let [a, b] = cache.entry(key.to_string()).or_insert_with(|| {
        let k = regex::escape(key);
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

fn favicon(html: &str, base: &str) -> Option<String> {
    let href = link_href(html, &["apple-touch-icon", "apple-touch-icon-precomposed"]).or_else(|| link_href(html, &["icon", "shortcut icon"])).or_else(|| link_href(html, &["mask-icon"]));
    absolute(href, base).or_else(|| url::Url::parse(base).ok().map(|u| format!("{}://{}/favicon.ico", u.scheme(), &u[url::Position::BeforeHost..url::Position::AfterPort])))
}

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

pub(crate) fn decode(bytes: &[u8], content_type: &str) -> String {
    static RES: OnceLock<[Regex; 2]> = OnceLock::new();
    let [header, tag] = RES.get_or_init(|| {
        let label = r#"charset[\t\n\x0B\x0C\r ]*=[\t\n\x0B\x0C\r ]*["']?([A-Za-z0-9_:.-]+)"#;
        [re(&format!("(?i){label}")), re(&format!(r"(?i)<meta\b[^>]*?{label}"))]
    });
    let label = |r: &Regex, s: &str| r.captures(s).and_then(|c| encoding_rs::Encoding::for_label(c[1].as_bytes()));
    let from_header = label(header, content_type).filter(|e| *e != encoding_rs::REPLACEMENT);
    // A <meta> naming UTF-16 or a replacement label means UTF-8, as the HTML prescan has it.
    let from_tag = || label(tag, &String::from_utf8_lossy(bytes)).map(|e| e.output_encoding());
    from_header.or_else(from_tag).unwrap_or(encoding_rs::UTF_8).decode(bytes).0.into_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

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

    #[test]
    fn pages_decode_in_their_own_charset() {
        let sjis = [b"<title>".as_slice(), &[0x93, 0xfa, 0x96, 0x7b, 0x8c, 0xea, 0x82, 0xcc, 0x83, 0x79, 0x81, 0x5b, 0x83, 0x57], b"</title>"].concat();
        assert_eq!(super::decode(&sjis, "text/html; charset=Shift_JIS"), "<title>日本語のページ</title>");
        let koi8 = [b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=koi8-r\"><title>".as_slice(), &[0xf0, 0xd2, 0xc9, 0xd7, 0xc5, 0xd4, 0x2c, 0x20, 0xcd, 0xc9, 0xd2], b"</title>"].concat();
        assert!(super::decode(&koi8, "text/html").ends_with("<title>Привет, мир</title>"));
        let tagged = [b"<meta charset='shift_jis'><title>".as_slice(), &[0x93, 0xfa, 0x96, 0x7b], b"</title>"].concat();
        assert!(super::decode(&tagged, "text/html").ends_with("<title>日本</title>"));
        assert_eq!(super::decode(&[0x93, 0xfa], "text/html; charset=utf-8"), "\u{fffd}\u{fffd}");
        assert_eq!(super::decode(b"\xef\xbb\xbfcaf\xc3\xa9", "text/html"), "café");
        assert_eq!(super::decode(b"caf\xe9 \x93q\x94", "text/html; charset=iso-8859-1"), "café “q”");
        assert_eq!(super::decode(b"<meta charset=nonsense>caf\xc3\xa9", "text/html; charset=bogus"), "<meta charset=nonsense>café");
    }
}
