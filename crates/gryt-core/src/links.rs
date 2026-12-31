use crate::lang::tr;
use crate::trf;
use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TwitchInfo {
    pub login: String,
    pub name: String,
    pub live: bool,
    pub missing: bool,
    pub title: Option<String>,
    pub game: Option<String>,
    pub viewers: Option<u64>,
    pub started_at: Option<String>,
    pub bio: Option<String>,
    pub colour: Option<String>,
    pub followers: Option<u64>,
    pub last_game: Option<String>,
    pub last_streamed_at: Option<String>,
    pub avatar_id: Option<String>,
    pub banner_id: Option<String>,
    pub thumbnail_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Preview {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(rename = "imageWidth", default)]
    pub image_width: Option<u32>,
    #[serde(rename = "imageHeight", default)]
    pub image_height: Option<u32>,
    #[serde(rename = "siteName", default)]
    pub site_name: Option<String>,
    #[serde(default)]
    pub favicon: Option<String>,
    #[serde(rename = "imageAlt", default)]
    pub image_alt: Option<String>,
    #[serde(rename = "themeColor", default)]
    pub theme_color: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(rename = "publishedAt", default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub status: Option<i32>,
    #[serde(rename = "imageId", default)]
    pub image_id: Option<String>,
    #[serde(rename = "faviconId", default)]
    pub favicon_id: Option<String>,
    #[serde(default)]
    pub twitch: Option<TwitchInfo>,
    #[serde(rename = "imagePalette", default, deserialize_with = "palette")]
    pub image_palette: Vec<PalettePoint>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PalettePoint {
    pub x: f32,
    pub y: f32,
    pub colour: u32,
}

pub const PALETTE_MAX: usize = 7;

pub(crate) fn palette<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PalettePoint>, D::Error> {
    Ok(read_palette(&serde_json::Value::deserialize(d)?))
}

pub fn read_palette(value: &serde_json::Value) -> Vec<PalettePoint> {
    read_palette_up_to(value, PALETTE_MAX)
}

pub fn read_palette_up_to(value: &serde_json::Value, max: usize) -> Vec<PalettePoint> {
    let Some(points) = value.as_array() else { return Vec::new() };
    let at = |p: &serde_json::Value, k: &str| p.get(k)?.as_f64().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0) as f32);
    points
        .iter()
        .filter_map(|p| Some(PalettePoint { x: at(p, "x")?, y: at(p, "y")?, colour: parse_hex(p.get("color")?.as_str()?)? }))
        .take(max)
        .collect()
}

pub fn safe_href(href: &str) -> bool {
    let Some((scheme, _)) = href.trim().split_once(':') else { return false };
    matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https" | "mailto")
}

fn host_of(s: &str) -> Option<String> {
    let s = s.trim();
    let url = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
    let host = crate::md_image::parse(&url)?.host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    host.contains('.').then_some(host)
}

// True when a link's text reads as a web address on another host than where it goes.
pub fn hides_target(label: &str, href: &str) -> bool {
    if label.trim().contains(char::is_whitespace) {
        return false;
    }
    match (host_of(label), host_of(href)) {
        (Some(shown), Some(real)) => shown != real,
        _ => false,
    }
}

fn url_char(c: char) -> bool {
    !c.is_whitespace() && !"<>[](){}'\"`,".contains(c)
}

fn trailing(c: char) -> bool {
    "<>[](){}'\"`,.:;!?)".contains(c)
}

pub fn extract_urls(text: &str) -> Vec<String> {
    let cleaned = strip(text);
    let mut out: Vec<String> = Vec::new();
    let bytes = cleaned.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &cleaned[i..];
        let scheme = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            i += 1;
            while i < bytes.len() && !cleaned.is_char_boundary(i) {
                i += 1;
            }
            continue;
        };
        let mut end = scheme;
        while end < rest.len() {
            let c = rest[end..].chars().next().expect("in bounds");
            if !url_char(c) {
                break;
            }
            end += c.len_utf8();
        }
        while end > scheme {
            let last = rest[..end].chars().next_back().expect("non-empty");
            if trailing(last) {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        if end > scheme {
            let found = rest[..end].to_string();
            if !out.contains(&found) {
                out.push(found);
            }
        }
        i += end.max(1);
    }
    out
}

