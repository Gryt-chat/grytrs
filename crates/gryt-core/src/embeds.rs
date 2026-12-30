use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;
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

fn host(url: &str) -> String {
    hostname_of(url).to_lowercase()
}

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

fn parts(url: &str) -> Vec<&str> {
    path(url).split('/').filter(|p| !p.is_empty()).collect()
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub name: String,
    pub live: bool,
    pub line: Option<String>,
    pub game: Option<String>,
    pub viewers: Option<String>,
}

// Twitch's page title is "Name - Twitch", or "Name - Live on Twitch" with "Title | Streaming Game for 370 viewers." while live.
pub fn twitch_channel(login: &str, title: Option<&str>, description: Option<&str>) -> Channel {
    let title = title.map(str::trim).unwrap_or("");
    let (name, live, own_page) = match title.strip_suffix(" - Live on Twitch") {
        Some(n) => (n.trim(), true, true),
        None => title.strip_suffix(" - Twitch").map_or(("", false, false), |n| (n.trim(), false, true)),
    };
    let text = description.map(str::trim).filter(|_| own_page).and_then(bio_only);
    let mut channel = Channel { name: if name.is_empty() { login.to_string() } else { name.to_string() }, live, line: text.map(str::to_string), game: None, viewers: None };
    if let Some((head, tail)) = text.filter(|_| live).and_then(|d| d.rsplit_once(" | Streaming ")) {
        let tail = tail.trim_end_matches('.');
        let (game, viewers) = tail.rsplit_once(" for ").map_or((tail, None), |(g, v)| (g, v.strip_suffix(" viewers").or_else(|| v.strip_suffix(" viewer"))));
        channel.line = Some(head.trim().to_string()).filter(|l| !l.is_empty());
        channel.game = Some(game.trim().to_string()).filter(|g| !g.is_empty());
        channel.viewers = viewers.map(|v| v.trim().to_string());
    }
    channel
}

// Twitch ends every bio with " — Name streams live on Twitch! Check out…", and uses that line alone when there's no bio.
fn bio_only(text: &str) -> Option<&str> {
    let bio = match text.find(" streams live on Twitch!") {
        Some(at) => text[..at].rsplit_once(" \u{2014} ").map_or("", |(bio, _)| bio),
        None => text,
    };
    Some(bio.trim()).filter(|b| !b.is_empty())
}

pub fn compact_count(n: u64) -> String {
    let short = |v: f64, unit: &str| format!("{}{unit}", format!("{v:.1}").trim_end_matches(".0"));
    match n {
        0..=999 => n.to_string(),
        1_000..=9_999 => short((n / 100) as f64 / 10.0, "K"),
        10_000..=999_999 => format!("{}K", n / 1000),
        _ => short((n / 100_000) as f64 / 10.0, "M"),
    }
}

pub fn twitch_uptime(started_at: &str, now_ms: i64) -> Option<String> {
    let mins = (now_ms - crate::protocol::iso_to_ms(started_at)?) / 60_000;
    match mins {
        ..0 => None,
        0..60 => Some(trf!("live for {minutes} min", minutes = mins.max(1))),
        _ => Some(trf!("live for {hours} h", hours = mins / 60)),
    }
}

pub fn twitch_last_streamed(game: Option<&str>, at: Option<&str>, now_ms: i64) -> Option<String> {
    let date = at.filter(|a| crate::protocol::iso_to_ms(a).is_some()).and_then(|a| {
        let (year, month, day) = (a.get(0..4)?, a.get(5..7)?.parse::<usize>().ok()?, a.get(8..10)?.parse::<i64>().ok()?);
        if !(1..=12).contains(&month) {
            return None;
        }
        let at = crate::lang::dates::Moment::day(year.parse().ok()?, month, day);
        let this_year = crate::js::iso_string(now_ms).get(0..4).is_some_and(|y| y == year);
        Some(at.show(if this_year { crate::lang::tr("{day} {mon}") } else { crate::lang::tr("{day} {mon} {year}") }))
    });
    match (game.filter(|g| !g.is_empty()), date) {
        (Some(g), Some(d)) => Some(trf!("last streamed {game}, {date}", game = g, date = d)),
        (Some(g), None) => Some(trf!("last streamed {game}", game = g)),
        (None, Some(d)) => Some(trf!("last streamed {date}", date = d)),
        (None, None) => None,
    }
}

