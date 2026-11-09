//! `embedUtils.ts`: what an embeddable URL is, and which site it belongs to.
//!
//! This is the half that decides. What gets drawn for each kind is the
//! client's; most of them are iframes, which GPUI has no answer for, but the
//! kind still matters because a third-party embed is held behind a consent
//! card whether or not it can be drawn afterwards.

use crate::links::hostname_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Embed {
    Image,
    Video,
    Audio,
    YouTube,
    Vimeo,
    Twitch,
    SoundCloud,
    Spotify,
    TikTok,
    Instagram,
    X,
    Link,
}

/// `new URL(url).hostname.replace(/^www\./, "").toLowerCase()`.
fn host(url: &str) -> String {
    hostname_of(url).to_lowercase()
}

/// The path, without the query or the fragment. A URL with no scheme has no
/// path here, the way `new URL` would refuse it outright.
fn path(url: &str) -> &str {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => return "",
    };
    let rest = match rest.find(['/', '?', '#']) {
        Some(at) if rest.as_bytes()[at] == b'/' => &rest[at..],
        _ => return "",
    };
    rest.split(['?', '#']).next().unwrap_or("")
}

/// `pathname.split("/").filter(Boolean)`.
fn parts(url: &str) -> Vec<&str> {
    path(url).split('/').filter(|p| !p.is_empty()).collect()
}

/// `searchParams.get(key)`, without the percent-decoding nothing here needs.
fn param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let query = url.split_once('?')?.1.split('#').next().unwrap_or("");
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key && !v.is_empty()).then_some(v)
    })
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// The last extension on the path, which is what the three regexes match. The
/// query is ignored because they allow one after the extension.
fn extension(url: &str) -> String {
    let path = path(url);
    let last = path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => String::new(),
    }
}