pub fn link_only(body: &str) -> bool {
    let urls = extract_urls(body);
    urls.len() == 1 && body.trim().trim_start_matches('<').trim_end_matches('>') == urls[0]
}

// A lone server invite or theme is drawn as its card, without the address above it.
pub fn card_only(body: &str) -> bool {
    link_only(body) && extract_urls(body).first().is_some_and(|u| crate::add_server::posted_invite(u).is_some() || crate::theme::library::is_theme_link(u))
}

// A page that is only there to show one gif.
pub fn is_gif(url: &str) -> bool {
    let host = hostname_of(url).to_lowercase();
    let path = url.split_once("://").and_then(|(_, rest)| rest.split_once('/')).map_or("", |(_, path)| path);
    match host.trim_start_matches("www.") {
        "tenor.com" => path.split(['?', '#']).next().unwrap_or("").split('/').any(|part| part == "view") && !path.ends_with("view/"),
        "giphy.com" | "klipy.com" => path.strip_prefix("gifs/").is_some_and(|name| !name.is_empty()),
        _ => false,
    }
}

fn strip(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("```") {
            match after.find("```") {
                Some(end) => {
                    rest = &after[end + 3..];
                    continue;
                }
                None => break,
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if end > 0 {
                    rest = &after[end + 1..];
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix("![") {
            if let Some(close) = after.find("](") {
                if let Some(end) = after[close + 2..].find(')') {
                    rest = &after[close + 2 + end + 1..];
                    continue;
                }
            }
        }
        let c = rest.chars().next().expect("not empty");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Large,
    Thumbnail,
    Text,
    Bare,
}

const LARGE_IMAGE_MIN_WIDTH: u32 = 400;
const LARGE_IMAGE_MIN_ASPECT: f32 = 1.2;

pub fn layout(data: &Preview) -> Layout {
    let has_text = data.title.is_some() || data.description.is_some();
    if data.image.is_none() {
        return if has_text { Layout::Text } else { Layout::Bare };
    }
    let (Some(w), Some(h)) = (data.image_width, data.image_height) else {
        return Layout::Large;
    };
    if w == 0 || h == 0 {
        return Layout::Large;
    }
    if w >= LARGE_IMAGE_MIN_WIDTH && w as f32 / h as f32 >= LARGE_IMAGE_MIN_ASPECT {
        return Layout::Large;
    }
    if has_text {
        Layout::Thumbnail
    } else {
        Layout::Large
    }
}

pub fn describe_failure(status: Option<i32>) -> Option<&'static str> {
    match status? {
        401 => Some(tr("Sign-in only")),
        403 => Some(tr("The site would not let us look")),
        404 | 410 => Some(tr("Page not found")),
        429 => Some(tr("The site is rate limiting us")),
        _ => None,
    }
}

pub fn card_subtitle(title: Option<&str>, detail: Option<&str>) -> Option<String> {
    let (title, detail) = (title?, detail?);
    if detail.is_empty() || title.is_empty() {
        return None;
    }
    if title.to_lowercase().contains(&detail.to_lowercase()) {
        None
    } else {
        Some(detail.to_string())
    }
}

pub struct Provider {
    pub id: &'static str,
    pub label: &'static str,
    pub brand: u32,
    pub brand_dark: Option<u32>,
    pub hosts: &'static [&'static str],
    pub host_suffixes: &'static [&'static str],
}

include!("link_providers.rs");

pub fn hostname_of(url: &str) -> String {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => return url.to_string(),
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

pub fn provider_for(url: &str) -> Option<&'static Provider> {
    let host = hostname_of(url).to_lowercase();
    if let Some(exact) = PROVIDERS.iter().find(|p| p.hosts.contains(&host.as_str())) {
        return Some(exact);
    }
    PROVIDERS
        .iter()
        .find(|p| p.host_suffixes.iter().any(|s| host.ends_with(s)))
}