// The server picks this URL, so plain http (a LAN or localhost address) is never fetched.
pub fn direct_picture(image: &Option<String>) -> Option<String> {
    image.clone().filter(|i| i.trim().to_ascii_lowercase().starts_with("https://"))
}

pub const TWITCH_MISSING: Msg = msg("There's no Twitch channel with this name.");

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TwitchCard {
    pub name: String,
    pub live: bool,
    pub missing: bool,
    pub title: Option<String>,
    pub game: Option<String>,
    pub viewers: Option<String>,
    pub uptime: Option<String>,
    pub bio: Option<String>,
    pub colour: Option<u32>,
    pub offline: Option<String>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub thumb: Option<String>,
}

impl TwitchCard {
    pub fn watching(&self) -> Option<String> {
        self.viewers.as_ref().map(|v| trf!("{viewers} watching", viewers = v))
    }

    pub fn meta(&self, playing: bool) -> Option<String> {
        let pace = if playing { self.watching() } else { self.uptime.clone() };
        Some([self.game.clone(), pace].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")).filter(|m| !m.is_empty())
    }
}

fn capitalised(s: String) -> Option<String> {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect())
}

// `served` turns a picture id into this server's own URL. `direct` allows pictures from Twitch itself.
pub fn twitch_card(login: &str, data: Option<&crate::links::Preview>, direct: bool, now_ms: i64, served: impl Fn(&str) -> Option<String>) -> TwitchCard {
    let own = |id: Option<&String>| id.and_then(|id| served(id));
    if let Some(info) = data.and_then(|d| d.twitch.as_ref()) {
        let followers = info.followers.map(|f| trn!(f, "{count} follower", "{count} followers", count = compact_count(f)));
        let last = twitch_last_streamed(info.last_game.as_deref(), info.last_streamed_at.as_deref(), now_ms);
        return TwitchCard {
            name: Some(info.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| login.to_string()),
            live: info.live,
            missing: info.missing,
            title: info.title.clone(),
            game: info.game.clone(),
            viewers: info.viewers.map(compact_count),
            uptime: info.started_at.as_deref().and_then(|at| twitch_uptime(at, now_ms)),
            bio: info.bio.clone(),
            colour: info.colour.as_deref().and_then(|c| u32::from_str_radix(c, 16).ok()),
            offline: capitalised([followers, last].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")),
            avatar: own(info.avatar_id.as_ref()),
            banner: own(info.banner_id.as_ref()),
            thumb: own(info.thumbnail_id.as_ref()),
        };
    }
    let channel = twitch_channel(login, data.and_then(|d| d.title.as_deref()), data.and_then(|d| d.description.as_deref()));
    TwitchCard {
        live: channel.live,
        title: channel.line.clone().filter(|_| channel.live),
        bio: channel.line.clone().filter(|_| !channel.live),
        game: channel.game,
        viewers: channel.viewers,
        avatar: own(data.and_then(|d| d.image_id.as_ref())).or_else(|| data.and_then(|d| direct_picture(&d.image)).filter(|_| direct)),
        thumb: twitch_live_thumbnail(login).filter(|_| channel.live && direct),
        name: channel.name,
        ..Default::default()
    }
}

pub fn twitch_channel_login(url: &str) -> Option<String> {
    match twitch(url)? {
        Twitch::Channel(login) if safe(&login) => Some(login.to_ascii_lowercase()),
        _ => None,
    }
}

pub fn twitch_live_thumbnail(login: &str) -> Option<String> {
    safe(login).then(|| format!("https://static-cdn.jtvnw.net/previews-ttv/live_user_{}-640x360.jpg", login.to_ascii_lowercase()))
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
        height: if kind == "track" || kind == "episode" { 152 } else { 352 },
    })
}