const IMAGE_EXT: [&str; 8] = ["jpg", "jpeg", "png", "gif", "webp", "svg", "bmp", "avif"];
const VIDEO_EXT: [&str; 4] = ["mp4", "webm", "mov", "ogv"];
const AUDIO_EXT: [&str; 7] = ["mp3", "wav", "ogg", "flac", "aac", "m4a", "opus"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Twitch {
    Channel(String),
    Video(String),
    Clip(String),
}

/// Paths on twitch.tv that are the site rather than somebody's channel.
const NOT_A_CHANNEL: [&str; 8] = [
    "directory",
    "downloads",
    "jobs",
    "login",
    "p",
    "search",
    "settings",
    "signup",
];

pub fn twitch(url: &str) -> Option<Twitch> {
    let host = host(url);
    let parts = parts(url);
    if host == "clips.twitch.tv" {
        return parts.first().map(|slug| Twitch::Clip(slug.to_string()));
    }
    if host != "twitch.tv" {
        return None;
    }
    let first = *parts.first()?;
    if first == "videos" {
        let id = *parts.get(1)?;
        return digits(id).then(|| Twitch::Video(format!("v{id}")));
    }
    if let Some(at) = parts.iter().position(|p| *p == "clip") {
        return parts.get(at + 1).map(|slug| Twitch::Clip(slug.to_string()));
    }
    (!NOT_A_CHANNEL.contains(&first)).then(|| Twitch::Channel(first.to_string()))
}

pub fn youtube(url: &str) -> Option<String> {
    let host = host(url);
    let parts = parts(url);
    if host == "youtu.be" {
        return parts.first().map(|id| id.to_string());
    }
    if !["youtube.com", "m.youtube.com", "music.youtube.com"].contains(&host.as_str()) {
        return None;
    }
    if let Some(v) = param(url, "v") {
        return Some(v.to_string());
    }
    let at = parts.iter().position(|p| *p == "shorts" || *p == "embed")?;
    parts.get(at + 1).map(|id| id.to_string())
}

pub fn vimeo(url: &str) -> Option<String> {
    let host = host(url);
    let parts = parts(url);
    if host == "vimeo.com" {
        let id = *parts.first()?;
        return digits(id).then(|| id.to_string());
    }
    if host == "player.vimeo.com" && parts.first() == Some(&"video") {
        let id = *parts.get(1)?;
        return digits(id).then(|| id.to_string());
    }
    None
}

pub fn soundcloud(url: &str) -> bool {
    matches!(host(url).as_str(), "soundcloud.com" | "on.soundcloud.com")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotifyEmbed {
    pub src: String,
    pub height: u32,
}

pub fn spotify(url: &str) -> Option<SpotifyEmbed> {
    if host(url) != "open.spotify.com" {
        return None;
    }
    let parts = parts(url);
    let kind = *parts.first()?;
    let id = *parts.get(1)?;
    if !["track", "album", "playlist", "artist", "show", "episode"].contains(&kind) {
        return None;
    }
    Some(SpotifyEmbed {
        src: format!("https://open.spotify.com/embed/{kind}/{id}"),
        // A track and an episode get the short player; everything else is a
        // list and gets the tall one.
        height: if kind == "track" || kind == "episode" { 152 } else { 352 },
    })
}

pub fn tiktok(url: &str) -> Option<String> {
    if !["tiktok.com", "vm.tiktok.com", "vt.tiktok.com"].contains(&host(url).as_str()) {
        return None;
    }
    let path = path(url);
    // `/video/<at least ten digits>` first, then any run of ten or more
    // anywhere in the path, which is what the short links carry.
    if let Some(at) = path.find("/video/") {
        let run = run_of_digits(&path[at + "/video/".len()..]);
        if run.len() >= 10 {
            return Some(run);
        }
    }
    let mut rest = path;
    while !rest.is_empty() {
        let run = run_of_digits(rest);
        if run.len() >= 10 {
            return Some(run);
        }
        rest = &rest[rest.char_indices().nth(1).map_or(rest.len(), |(i, _)| i)..];
    }
    None
}

fn run_of_digits(s: &str) -> String {
    s.chars().take_while(char::is_ascii_digit).collect()
}

pub fn instagram(url: &str) -> Option<String> {
    if host(url) != "instagram.com" {
        return None;
    }
    let parts = parts(url);
    let kind = *parts.first()?;
    let shortcode = *parts.get(1)?;
    if !["p", "reel", "tv"].contains(&kind) {
        return None;
    }
    Some(format!(
        "https://www.instagram.com/{kind}/{shortcode}/embed/"
    ))
}

pub fn is_x(url: &str) -> bool {
    matches!(host(url).as_str(), "x.com" | "twitter.com")
}

/// `getEmbedType`, in its order. The order matters: a YouTube link that ends
/// in `.png` is a YouTube link.
pub fn embed_type(url: &str) -> Embed {
    if twitch(url).is_some() {
        return Embed::Twitch;
    }
    if youtube(url).is_some() {
        return Embed::YouTube;
    }
    if vimeo(url).is_some() {
        return Embed::Vimeo;
    }
    if tiktok(url).is_some() {
        return Embed::TikTok;
    }
    if instagram(url).is_some() {
        return Embed::Instagram;
    }
    if spotify(url).is_some() {
        return Embed::Spotify;
    }
    if soundcloud(url) {
        return Embed::SoundCloud;
    }
    if is_x(url) {
        return Embed::X;
    }
    let ext = extension(url);
    if IMAGE_EXT.contains(&ext.as_str()) {
        return Embed::Image;
    }
    if VIDEO_EXT.contains(&ext.as_str()) {
        return Embed::Video;
    }
    if AUDIO_EXT.contains(&ext.as_str()) {
        return Embed::Audio;
    }
    Embed::Link
}

/// What the consent card is asking about: what loads, and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub name: String,
    pub host: String,
}

/// `THIRD_PARTY`: the embeds that run another company's JavaScript, so the
/// only ones held back by kind. `link` is unfurled by our own server, and
/// image, video and audio are files.
fn third_party(kind: Embed) -> Option<Provider> {
    let (name, host) = match kind {
        Embed::YouTube => ("YouTube video", "youtube-nocookie.com"),
        Embed::Vimeo => ("Vimeo video", "player.vimeo.com"),
        Embed::Twitch => ("Twitch", "twitch.tv"),
        Embed::SoundCloud => ("SoundCloud track", "soundcloud.com"),
        Embed::Spotify => ("Spotify", "open.spotify.com"),
        Embed::TikTok => ("TikTok", "tiktok.com"),
        Embed::Instagram => ("Instagram post", "instagram.com"),
        Embed::X => ("Post on X", "platform.twitter.com"),
        _ => return None,
    };
    Some(Provider { name: name.into(), host: host.into() })
}

/// `fileFromElsewhere`: a file on another site is fetched by every reader's
/// app, so that site sees who read it. One on this server is not asked about.
fn file_from_elsewhere(kind: Embed, url: &str, server_host: &str) -> Option<Provider> {
    let name = match kind {
        Embed::Image => "Picture",
        Embed::Video => "Video",
        Embed::Audio => "Audio",
        _ => return None,
    };
    // `new URL(url).host` keeps the port, and so does the server's own.
    let host = authority(url);
    if host.is_empty() || host == server_host.to_lowercase() {
        return None;
    }
    Some(Provider { name: name.into(), host })
}

/// The host with its port, which is what `URL.host` is, as against
/// `URL.hostname`.
fn authority(url: &str) -> String {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => return String::new(),
    };
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("")
        .to_lowercase()
}