fn segments(url: &str) -> Vec<String> {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => return Vec::new(),
    };
    let path = match rest.find('/') {
        Some(at) => &rest[at + 1..],
        None => return Vec::new(),
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(decode)
        .collect()
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

pub fn provider_detail(url: &str) -> Option<String> {
    let p = segments(url);
    let seg = |n: usize| p.get(n).map(String::as_str);
    match provider_for(url)?.id {
        "github" => match p.len() {
            0 => None,
            1 => Some(format!("@{}", p[0])),
            _ => {
                let repo = format!("{}/{}", p[0], p[1]);
                match (seg(2), seg(3)) {
                    (Some("pull"), Some(n)) => Some(trf!("{repo} \u{b7} pull request #{number}", repo, number = n)),
                    (Some("issues"), Some(n)) => Some(trf!("{repo} \u{b7} issue #{number}", repo, number = n)),
                    (Some("releases"), _) => Some(trf!("{repo} \u{b7} releases", repo)),
                    (Some("commit"), Some(n)) => {
                        Some(trf!("{repo} \u{b7} commit {id}", repo, id = n.chars().take(7).collect::<String>()))
                    }
                    _ => Some(repo),
                }
            }
        },
        "modrinth" => {
            let kind = match seg(0)? {
                "mod" => tr("Mod"),
                "plugin" => tr("Plugin"),
                "datapack" => tr("Data pack"),
                "shader" => tr("Shader"),
                "resourcepack" => tr("Resource pack"),
                "modpack" => tr("Modpack"),
                "user" => return seg(1).map(|u| format!("@{u}")),
                _ => return None,
            };
            seg(1).map(|slug| format!("{kind} \u{b7} {slug}"))
        }
        "reddit" => match seg(0)? {
            "r" => seg(1).map(|name| {
                if seg(2) == Some("comments") {
                    trf!("r/{name} \u{b7} post", name)
                } else {
                    format!("r/{name}")
                }
            }),
            "u" | "user" => seg(1).map(|name| format!("u/{name}")),
            _ => None,
        },
        "npm" => {
            if seg(0)? != "package" {
                return None;
            }
            let name = seg(1)?;
            match (name.starts_with('@'), seg(2)) {
                (true, Some(rest)) => Some(format!("{name}/{rest}")),
                _ => Some(name.to_string()),
            }
        }
        "wikipedia" => {
            let at = p.iter().position(|s| s == "wiki")?;
            p.get(at + 1).map(|a| a.replace('_', " "))
        }
        "makerworld" => slug_name(&p, "models"),
        "printables" => slug_name(&p, "model"),
        "steam" => match (seg(0), seg(1), seg(2)) {
            (Some("app"), _, Some(name)) => Some(name.replace('_', " ")),
            (Some("app"), Some(id), None) => Some(trf!("App {id}", id)),
            _ => None,
        },
        _ => None,
    }
}

fn slug_name(p: &[String], after: &str) -> Option<String> {
    let at = p.iter().position(|s| s == after)?;
    let slug = p.get(at + 1)?;
    let name = slug
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches('-')
        .replace('-', " ");
    let name = name.trim().to_string();
    (!name.is_empty()).then_some(name)
}

pub fn accent(url: &str, theme_color: Option<&str>) -> Option<u32> {
    if let Some(p) = provider_for(url) {
        return Some(p.brand_dark.unwrap_or(p.brand));
    }
    theme_color.and_then(parse_hex)
}

pub fn parse_hex(colour: &str) -> Option<u32> {
    let hex = colour.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            Some((r * 0x11) << 16 | (g * 0x11) << 8 | (b * 0x11))
        }
        6 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gryts_own_page_makes_a_card() {
        assert!(card_only("https://gryt.chat/invite?host=a.gryt.host&code=x"));
        assert!(!card_only("come here https://gryt.chat/invite?host=a.gryt.host&code=x"));
        assert!(!card_only("https://evil.example/invite?host=a.gryt.host&code=x"));
        assert!(!card_only("https://gryt.chat/invite"));
    }

    #[test]
    fn a_gif_page_is_told_from_the_rest_of_its_site() {
        for url in ["https://tenor.com/view/owl-gif-512", "https://www.tenor.com/nb/view/owl-gif-512", "https://giphy.com/gifs/owl-3o7", "https://klipy.com/gifs/owl"] {
            assert!(is_gif(url), "{url}");
        }
        for url in ["https://tenor.com/", "https://tenor.com/search/view-gifs", "https://giphy.com/gifs/", "https://tenor.com.example/view/owl", "https://example.com/view/owl"] {
            assert!(!is_gif(url), "{url}");
        }
    }

    #[test]
    fn a_palette_keeps_what_it_can_read() {
        let card: Preview = serde_json::from_str(r##"{"imagePalette": [
            {"x": 0.5, "y": 2, "color": "#a1b2c3"},
            {"x": -1, "y": 0.25, "color": "#fff"},
            {"x": 0.1, "y": 0.1, "color": "red"},
            {"x": "0.1", "y": 0.1, "color": "#000000"},
            {"y": 0.1, "color": "#000000"},
            {"x": 0.3, "y": 0.3, "color": "#12345"}
        ]}"##).expect("parses");
        assert_eq!(card.image_palette, vec![
            PalettePoint { x: 0.5, y: 1.0, colour: 0xa1b2c3 },
            PalettePoint { x: 0.0, y: 0.25, colour: 0xffffff },
        ]);
        let many: Vec<_> = (0..10).map(|i| serde_json::json!({"x": 0.1, "y": 0.1, "color": format!("#00000{i}")})).collect();
        assert_eq!(read_palette(&serde_json::Value::Array(many)).len(), PALETTE_MAX);
    }

    #[test]
    fn a_card_without_a_readable_palette_still_parses() {
        for body in [r#"{"title": "A"}"#, r#"{"title": "A", "imagePalette": null}"#, r#"{"title": "A", "imagePalette": "oops"}"#, r#"{"title": "A", "imagePalette": {"x": 1}}"#] {
            let card: Preview = serde_json::from_str(body).expect(body);
            assert_eq!(card.title.as_deref(), Some("A"));
            assert!(card.image_palette.is_empty(), "{body}");
        }
    }

    #[test]
    fn a_link_whose_text_names_another_host_is_caught() {
        assert!(hides_target("https://gryt.chat/download", "https://evil.example/x.exe"));
        assert!(hides_target("gryt.chat", "https://gryt.chat.evil.example/"));
        assert!(!hides_target("https://gryt.chat/a", "https://gryt.chat/b"));
        assert!(!hides_target("www.gryt.chat", "https://gryt.chat/"));
        assert!(!hides_target("click here", "https://evil.example/"));
        assert!(!hides_target("docs", "https://docs.gryt.chat/"));
    }

    #[test]
    fn only_web_and_mail_links_open() {
        for ok in ["https://gryt.chat", "HTTP://x.y", "mailto:a@b.c", " https://x.y"] {
            assert!(safe_href(ok), "{ok}");
        }
        for bad in ["file:///etc/passwd", "smb://host/share", "blur:0", "channel:abc", "javascript:alert(1)", "gryt://join/x", "x-apple.systempreferences:a", "", "relative/path"] {
            assert!(!safe_href(bad), "{bad}");
        }
    }

    fn preview(fields: Preview) -> Preview {
        fields
    }

    #[test]
    fn finds_the_links_in_a_message_once_each() {
        assert_eq!(
            extract_urls("see https://gryt.chat and https://example.com/x"),
            vec!["https://gryt.chat", "https://example.com/x"]
        );
        assert_eq!(
            extract_urls("https://a.example https://a.example"),
            vec!["https://a.example"]
        );
    }

    #[test]
    fn leaves_quoted_and_already_drawn_links_alone() {
        assert!(extract_urls("run `curl https://a.example` first").is_empty());
        assert!(extract_urls("```\nhttps://a.example\n```").is_empty());
        assert!(extract_urls("![alt](https://a.example/i.png)").is_empty());
    }

    #[test]
    fn does_not_swallow_the_punctuation_a_sentence_ends_on() {
        assert_eq!(
            extract_urls("look at https://gryt.chat."),
            vec!["https://gryt.chat"]
        );
    }

    #[test]
    fn has_nothing_to_say_about_a_message_with_no_text() {
        assert!(extract_urls("").is_empty());
    }

    #[test]
    fn picks_a_layout_from_what_the_page_returned() {
        let big = preview(Preview {
            title: Some("A".into()),
            image: Some("i".into()),
            image_width: Some(1200),
            image_height: Some(630),
            ..Default::default()
        });
        assert_eq!(layout(&big), Layout::Large);

        let square = preview(Preview {
            title: Some("A".into()),
            image: Some("i".into()),
            image_width: Some(400),
            image_height: Some(400),
            ..Default::default()
        });
        assert_eq!(layout(&square), Layout::Thumbnail);

        let unsized_ = preview(Preview {
            title: Some("A".into()),
            image: Some("i".into()),
            ..Default::default()
        });
        assert_eq!(layout(&unsized_), Layout::Large);

        assert_eq!(
            layout(&Preview { title: Some("A".into()), ..Default::default() }),
            Layout::Text
        );
        assert_eq!(layout(&Preview::default()), Layout::Bare);
    }

    #[test]
    fn says_why_a_page_gave_nothing_only_when_it_means_something() {
        assert_eq!(describe_failure(Some(404)), Some("Page not found"));
        assert_eq!(describe_failure(Some(401)), Some("Sign-in only"));
        assert_eq!(describe_failure(Some(500)), None);
        assert_eq!(describe_failure(None), None);
    }

    #[test]
    fn the_subtitle_drops_what_the_title_already_says() {
        assert_eq!(card_subtitle(Some("WebRTC"), Some("WebRTC")), None);
        assert_eq!(
            card_subtitle(Some("Fix the thing"), Some("Gryt-chat/client")),
            Some("Gryt-chat/client".to_string())
        );
    }

    #[test]
    fn knows_the_sites_it_knows() {
        assert_eq!(provider_for("https://github.com/a/b").map(|p| p.id), Some("github"));
        assert_eq!(provider_for("https://www.reddit.com/r/x").map(|p| p.id), Some("reddit"));
        assert_eq!(provider_for("https://no.wikipedia.org/wiki/X").map(|p| p.id), Some("wikipedia"));
        assert_eq!(provider_for("https://example.com").map(|p| p.id), None);
    }

    #[test]
    fn reads_a_line_out_of_the_path_where_it_can() {
        assert_eq!(
            provider_detail("https://github.com/Gryt-chat/client/pull/42").as_deref(),
            Some("Gryt-chat/client \u{b7} pull request #42")
        );
        assert_eq!(
            provider_detail("https://github.com/Gryt-chat").as_deref(),
            Some("@Gryt-chat")
        );
        assert_eq!(
            provider_detail("https://www.reddit.com/r/rust/comments/abc").as_deref(),
            Some("r/rust \u{b7} post")
        );
        assert_eq!(
            provider_detail("https://en.wikipedia.org/wiki/WebRTC").as_deref(),
            Some("WebRTC")
        );
        assert_eq!(
            provider_detail("https://en.wikipedia.org/wiki/Old_Norse").as_deref(),
            Some("Old Norse")
        );
        assert_eq!(
            provider_detail("https://makerworld.com/en/models/1642496-old-vikings-jewelry-box")
                .as_deref(),
            Some("old vikings jewelry box")
        );
        assert_eq!(provider_detail("https://example.com/a"), None);
    }

    #[test]
    fn survives_paths_that_are_not_ascii() {
        assert_eq!(decode("%a\u{e9}x"), "%a\u{e9}x");
        assert_eq!(decode("%\u{e9}"), "%\u{e9}");
        assert_eq!(decode("%41%c3%a9"), "A\u{e9}");
        assert_eq!(
            provider_detail("https://github.com/a/b/commit/\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}").as_deref(),
            Some("a/b \u{b7} commit \u{e9}\u{e9}\u{e9}\u{e9}\u{e9}")
        );
        assert_eq!(
            provider_detail("https://github.com/a/b/commit/%a\u{e9}").as_deref(),
            Some("a/b \u{b7} commit %a\u{e9}")
        );
    }

    #[test]
    fn the_accent_is_the_brand_then_the_pages_own_colour() {
        assert_eq!(accent("https://github.com/a", None), Some(0x8B949E));
        assert_eq!(accent("https://gitlab.com/a", None), Some(0xFC6D26));
        assert_eq!(accent("https://example.com", Some("#1b76c4")), Some(0x1B76C4));
        assert_eq!(accent("https://example.com", Some("#abc")), Some(0xAABBCC));
        assert_eq!(accent("https://example.com", None), None);
    }

    #[test]
    fn the_hostname_drops_www_and_the_port() {
        assert_eq!(hostname_of("https://www.reddit.com/r/x"), "reddit.com");
        assert_eq!(hostname_of("http://127.0.0.1:5099/a"), "127.0.0.1");
        assert_eq!(hostname_of("not a url"), "not a url");
    }
}
