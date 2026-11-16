//! `@gryt/core`'s `links/preview.ts` and `links/providers.ts`: what a link
//! preview means, and the sites we know by name. Fetching is not here, the
//! same way it is not there — the two apps reach a server differently.

use serde::Deserialize;

/// The shape `GET /api/link-preview` answers with. Every field after
/// `favicon` is sent by a server new enough to send it, so a card drawn
/// against an old one still comes out right.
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
    /// The colour the page declares for itself, used when we know no brand.
    #[serde(rename = "themeColor", default)]
    pub theme_color: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(rename = "publishedAt", default)]
    pub published_at: Option<String>,
    /// What the page answered with, so a 404 can say so rather than guess.
    #[serde(default)]
    pub status: Option<i32>,
    /// The server's own copy of the picture, when it kept one.
    #[serde(rename = "imageId", default)]
    pub image_id: Option<String>,
    #[serde(rename = "faviconId", default)]
    pub favicon_id: Option<String>,
}

/// `[^\s<>[\](){}'"`,]` — what a URL may carry.
fn url_char(c: char) -> bool {
    !c.is_whitespace() && !"<>[](){}'\"`,".contains(c)
}

/// What a URL may not end on, so a sentence's full stop is not part of it.
fn trailing(c: char) -> bool {
    "<>[](){}'\"`,.:;!?)".contains(c)
}

/// The links in a message, minus the ones that are already something else: a
/// URL in backticks is being quoted rather than shared, and a Markdown image
/// is already drawn. Each one once, in the order they appear.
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

/// Fenced code, inline code and Markdown images taken out before the scan.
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

/// How much of a card a preview can fill. A wide image sits under the text, a
/// small one beside it, and no image takes no space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Large,
    Thumbnail,
    Text,
    Bare,
}

/// Wide enough, and landscape enough, to be a header rather than a thumbnail.
const LARGE_IMAGE_MIN_WIDTH: u32 = 400;
const LARGE_IMAGE_MIN_ASPECT: f32 = 1.2;

pub fn layout(data: &Preview) -> Layout {
    let has_text = data.title.is_some() || data.description.is_some();
    if data.image.is_none() {
        return if has_text { Layout::Text } else { Layout::Bare };
    }
    // Unknown dimensions count as large: a site that sets og:image and says
    // nothing about its size has almost always set a share card, and those
    // lose most by being shrunk.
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

/// Why a page gave us nothing, in words worth showing somebody. Only for
/// statuses that mean something to a reader: a 500 is the site's problem.
pub fn describe_failure(status: Option<i32>) -> Option<&'static str> {
    match status? {
        401 => Some("Sign-in only"),
        // Not "private": a 403 is as often a site refusing our fetcher as a
        // page somebody may not see.
        403 => Some("The site would not let us look"),
        404 | 410 => Some("Page not found"),
        429 => Some("The site is rate limiting us"),
        _ => None,
    }
}

/// The line under the title, where the path says something the title does not.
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
    /// Brands that are essentially black vanish on a dark card, so some carry
    /// a second colour for one.
    pub brand: u32,
    pub brand_dark: Option<u32>,
    pub hosts: &'static [&'static str],
    pub host_suffixes: &'static [&'static str],
}

include!("link_providers.rs");

/// The hostname without `www.`, or the input when that was not a URL.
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
    // A port is not part of the hostname.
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

/// The path segments of a URL, empty ones dropped.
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

/// Percent-decoding, for the article names Wikipedia puts in a path.
fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// The line a provider can read out of the path, if it knows how. Seven of
/// the seventy-three do.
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
                    (Some("pull"), Some(n)) => Some(format!("{repo} \u{b7} pull request #{n}")),
                    (Some("issues"), Some(n)) => Some(format!("{repo} \u{b7} issue #{n}")),
                    (Some("releases"), _) => Some(format!("{repo} \u{b7} releases")),
                    (Some("commit"), Some(n)) => {
                        Some(format!("{repo} \u{b7} commit {}", &n[..n.len().min(7)]))
                    }
                    _ => Some(repo),
                }
            }
        },
        "modrinth" => {
            let kind = match seg(0)? {
                "mod" => "Mod",
                "plugin" => "Plugin",
                "datapack" => "Data pack",
                "shader" => "Shader",
                "resourcepack" => "Resource pack",
                "modpack" => "Modpack",
                "user" => return seg(1).map(|u| format!("@{u}")),
                _ => return None,
            };
            seg(1).map(|slug| format!("{kind} \u{b7} {slug}"))
        }
        "reddit" => match seg(0)? {
            "r" => seg(1).map(|name| {
                if seg(2) == Some("comments") {
                    format!("r/{name} \u{b7} post")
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
        // The model's name out of `/models/1642496-old-vikings-jewelry-box`:
        // the number is an id that says nothing.
        "makerworld" => slug_name(&p, "models"),
        "printables" => slug_name(&p, "model"),
        "steam" => match (seg(0), seg(1), seg(2)) {
            (Some("app"), _, Some(name)) => Some(name.replace('_', " ")),
            (Some("app"), Some(id), None) => Some(format!("App {id}")),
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

/// The accent a card is drawn with: the brand where we know it, the colour the
/// page declared where we do not, and nothing for the app's own accent when
/// neither is on offer. This client is dark, so `brand_dark` wins where set.
pub fn accent(url: &str, theme_color: Option<&str>) -> Option<u32> {
    if let Some(p) = provider_for(url) {
        return Some(p.brand_dark.unwrap_or(p.brand));
    }
    theme_color.and_then(parse_hex)
}

/// `#rgb` and `#rrggbb`, which is what a page's `theme-color` carries.
fn parse_hex(colour: &str) -> Option<u32> {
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
        // By suffix.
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
    fn the_accent_is_the_brand_then_the_pages_own_colour() {
        // GitHub is near-black, so a dark card gets its lighter mark.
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