pub fn tiktok(url: &str) -> Option<String> {
    if !["tiktok.com", "vm.tiktok.com", "vt.tiktok.com"].contains(&host(url).as_str()) {
        return None;
    }
    let path = path(url);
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

pub const PAGE_HOST: &str = "localhost";
const WIDTH: u32 = 420;
const PORTRAIT: (u32, u32) = (325, 578);
// Gryt's @media (min-width: 1500px) sizes, for a window at least that wide.
pub const LARGE_WIDTH: u32 = 620;
const LARGE_PORTRAIT: (u32, u32) = (400, 711);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub src: String,
    pub width: u32,
    pub height: u32,
}

fn safe(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn uri_component(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn x_status_id(url: &str) -> Option<String> {
    let parts = parts(url);
    let at = parts.iter().position(|p| *p == "status" || *p == "statuses")?;
    parts.get(at + 1).filter(|id| digits(id)).map(|id| id.to_string())
}

pub fn player(url: &str, light: bool, large: bool) -> Option<Player> {
    let framed = |src: String, width: u32, height: u32| Some(Player { src, width, height });
    let width = if large { LARGE_WIDTH } else { WIDTH };
    let portrait = if large { LARGE_PORTRAIT } else { PORTRAIT };
    let video = (width, (width as f32 * 9.0 / 16.0).round() as u32);
    if let Some(id) = youtube(url).filter(|id| safe(id)) {
        let (w, h) = if parts(url).contains(&"shorts") { portrait } else { video };
        return framed(format!("https://www.youtube-nocookie.com/embed/{id}?autoplay=1"), w, h);
    }
    if let Some(id) = vimeo(url) {
        return framed(format!("https://player.vimeo.com/video/{id}?autoplay=1"), video.0, video.1);
    }
    if let Some(t) = twitch(url) {
        let src = match &t {
            Twitch::Clip(v) if safe(v) => format!("https://clips.twitch.tv/embed?clip={v}&parent={PAGE_HOST}&autoplay=true"),
            Twitch::Video(v) if safe(v) => format!("https://player.twitch.tv/?video={v}&parent={PAGE_HOST}&autoplay=true"),
            Twitch::Channel(v) if safe(v) => format!("https://player.twitch.tv/?channel={v}&parent={PAGE_HOST}&autoplay=true"),
            _ => return None,
        };
        return framed(src, video.0, video.1);
    }
    if soundcloud(url) {
        let src = format!("https://w.soundcloud.com/player/?url={}&auto_play=true&hide_related=true&show_comments=false&show_reposts=false&visual=false", uri_component(url));
        return framed(src, width, 166);
    }
    if let Some(sp) = spotify(url).filter(|sp| safe(sp.src.rsplit('/').next().unwrap_or(""))) {
        return framed(sp.src, width, sp.height);
    }
    if let Some(id) = tiktok(url) {
        return framed(format!("https://www.tiktok.com/player/v1/{id}?autoplay=1"), portrait.0, portrait.1);
    }
    if let Some(src) = instagram(url).filter(|src| src.split('/').filter(|p| !p.is_empty()).skip(3).take(1).all(safe)) {
        return framed(src, width, if large { 620 } else { 480 });
    }
    if is_x(url) {
        let id = x_status_id(url)?;
        let theme = if light { "light" } else { "dark" };
        return framed(format!("https://platform.twitter.com/embed/Tweet.html?id={id}&theme={theme}&dnt=true"), width, if large { 580 } else { 460 });
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XEvent {
    Resize(u32, u32),
    NoResults,
}

pub fn x_event(message: &str) -> Option<XEvent> {
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    let call = value.get("twttr.embed")?;
    match call.get("method")?.as_str()? {
        "twttr.private.no_results" => Some(XEvent::NoResults),
        "twttr.private.resize" => {
            let size = call.get("params")?.get(0)?;
            let (w, h) = (size.get("width")?.as_f64()?, size.get("height")?.as_f64()?);
            (w > 0.0 && h > 0.0).then(|| XEvent::Resize((w.ceil() as u32).min(LARGE_WIDTH), (h.ceil() as u32).min(1600)))
        }
        _ => None,
    }
}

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

pub const DEFAULT_TRUSTED: [&str; 2] = ["youtube-nocookie.com", "twitch.tv"];
pub const MAX_DISMISSED: usize = 1000;

pub fn dismissal_key(message_id: &str, url: &str) -> String {
    format!("{message_id}:{url}")
}

pub fn dismiss(list: &mut Vec<String>, message_id: &str, url: &str) {
    let key = dismissal_key(message_id, url);
    if !list.contains(&key) {
        list.push(key);
    }
    let over = list.len().saturating_sub(MAX_DISMISSED);
    list.drain(..over);
}

pub fn clear_dismissed(list: &mut Vec<String>, message_id: &str) -> bool {
    let before = list.len();
    let prefix = format!("{message_id}:");
    list.retain(|k| !k.starts_with(&prefix));
    list.len() != before
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub name: String,
    pub host: String,
}

pub const LOAD: Msg = msg("Load");

pub fn loads_from(host: &str) -> String {
    trf!("Loads from {host}, which can see that you opened it.", host)
}

pub fn always_load(host: &str) -> String {
    trf!("Always load from {host}", host)
}

fn third_party(kind: Embed) -> Option<Provider> {
    let (name, host) = match kind {
        Embed::YouTube => (tr("YouTube video"), "youtube-nocookie.com"),
        Embed::Vimeo => (tr("Vimeo video"), "player.vimeo.com"),
        Embed::Twitch => ("Twitch", "twitch.tv"),
        Embed::SoundCloud => (tr("SoundCloud track"), "soundcloud.com"),
        Embed::Spotify => ("Spotify", "open.spotify.com"),
        Embed::TikTok => ("TikTok", "tiktok.com"),
        Embed::Instagram => (tr("Instagram post"), "instagram.com"),
        Embed::X => (tr("Post on X"), "platform.twitter.com"),
        _ => return None,
    };
    Some(Provider { name: name.into(), host: host.into() })
}

fn file_from_elsewhere(kind: Embed, url: &str, server_host: &str) -> Option<Provider> {
    let name = match kind {
        Embed::Image => tr("Picture"),
        Embed::Video => tr("Video"),
        Embed::Audio => tr("Audio"),
        _ => return None,
    };
    let host = authority(url);
    if host.is_empty() || host == server_host.to_lowercase() {
        return None;
    }
    Some(Provider { name: name.into(), host })
}

pub fn authority(url: &str) -> String {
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

pub fn asks_first(kind: Embed, url: &str, server_host: &str) -> Option<Provider> {
    third_party(kind).or_else(|| file_from_elsewhere(kind, url, server_host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_twitch_card_says_whats_on_or_when_it_last_was() {
        let now = crate::protocol::iso_to_ms("2026-12-28T12:00:00Z").unwrap();
        let info = |json: &str| crate::links::Preview { twitch: Some(serde_json::from_str(json).unwrap()), ..Default::default() };
        let served = |id: &str| Some(format!("s/{id}"));
        let live = twitch_card("finch", Some(&info(r#"{"name":"Finch","live":true,"title":"Ranked","game":"Tetris","viewers":1234,"startedAt":"2026-12-28T09:30:00Z","thumbnailId":"t"}"#)), false, now, served);
        assert_eq!((live.title.as_deref(), live.meta(false).as_deref(), live.meta(true).as_deref()), (Some("Ranked"), Some("Tetris \u{b7} live for 2 h"), Some("Tetris \u{b7} 1.2K watching")));
        assert_eq!(live.thumb.as_deref(), Some("s/t"));
        let off = twitch_card("finch", Some(&info(r#"{"name":"","followers":1,"lastGame":"Tetris","lastStreamedAt":"2026-12-01T09:30:00Z"}"#)), false, now, served);
        assert_eq!((off.name.as_str(), off.offline.as_deref(), off.meta(false)), ("finch", Some("1 follower \u{b7} last streamed Tetris, 1 Dec"), None));
    }

    #[test]
    fn an_old_servers_twitch_answer_takes_pictures_from_twitch_only_when_allowed() {
        let page = crate::links::Preview { title: Some("Finch - Live on Twitch".into()), image: Some("https://a.example/f.png".into()), ..Default::default() };
        let card = |direct| twitch_card("finch", Some(&page), direct, 0, |_| None);
        assert_eq!((card(false).avatar, card(false).thumb), (None, None));
        assert_eq!(card(true).avatar.as_deref(), Some("https://a.example/f.png"));
        assert!(card(true).thumb.unwrap().contains("live_user_finch"));
        assert_eq!(direct_picture(&Some("http://192.0.2.1/x.png".into())), None);
    }

    #[test]
    fn a_youtube_short_plays_in_a_portrait_card() {
        let size = |url: &str| player(url, false, false).map(|p| (p.width, p.height));
        assert_eq!(size("https://www.youtube.com/shorts/Xb2kQ9mT4aZ"), Some(PORTRAIT));
        assert_eq!(size("https://www.youtube.com/watch?v=Xb2kQ9mT4aZ"), Some((WIDTH, 236)));
        assert_eq!(size("https://youtu.be/Xb2kQ9mT4aZ"), Some((WIDTH, 236)));
    }

    #[test]
    fn a_wide_window_gets_gryts_larger_players() {
        let size = |url: &str| player(url, false, true).map(|p| (p.width, p.height));
        assert_eq!(size("https://youtu.be/Xb2kQ9mT4aZ"), Some((620, 349)));
        assert_eq!(size("https://www.youtube.com/shorts/Xb2kQ9mT4aZ"), Some((400, 711)));
        assert_eq!(size("https://x.com/a/status/123"), Some((620, 580)));
    }

    #[test]
    fn a_dismissal_is_per_message_and_link_and_an_edit_clears_it() {
        let mut list = Vec::new();
        dismiss(&mut list, "m1", "https://a.example/x");
        dismiss(&mut list, "m1", "https://a.example/x");
        dismiss(&mut list, "m2", "https://a.example/x");
        assert_eq!(list, ["m1:https://a.example/x", "m2:https://a.example/x"]);
        assert!(clear_dismissed(&mut list, "m1"));
        assert!(!clear_dismissed(&mut list, "m1"));
        assert_eq!(list, ["m2:https://a.example/x"]);
        for n in 0..MAX_DISMISSED + 5 {
            dismiss(&mut list, &n.to_string(), "u");
        }
        assert_eq!((list.len(), list[0].as_str()), (MAX_DISMISSED, "5:u"));
    }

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
        assert_eq!(
            embed_type("https://youtube.com/watch?v=x&thumb=a.png"),
            Embed::YouTube
        );
    }

    #[test]
    fn twitch_counts_and_times_read_short() {
        assert_eq!([0, 117, 999, 1000, 1500, 9999, 78_121, 1_250_000].map(super::compact_count), ["0", "117", "999", "1K", "1.5K", "9.9K", "78K", "1.2M"]);
        let now = crate::protocol::iso_to_ms("2026-12-27T11:18:14Z").unwrap();
        assert_eq!(super::twitch_uptime("2026-12-26T12:18:14Z", now).as_deref(), Some("live for 23 h"));
        assert_eq!(super::twitch_uptime("2026-12-27T11:17:50Z", now).as_deref(), Some("live for 1 min"));
        assert_eq!(super::twitch_uptime("2026-12-28T00:00:00Z", now), None);
        assert_eq!(super::twitch_last_streamed(Some("Counter-Strike"), Some("2026-02-08T21:17:03.967134Z"), now).as_deref(), Some("last streamed Counter-Strike, 8 Feb"));
        assert_eq!(super::twitch_last_streamed(None, Some("2025-11-30T10:00:00Z"), now).as_deref(), Some("last streamed 30 Nov 2025"));
        assert_eq!(super::twitch_last_streamed(None, Some("soon"), now), None);
        assert_eq!(super::twitch_channel_login("https://www.twitch.tv/Simpvert").as_deref(), Some("simpvert"));
        assert_eq!(super::twitch_channel_login("https://www.twitch.tv/videos/123"), None);
    }

    #[test]
    fn a_twitch_page_says_whether_the_channel_is_live() {
        let live = twitch_channel("lofigirl", Some("LofiGirl - Live on Twitch"), Some("lofi hip hop radio | beats to relax/study to | Streaming music for 370 viewers."));
        assert_eq!(live, Channel {
            name: "LofiGirl".into(),
            live: true,
            line: Some("lofi hip hop radio | beats to relax/study to".into()),
            game: Some("music".into()),
            viewers: Some("370".into()),
        });
        let off = twitch_channel("someone", Some("Someone - Twitch"), Some("Bio text"));
        assert_eq!((off.name.as_str(), off.live, off.line.as_deref(), off.game), ("Someone", false, Some("Bio text"), None));
        let tail = "Simpvert streams live on Twitch! Check out their videos, sign up to chat, and join their community.";
        let bio = twitch_channel("simpvert", Some("Simpvert - Twitch"), Some(&format!("Variety streamer from Norway. \u{2014} {tail}")));
        assert_eq!(bio.line.as_deref(), Some("Variety streamer from Norway."));
        assert_eq!(twitch_channel("simpvert", Some("Simpvert - Twitch"), Some(tail)).line, None, "no bio, only Twitch's line");
        let generic = twitch_channel("someone", Some("Twitch"), Some("Twitch is the leading video platform."));
        assert_eq!((generic.name.as_str(), generic.line), ("someone", None), "Twitch's own page, not the channel's");
        assert_eq!(twitch_live_thumbnail("Some_One").as_deref(), Some("https://static-cdn.jtvnw.net/previews-ttv/live_user_some_one-640x360.jpg"));
        assert_eq!(twitch_live_thumbnail("a/b"), None);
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

    fn src(url: &str) -> Option<(String, u32, u32)> {
        player(url, false, false).map(|p| (p.src, p.width, p.height))
    }

    #[test]
    fn each_provider_gets_its_src_and_gryts_box() {
        let framed = |s: &str, w, h| Some((s.to_string(), w, h));
        assert_eq!(src("https://youtu.be/a-b_C1"), framed("https://www.youtube-nocookie.com/embed/a-b_C1?autoplay=1", 420, 236));
        assert_eq!(src("https://www.youtube.com/watch?v=x%22%3E"), None);
        assert_eq!(src("https://vimeo.com/76979871"), framed("https://player.vimeo.com/video/76979871?autoplay=1", 420, 236));
        assert_eq!(src("https://soundcloud.com/a/b?c=1"), framed("https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb%3Fc%3D1&auto_play=true&hide_related=true&show_comments=false&show_reposts=false&visual=false", 420, 166));
        assert_eq!(src("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=x"), framed("https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC", 420, 152));
        assert_eq!(src("https://open.spotify.com/album/abc"), framed("https://open.spotify.com/embed/album/abc", 420, 352));
        assert_eq!(src("https://www.tiktok.com/@a/video/7234567890123456789"), framed("https://www.tiktok.com/player/v1/7234567890123456789?autoplay=1", 325, 578));
        assert_eq!(src("https://www.instagram.com/reel/Cx-9_aB/"), framed("https://www.instagram.com/reel/Cx-9_aB/embed/", 420, 480));
        assert_eq!(src("https://www.twitch.tv/some_channel"), framed("https://player.twitch.tv/?channel=some_channel&parent=localhost&autoplay=true", 420, 236));
        assert_eq!(src("https://www.twitch.tv/videos/123"), framed("https://player.twitch.tv/?video=v123&parent=localhost&autoplay=true", 420, 236));
        assert_eq!(src("https://clips.twitch.tv/FunnySlug-x"), framed("https://clips.twitch.tv/embed?clip=FunnySlug-x&parent=localhost&autoplay=true", 420, 236));
        assert_eq!(src("https://x.com/a/status/1234567890"), framed("https://platform.twitter.com/embed/Tweet.html?id=1234567890&theme=dark&dnt=true", 420, 460));
        assert_eq!(player("https://x.com/a/status/1", true, false).map(|p| p.src.contains("theme=light")), Some(true));
        assert_eq!(src("https://x.com/a"), None);
        assert_eq!(src("https://example.com/"), None);
    }

    #[test]
    fn the_x_widget_messages_size_the_box_or_say_nothing_was_found() {
        let msg = r#"{"twttr.embed":{"method":"twttr.private.resize","params":[{"width":348.5,"height":212.2}]}}"#;
        assert_eq!(x_event(msg), Some(XEvent::Resize(349, 213)));
        assert_eq!(x_event(&msg.replace("348.5", "900")), Some(XEvent::Resize(LARGE_WIDTH, 213)));
        assert_eq!(x_event(r#"{"twttr.embed":{"method":"twttr.private.no_results"}}"#), Some(XEvent::NoResults));
        assert_eq!(x_event("not json"), None);
    }
}