/// What `MessageEmbeds` asks before it draws one: nothing to ask about, or
/// this provider. `server_host` is the host and port the server is reached on.
pub fn asks_first(kind: Embed, url: &str, server_host: &str) -> Option<Provider> {
    third_party(kind).or_else(|| file_from_elsewhere(kind, url, server_host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sites_are_told_apart() {
        assert_eq!(embed_type("https://youtu.be/dQw4w9WgXcQ"), Embed::YouTube);
        assert_eq!(
            embed_type("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1"),
            Embed::YouTube
        );
        assert_eq!(
            embed_type("https://m.youtube.com/shorts/abc123"),
            Embed::YouTube
        );
        assert_eq!(embed_type("https://vimeo.com/123456"), Embed::Vimeo);
        assert_eq!(embed_type("https://twitch.tv/somebody"), Embed::Twitch);
        assert_eq!(
            embed_type("https://open.spotify.com/track/abc"),
            Embed::Spotify
        );
        assert_eq!(
            embed_type("https://www.tiktok.com/@who/video/7281234567890123456"),
            Embed::TikTok
        );
        assert_eq!(
            embed_type("https://instagram.com/p/Cabc123/"),
            Embed::Instagram
        );
        assert_eq!(embed_type("https://x.com/who/status/1"), Embed::X);
        assert_eq!(embed_type("https://soundcloud.com/who/track"), Embed::SoundCloud);
    }

    #[test]
    fn a_file_is_told_by_its_extension() {
        assert_eq!(embed_type("https://a.example/b/c.PNG"), Embed::Image);
        assert_eq!(embed_type("https://a.example/b.mp4?token=x"), Embed::Video);
        assert_eq!(embed_type("https://a.example/b.opus"), Embed::Audio);
        assert_eq!(embed_type("https://a.example/b.txt"), Embed::Link);
        assert_eq!(embed_type("https://a.example/"), Embed::Link);
    }

    #[test]
    fn a_site_comes_before_an_extension() {
        // The regexes run last there, so this stays a YouTube link.
        assert_eq!(
            embed_type("https://youtube.com/watch?v=x&thumb=a.png"),
            Embed::YouTube
        );
    }

    #[test]
    fn twitch_tells_a_channel_from_a_clip_from_a_video() {
        assert_eq!(
            twitch("https://twitch.tv/videos/12345"),
            Some(Twitch::Video("v12345".into()))
        );
        assert_eq!(
            twitch("https://twitch.tv/who/clip/SomeSlug"),
            Some(Twitch::Clip("SomeSlug".into()))
        );
        assert_eq!(
            twitch("https://clips.twitch.tv/SomeSlug"),
            Some(Twitch::Clip("SomeSlug".into()))
        );
        assert_eq!(
            twitch("https://twitch.tv/who"),
            Some(Twitch::Channel("who".into()))
        );
        assert_eq!(twitch("https://twitch.tv/settings"), None, "not a channel");
        assert_eq!(twitch("https://twitch.tv/"), None);
    }

    #[test]
    fn spotify_gives_the_short_player_to_a_track() {
        let track = spotify("https://open.spotify.com/track/abc").expect("a track");
        assert_eq!(track.height, 152);
        assert_eq!(track.src, "https://open.spotify.com/embed/track/abc");
        assert_eq!(
            spotify("https://open.spotify.com/album/abc").expect("an album").height,
            352
        );
        assert_eq!(spotify("https://open.spotify.com/user/abc"), None);
    }

    #[test]
    fn tiktok_takes_the_long_run_of_digits() {
        assert_eq!(
            tiktok("https://www.tiktok.com/@who/video/7281234567890123456"),
            Some("7281234567890123456".into())
        );
        assert_eq!(
            tiktok("https://vm.tiktok.com/1234567890"),
            Some("1234567890".into())
        );
        assert_eq!(tiktok("https://tiktok.com/@who"), None, "no id in it");
    }

    #[test]
    fn a_third_party_embed_is_always_asked_about() {
        let p = asks_first(Embed::YouTube, "https://youtu.be/x", "chat.example.com")
            .expect("asked");
        assert_eq!(p.name, "YouTube video");
        assert_eq!(p.host, "youtube-nocookie.com");
    }

    #[test]
    fn a_file_is_asked_about_only_when_it_is_somebody_elses() {
        assert_eq!(
            asks_first(
                Embed::Image,
                "https://chat.example.com/api/uploads/files/x.png",
                "chat.example.com"
            ),
            None,
            "our own server"
        );
        let p = asks_first(Embed::Image, "https://img.example/x.png", "chat.example.com")
            .expect("asked");
        assert_eq!(p.name, "Picture");
        assert_eq!(p.host, "img.example");
        // A port is part of the host on both sides, which is what a dev
        // server depends on.
        assert_eq!(
            asks_first(Embed::Image, "http://127.0.0.1:5099/a.png", "127.0.0.1:5099"),
            None
        );
    }

    #[test]
    fn a_link_is_never_asked_about() {
        assert_eq!(
            asks_first(Embed::Link, "https://example.com/a", "chat.example.com"),
            None,
            "our own server unfurls it"
        );
    }
}
