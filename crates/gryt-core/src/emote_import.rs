#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Bttv,
    EmojiGg,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Bttv => "BetterTTV",
            Source::EmojiGg => "emoji.gg",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub source: Source,
    pub path: String,
    pub title: Option<&'static str>,
}

fn bttv_id(url: &str, kind: &str) -> Option<String> {
    let marker = format!("betterttv.com/{kind}/");
    let at = url.find(&marker)? + marker.len();
    let id: String = url[at..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    (20..=30).contains(&id.len()).then_some(id)
}

fn run_after(url: &str, marker: &str, ok: impl Fn(char) -> bool, len: std::ops::RangeInclusive<usize>) -> Option<String> {
    let at = url.find(marker)? + marker.len();
    let run: String = url[at..].chars().take_while(|c| ok(*c)).collect();
    len.contains(&run.len()).then_some(run)
}

fn twitch_channel(url: &str) -> Option<String> {
    run_after(url, "twitch.tv/", |c| c.is_ascii_alphanumeric() || c == '_', 3..=25)
}

// Newer BetterTTV accounts have short mixed-case ids, and their user pages need a BetterTTV sign-in.
fn bttv_signed_in_user(url: &str) -> bool {
    run_after(url, "betterttv.com/users/", |c| c.is_ascii_alphanumeric(), 8..=19).is_some()
}

fn emojigg_slug(url: &str, kind: &str, strict: bool) -> Option<String> {
    let marker = format!("emoji.gg/{kind}/");
    let at = url.find(&marker)? + marker.len();
    let slug: String = url[at..]
        .chars()
        .take_while(|c| {
            if strict {
                c.is_ascii_alphanumeric() || *c == '_' || *c == '-'
            } else {
                *c != '/' && *c != '?' && *c != '#'
            }
        })
        .collect();
    (!slug.is_empty()).then_some(slug)
}

pub fn listing_for(url: &str) -> Option<Listing> {
    if let Some(id) = bttv_id(url, "emotes") {
        return Some(Listing {
            source: Source::Bttv,
            path: format!("/api/emojis/bttv/emote/{id}"),
            title: Some("Single emote"),
        });
    }
    if let Some(id) = bttv_id(url, "users") {
        return Some(Listing {
            source: Source::Bttv,
            path: format!("/api/emojis/bttv/user/{id}"),
            title: None,
        });
    }
    if let Some(channel) = twitch_channel(url) {
        return Some(Listing {
            source: Source::Bttv,
            path: format!("/api/emojis/bttv/twitch/{channel}"),
            title: None,
        });
    }
    if let Some(slug) = emojigg_slug(url, "emoji", true) {
        return Some(Listing {
            source: Source::EmojiGg,
            path: format!("/api/emojis/emojigg/emoji/{slug}"),
            title: None,
        });
    }
    if let Some(slug) = emojigg_slug(url, "pack", true) {
        return Some(Listing {
            source: Source::EmojiGg,
            path: format!("/api/emojis/emojigg/pack/{slug}"),
            title: None,
        });
    }
    if let Some(name) = emojigg_slug(url, "user", false) {
        return Some(Listing {
            source: Source::EmojiGg,
            path: format!("/api/emojis/emojigg/user/{}", escape(&name)),
            title: None,
        });
    }
    None
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emote {
    pub id: String,
    pub code: String,
    pub image_type: String,
    pub animated: bool,
    pub preview_url: String,
    pub file_url: String,
}

const BTTV_CDN: &str = "https://cdn.betterttv.net/emote";

pub fn bttv_emote(raw: &serde_json::Value, base: &str) -> Option<Emote> {
    let id = raw.get("id")?.as_str()?.to_string();
    let code = raw.get("code")?.as_str()?.to_string();
    let image_type = raw
        .get("imageType")
        .and_then(|v| v.as_str())
        .unwrap_or("png")
        .to_string();
    let animated = raw
        .get("animated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| image_type.to_lowercase() == "gif");
    Some(Emote {
        preview_url: format!("{BTTV_CDN}/{id}/2x"),
        file_url: format!("{base}/api/emojis/bttv/file/{id}"),
        id,
        code,
        image_type,
        animated,
    })
}

pub fn emojigg_emote(raw: &serde_json::Value, base: &str) -> Option<Emote> {
    let id = raw.get("id")?.as_str()?.to_string();
    let code = raw.get("code")?.as_str()?.to_string();
    let url = raw.get("url")?.as_str()?.to_string();
    let image_type = raw
        .get("imageType")
        .and_then(|v| v.as_str())
        .unwrap_or("png")
        .to_string();
    let animated = raw
        .get("animated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| image_type == "gif");
    Some(Emote {
        file_url: format!("{base}/api/emojis/emojigg/file?url={}", escape(&url)),
        preview_url: url,
        id,
        code,
        image_type,
        animated,
    })
}

pub fn sanitize_name(code: &str) -> String {
    let folded: String = code
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '_' { ch } else { '_' })
        .collect();
    let mut out = String::with_capacity(folded.len());
    let mut run = false;
    for ch in folded.trim_matches('_').chars() {
        if ch == '_' {
            if run {
                continue;
            }
            run = true;
        } else {
            run = false;
        }
        out.push(ch);
    }
    if out.chars().count() < 2 {
        while out.chars().count() < 2 {
            out.push('_');
        }
        return out;
    }
    out.chars().take(32).collect()
}

pub fn free_name(name: &str, existing: &[String]) -> String {
    if !existing.iter().any(|n| n == name) {
        return name.to_string();
    }
    (2..).map(|n| {
        let tail = format!("_{n}");
        format!("{}{tail}", &name[..name.len().min(32 - tail.len())])
    })
    .find(|c| !existing.iter().any(|n| n == c))
    .expect("a free name")
}

pub fn prefer_animated<'a>(current: Option<&'a Emote>, candidate: &'a Emote) -> &'a Emote {
    match current {
        None => candidate,
        Some(current) if current.animated && !candidate.animated => current,
        Some(current) if !current.animated && candidate.animated => candidate,
        Some(current) => current,
    }
}

pub fn check_name(
    name: &str,
    existing: &[String],
    batch: &[String],
    self_at: usize,
) -> crate::emoji_files::NameCheck {
    use crate::emoji_files::NameCheck;
    if name.is_empty() {
        return NameCheck { error: Some("Name is required.".into()), warning: None };
    }
    if !crate::emoji_files::valid_name(name) {
        return NameCheck {
            error: Some("2-32 letters (case-sensitive), numbers, or underscores.".into()),
            warning: None,
        };
    }
    for (i, other) in batch.iter().enumerate() {
        if i != self_at && other == name {
            return NameCheck {
                error: None,
                warning: Some("Duplicate name \u{2014} the animated one is imported.".into()),
            };
        }
    }
    if existing.iter().any(|n| n == name) {
        return NameCheck {
            error: None,
            warning: Some("Replaces old".into()),
        };
    }
    NameCheck::default()
}

pub const UNRECOGNISED: &str =
    "Link not recognised. Paste a Twitch channel, a BetterTTV user or emote, or an emoji.gg user, pack or emoji.";
pub const SIGNED_IN_ONLY: &str =
    "BetterTTV only shows this user page to people signed in to BetterTTV. Paste the channel's Twitch link instead, like twitch.tv/forsen.";
pub const SOURCES: &str = "A Twitch channel (its BetterTTV emotes), a BetterTTV user or emote, or an emoji.gg user, pack or emoji.";
pub const LINK_PLACEHOLDER: &str = "https://twitch.tv/... or https://emoji.gg/pack/...";

// Why a link that `listing_for` turned down can't be used.
pub fn problem_for(url: &str) -> &'static str {
    if bttv_signed_in_user(url) { SIGNED_IN_ONLY } else { UNRECOGNISED }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_gets_the_next_free_number() {
        let have = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(free_name("christmas", &have(&["cat"])), "christmas");
        assert_eq!(free_name("christmas", &have(&["christmas", "christmas_2"])), "christmas_3");
        let long = "a".repeat(32);
        assert_eq!(free_name(&long, &have(&[&long])), format!("{}_2", "a".repeat(30)));
    }

    const ID: &str = "5f1b0186cf6d2144653d2970";

    #[test]
    fn a_betterttv_link_is_told_apart_from_a_user_and_an_emote() {
        let emote = listing_for(&format!("https://betterttv.com/emotes/{ID}")).expect("an emote");
        assert_eq!(emote.source, Source::Bttv);
        assert_eq!(emote.path, format!("/api/emojis/bttv/emote/{ID}"));
        assert_eq!(emote.title, Some("Single emote"));

        let user = listing_for(&format!("https://betterttv.com/users/{ID}")).expect("a user");
        assert_eq!(user.path, format!("/api/emojis/bttv/user/{ID}"));
        assert_eq!(user.title, None);

        assert_eq!(listing_for("https://betterttv.com/users/abc"), None, "too short");
    }

    #[test]
    fn the_narrow_emoji_gg_patterns_come_before_user() {
        let emoji = listing_for("https://emoji.gg/emoji/1234-cat").expect("an emoji");
        assert_eq!(emoji.source, Source::EmojiGg);
        assert_eq!(emoji.path, "/api/emojis/emojigg/emoji/1234-cat");
        assert_eq!(
            listing_for("https://emoji.gg/pack/99-blobs").expect("a pack").path,
            "/api/emojis/emojigg/pack/99-blobs"
        );
        assert_eq!(
            listing_for("https://emoji.gg/user/Some One").expect("a user").path,
            "/api/emojis/emojigg/user/Some%20One"
        );
    }

    #[test]
    fn a_twitch_channel_asks_for_its_betterttv_emotes() {
        let l = listing_for("https://www.twitch.tv/forsen?x=1").expect("a channel");
        assert_eq!((l.source, l.path.as_str()), (Source::Bttv, "/api/emojis/bttv/twitch/forsen"));
        assert_eq!(listing_for("https://twitch.tv/ab"), None, "too short");
        assert_eq!(listing_for(&format!("https://twitch.tv/{}", "a".repeat(26))), None, "too long");
    }

    #[test]
    fn a_new_style_betterttv_user_says_why_it_cannot_be_read() {
        let url = "https://betterttv.com/users/AbC12xyZ9";
        assert_eq!(listing_for(url), None);
        assert_eq!(problem_for(url), SIGNED_IN_ONLY);
        assert_eq!(problem_for("https://example.com"), UNRECOGNISED);
    }

    #[test]
    fn anything_else_is_not_a_link_we_know() {
        assert_eq!(listing_for("https://example.com/emotes/x"), None);
        assert_eq!(listing_for(""), None);
    }

    #[test]
    fn a_code_becomes_a_shortcode() {
        assert_eq!(sanitize_name("peepoHappy"), "peepoHappy");
        assert_eq!(sanitize_name("peepo Happy!"), "peepo_Happy");
        assert_eq!(sanitize_name("!!"), "__");
        assert_eq!(sanitize_name(&"x".repeat(40)).len(), 32);
    }

    #[test]
    fn the_animated_one_wins_a_name() {
        let still = Emote {
            id: "a".into(),
            code: "cat".into(),
            image_type: "png".into(),
            animated: false,
            preview_url: String::new(),
            file_url: String::new(),
        };
        let moving = Emote { id: "b".into(), animated: true, ..still.clone() };
        assert_eq!(prefer_animated(None, &still).id, "a");
        assert_eq!(prefer_animated(Some(&still), &moving).id, "b");
        assert_eq!(prefer_animated(Some(&moving), &still).id, "b");
        let other = Emote { id: "c".into(), ..still.clone() };
        assert_eq!(prefer_animated(Some(&still), &other).id, "a");
    }

    #[test]
    fn a_bttv_row_gets_its_cdn_preview_and_our_download() {
        let raw = serde_json::json!({ "id": "abc", "code": "peepo", "imageType": "gif" });
        let e = bttv_emote(&raw, "http://127.0.0.1:5099").expect("an emote");
        assert!(e.animated, "the type says so where the flag is missing");
        assert_eq!(e.preview_url, "https://cdn.betterttv.net/emote/abc/2x");
        assert_eq!(e.file_url, "http://127.0.0.1:5099/api/emojis/bttv/file/abc");
        assert_eq!(bttv_emote(&serde_json::json!({ "id": "a" }), ""), None);
    }

    #[test]
    fn an_emoji_gg_row_downloads_through_us_by_url() {
        let raw = serde_json::json!({
            "id": "1", "code": "cat", "url": "https://emoji.gg/a b.png"
        });
        let e = emojigg_emote(&raw, "http://x").expect("an emote");
        assert_eq!(e.preview_url, "https://emoji.gg/a b.png");
        assert_eq!(
            e.file_url,
            "http://x/api/emojis/emojigg/file?url=https%3A%2F%2Femoji.gg%2Fa%20b.png"
        );
        assert!(!e.animated);
    }

    #[test]
    fn a_duplicate_here_says_the_animated_one_is_imported() {
        let batch = vec!["cat".to_string(), "cat".to_string()];
        let w = check_name("cat", &[], &batch, 0).warning.expect("a warning");
        assert!(w.starts_with("Duplicate name"));
        assert!(w.ends_with("the animated one is imported."));
    }
}
