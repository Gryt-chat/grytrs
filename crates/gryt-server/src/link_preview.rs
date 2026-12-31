use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use bytes::Bytes;
use hyper::header::HeaderValue;
use hyper::{Response, StatusCode};
use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::Digest;
use tokio::sync::watch;

use crate::http::{Res, State, full, json};
use crate::safe_fetch::{Failure, Limit};

const FRESH: Duration = Duration::from_secs(3600);
const TWITCH_FRESH: Duration = Duration::from_secs(120);
// The client id Twitch's own website sends; the public Helix API has no banner and needs a key.
const TWITCH_CLIENT: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";
pub(crate) const FAILED_FRESH: Duration = Duration::from_secs(300);
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const CACHE_MAX: usize = 2000;
const PAGE_MAX: usize = 1_048_576;
const JSON_MAX: usize = 512 * 1024;
const IMAGE_MAX: usize = 5 * 1024 * 1024;
const KNOWN_MAX: usize = 4000;
const IMAGES_BYTES_MAX: usize = 64 * 1024 * 1024;
const WARM_MAX: usize = 4;
const WARM_QUEUE: usize = 24;
static POOL: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
static WARMING: AtomicUsize = AtomicUsize::new(0);
const SERVABLE: [&str; 7] = ["image/png", "image/jpeg", "image/gif", "image/webp", "image/avif", "image/x-icon", "image/vnd.microsoft.icon"];

const EMPTY_KEYS: [&str; 13] = ["title", "description", "image", "imageWidth", "imageHeight", "imageAlt", "siteName", "favicon", "type", "themeColor", "oembedUrl", "author", "publishedAt"];

fn empty(url: &str, status: Option<u16>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("url".into(), url.into());
    for k in EMPTY_KEYS {
        m.insert(k.into(), Value::Null);
    }
    m.insert("status".into(), json!(status));
    m
}

fn summary_to_text(v: &Value) -> Option<String> {
    let html = v.as_str()?;
    let r = |p: &str| regex::Regex::new(p).expect("fixed");
    let mut t = r(&format!(r"(?i)<br[{}]*/?>", crate::page_metadata::WS)).replace_all(html, " ").into_owned();
    t = r(r"(?i)</p>").replace_all(&t, " ").into_owned();
    t = r(r"<[^>]*>").replace_all(&t, "").into_owned();
    for (from, to) in [("(?i)&nbsp;", " "), ("(?i)&amp;", "&"), ("(?i)&lt;", "<"), ("(?i)&gt;", ">"), ("(?i)&quot;", "\""), ("(?i)&#39;|&apos;", "'")] {
        t = r(from).replace_all(&t, to).into_owned();
    }
    let t: String = t.split(crate::js::is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let t = crate::js::trim(&t).to_string();
    if t.is_empty() {
        return None;
    }
    if crate::js::len(&t) <= 300 {
        return Some(t);
    }
    Some(format!("{}…", crate::js::trim(crate::js::slice(&t, 299))))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(crate::js::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn maker_world_id(url: &url::Url) -> Option<String> {
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let slug = parts.get(parts.iter().position(|p| *p == "models")? + 1)?;
    let digits: String = slug.chars().take_while(char::is_ascii_digit).collect();
    let rest = &slug[digits.len()..];
    (!digits.is_empty() && (rest.is_empty() || rest.starts_with('-'))).then_some(digits)
}

async fn fetch_json(target: &str) -> Option<Value> {
    let mut reply = crate::safe_fetch::get(target, "application/json", Limit::Refuse(JSON_MAX * 4)).await.ok()?;
    if reply.status == 403 && reply.header("cf-mitigated") == Some("challenge") {
        reply = crate::safe_fetch::get(target, "application/json", Limit::Refuse(JSON_MAX * 4)).await.ok()?;
    }
    if !(200..300).contains(&reply.status) || !reply.header("content-type").unwrap_or("").contains("json") {
        return None;
    }
    if reply.header("content-length").map_or(0.0, |v| crate::polls::js_number(&Value::String(v.into()))) > JSON_MAX as f64 {
        return None;
    }
    let body = String::from_utf8_lossy(&reply.body).into_owned();
    if crate::js::len(&body) > JSON_MAX {
        return None;
    }
    serde_json::from_str(&body).ok()
}

async fn maker_world(url: &url::Url) -> Option<Map<String, Value>> {
    let host = url.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if host != "makerworld.com" && !host.ends_with(".makerworld.com") {
        return None;
    }
    let id = maker_world_id(url)?;
    let body = fetch_json(&format!("https://makerworld.com/api/v1/design-service/design/{id}")).await?;
    let d = body.as_object()?;
    let (title, cover) = (text(&d.get("title").cloned().unwrap_or_default()), text(&d.get("coverUrl").cloned().unwrap_or_default()));
    if title.is_none() && cover.is_none() {
        return None;
    }
    let image = cover.and_then(|c| {
        let mut u = url::Url::parse(&c).ok()?;
        let value = "image/resize,w_640/format,webp";
        let mut seen = false;
        let mut pairs: Vec<(String, String)> = Vec::new();
        for (k, v) in u.query_pairs() {
            match (k == "x-oss-process", seen) {
                (true, false) => {
                    seen = true;
                    pairs.push((k.into_owned(), value.into()));
                }
                (true, true) => {}
                _ => pairs.push((k.into_owned(), v.into_owned())),
            }
        }
        if !seen {
            pairs.push(("x-oss-process".into(), value.into()));
        }
        u.query_pairs_mut().clear().extend_pairs(pairs);
        Some(u.to_string())
    });
    let mut m = Map::new();
    m.insert("title".into(), json!(title));
    m.insert("description".into(), json!(d.get("summary").and_then(|s| summary_to_text(s))));
    m.insert("image".into(), json!(image));
    m.insert("siteName".into(), "MakerWorld".into());
    m.insert("type".into(), "website".into());
    m.insert("author".into(), json!(d.get("designCreator").and_then(|c| c.as_object()).and_then(|c| text(c.get("name").unwrap_or(&Value::Null)))));
    m.insert("publishedAt".into(), json!(text(d.get("createTime").unwrap_or(&Value::Null))));
    Some(m)
}

async fn measure(card: &mut Map<String, Value>) {
    let Some(image) = card["image"].as_str().map(String::from) else { return };
    if !card["imageWidth"].is_null() || !card["imageHeight"].is_null() || crate::safe_fetch::check(&image).await.is_err() {
        return;
    }
    let meta = crate::media_metadata::metadata(&image).await;
    card.insert("imageWidth".into(), meta["width"].clone());
    card.insert("imageHeight".into(), meta["height"].clone());
}

struct Provider {
    endpoint: &'static str,
    site: &'static str,
    kind: &'static str,
    favicon: &'static str,
}

// Spotify is left to the page: its oEmbed has no description and a smaller cover.
fn provider(url: &str) -> Option<Provider> {
    use gryt_core::embeds::Embed;
    let p = |endpoint, site, kind, favicon| Some(Provider { endpoint, site, kind, favicon });
    match gryt_core::embeds::embed_type(url) {
        Embed::YouTube => p("https://www.youtube.com/oembed?format=json", "YouTube", "video.other", "https://www.youtube.com/favicon.ico"),
        Embed::Vimeo => p("https://vimeo.com/api/oembed.json", "Vimeo", "video.other", "https://vimeo.com/favicon.ico"),
        Embed::SoundCloud => p("https://soundcloud.com/oembed?format=json", "SoundCloud", "music.song", "https://soundcloud.com/favicon.ico"),
        Embed::TikTok => p("https://www.tiktok.com/oembed", "TikTok", "video.other", "https://www.tiktok.com/favicon.ico"),
        Embed::X => p("https://publish.twitter.com/oembed?omit_script=true&dnt=true", "X", "article", "https://x.com/favicon.ico"),
        _ if matches!(gryt_core::links::hostname_of(url).to_lowercase().trim_start_matches("www."), "reddit.com" | "old.reddit.com") => {
            p("https://www.reddit.com/oembed", "Reddit", "website", "https://www.reddit.com/favicon.ico")
        }
        _ => None,
    }
}

fn youtube_thumbnail(url: &str) -> Option<String> {
    let id = gryt_core::embeds::youtube(url).filter(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))?;
    Some(format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"))
}

fn quote(html: &str) -> Option<String> {
    let p = regex::Regex::new(r"(?is)<p\b[^>]*>(.*?)</p>").expect("fixed").captures(html)?;
    summary_to_text(&Value::String(p[1].to_string()))
}

async fn from_oembed(url: &str) -> Option<Map<String, Value>> {
    let p = provider(url)?;
    let mut endpoint = url::Url::parse(p.endpoint).ok()?;
    endpoint.query_pairs_mut().append_pair("url", url);
    let body = tokio::time::timeout(Duration::from_secs(5), fetch_json(endpoint.as_str())).await.ok()??;
    let o = body.as_object()?;
    let field = |k: &str| text(o.get(k).unwrap_or(&Value::Null));
    let (title, image) = (field("title"), youtube_thumbnail(url).or_else(|| field("thumbnail_url")));
    let description = field("description").or_else(|| (p.site == "X").then(|| quote(o.get("html")?.as_str()?)).flatten());
    if title.is_none() && image.is_none() && description.is_none() {
        return None;
    }
    let mut card = empty(url, Some(200));
    for (k, v) in [("title", json!(title)), ("description", json!(description)), ("image", json!(image)), ("siteName", p.site.into()), ("favicon", p.favicon.into()), ("type", p.kind.into()), ("oembedUrl", endpoint.as_str().into()), ("author", json!(field("author_name")))] {
        card.insert(k.into(), v);
    }
    Some(card)
}

fn https(v: Option<&Value>) -> Option<String> {
    text(v?).filter(|u| u.starts_with("https://"))
}

async fn twitch(url: &str) -> Option<Map<String, Value>> {
    let login = gryt_core::embeds::twitch_channel_login(url)?;
    let query = format!(
        "query{{user(login:\"{login}\"){{displayName description primaryColorHex profileImageURL(width:300) bannerImageURL followers{{totalCount}} lastBroadcast{{startedAt game{{displayName}}}} stream{{title viewersCount createdAt game{{displayName}} previewImageURL(width:640,height:360)}}}}}}"
    );
    let mut endpoint = url::Url::parse("https://gql.twitch.tv/gql").ok()?;
    endpoint.query_pairs_mut().append_pair("query", &query);
    let reply = tokio::time::timeout(Duration::from_secs(5), crate::safe_fetch::get_with(endpoint.as_str(), "application/json", Limit::Refuse(JSON_MAX), &[("client-id", TWITCH_CLIENT)])).await.ok()?.ok()?;
    if !(200..300).contains(&reply.status) {
        return None;
    }
    let body: Value = serde_json::from_slice(&reply.body).ok()?;
    let user = body.pointer("/data/user")?;
    if user.is_null() && body.get("errors").is_none() {
        let mut card = empty(url, Some(200));
        card.insert("twitch".into(), json!({ "login": login, "name": login, "missing": true }));
        return Some(card);
    }
    let at = |p: &str| user.pointer(p).and_then(text);
    let name = at("/displayName").unwrap_or_else(|| login.clone());
    let stream = user.get("stream").filter(|s| s.is_object());
    let live = stream.is_some();
    let colour = at("/primaryColorHex").filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()));
    let info = json!({
        "login": login,
        "name": name,
        "live": live,
        "title": at("/stream/title"),
        "game": at("/stream/game/displayName"),
        "viewers": user.pointer("/stream/viewersCount").and_then(Value::as_u64),
        "startedAt": at("/stream/createdAt"),
        "bio": at("/description"),
        "colour": colour,
        "followers": user.pointer("/followers/totalCount").and_then(Value::as_u64),
        "lastGame": at("/lastBroadcast/game/displayName"),
        "lastStreamedAt": at("/lastBroadcast/startedAt"),
        "avatar": https(user.get("profileImageURL")),
        "banner": https(user.get("bannerImageURL")),
        "thumbnail": https(user.pointer("/stream/previewImageURL")),
    });
    let description = if live {
        let viewers = info["viewers"].as_u64().unwrap_or(0);
        let game = info["game"].as_str().map(|g| format!(" | Streaming {g} for {viewers} viewers.")).unwrap_or_default();
        Some(format!("{}{game}", info["title"].as_str().unwrap_or("")))
    } else {
        info["bio"].as_str().map(String::from)
    };
    let mut card = empty(url, Some(200));
    let title = if live { format!("{name} - Live on Twitch") } else { format!("{name} - Twitch") };
    for (k, v) in [("title", json!(title)), ("description", json!(description)), ("image", info["avatar"].clone()), ("siteName", "Twitch".into()), ("favicon", "https://www.twitch.tv/favicon.ico".into()), ("type", "video.other".into())] {
        card.insert(k.into(), v);
    }
    card.insert("twitch".into(), info);
    Some(card)
}

async fn fetch_preview(url: &str) -> Result<Map<String, Value>, String> {
    if let Some((image, width, height, alt)) = crate::gifs::shown(url) {
        let mut card = empty(url, Some(200));
        for (k, v) in [("image", json!(image)), ("imageWidth", json!(width)), ("imageHeight", json!(height)), ("imageAlt", json!(alt)), ("siteName", json!("GIPHY"))] {
            card.insert(k.into(), v);
        }
        return Ok(card);
    }
    if let Some(card) = twitch(url).await {
        return Ok(card);
    }
    if let Some(card) = from_oembed(url).await {
        return Ok(card);
    }
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    let maker = parsed.host_str().is_some_and(|h| {
        let h = h.to_lowercase();
        let h = h.strip_prefix("www.").unwrap_or(&h).to_string();
        h == "makerworld.com" || h.ends_with(".makerworld.com")
    }) && maker_world_id(&parsed).is_some();
    if maker && let Ok(Some(resolved)) = tokio::time::timeout(Duration::from_secs(5), maker_world(&parsed)).await {
        let mut card = empty(url, Some(200));
        for (k, v) in resolved {
            card.insert(k, v);
        }
        return Ok(card);
    }
    let fetched = tokio::time::timeout(Duration::from_secs(8), crate::safe_fetch::get(url, "text/html,application/xhtml+xml", Limit::Head(PAGE_MAX))).await;
    let reply = match fetched {
        Err(_) => return Err("timed out".into()),
        Ok(Err(Failure::Blocked)) => return Ok(empty(url, None)),
        Ok(Err(e)) => return Err(format!("{e:?}")),
        Ok(Ok(r)) => r,
    };
    if !(200..300).contains(&reply.status) {
        return Ok(empty(url, Some(reply.status)));
    }
    let content_type = reply.header("content-type").unwrap_or("").to_string();
    if !content_type.contains("text/html") && !content_type.contains("application/xhtml") {
        return Ok(empty(url, Some(reply.status)));
    }
    let html = crate::page_metadata::decode(&reply.body, &content_type);
    let html = html.find("</head>").map_or(html.as_str(), |i| &html[..i + 7]);
    let mut card = Map::new();
    card.insert("url".into(), url.into());
    card.extend(crate::page_metadata::parse(html, &reply.final_url));
    card.insert("status".into(), json!(reply.status));
    Ok(card)
}

fn answered(card: &Map<String, Value>) -> bool {
    card["status"].as_u64().is_some_and(|s| (200..300).contains(&s))
}

fn fresh_for(card: &Map<String, Value>) -> Duration {
    match (answered(card), card.contains_key("twitch")) {
        (false, _) => FAILED_FRESH,
        (true, true) => TWITCH_FRESH,
        (true, false) => FRESH,
    }
}

type Pending = watch::Receiver<Answer>;

#[derive(Default)]
struct Previews {
    entries: Vec<(String, Map<String, Value>, Instant)>,
    in_flight: HashMap<String, Pending>,
}

#[derive(Default)]
struct Known {
    urls: HashMap<String, (String, u64)>,
    order: VecDeque<(String, u64)>,
    next: u64,
}

impl Known {
    fn insert(&mut self, id: String, url: String) {
        self.next += 1;
        self.urls.insert(id.clone(), (url, self.next));
        self.order.push_back((id, self.next));
        while self.urls.len() > KNOWN_MAX {
            let Some((id, seq)) = self.order.pop_front() else { break };
            if self.urls.get(&id).is_some_and(|(_, s)| *s == seq) {
                self.urls.remove(&id);
            }
        }
        if self.order.len() > 2 * KNOWN_MAX {
            let urls = &self.urls;
            self.order.retain(|(id, seq)| urls.get(id).is_some_and(|(_, s)| s == seq));
        }
    }

    fn get(&self, id: &str) -> Option<String> {
        self.urls.get(id).map(|(url, _)| url.clone())
    }
}

#[derive(Default)]
struct Images {
    known: Known,
    cached: Vec<(String, Bytes, String, Instant)>,
    in_flight: HashMap<String, watch::Receiver<Option<Option<(Bytes, String)>>>>,
}

static PREVIEWS: Mutex<Option<Previews>> = Mutex::new(None);
static IMAGES: Mutex<Option<Images>> = Mutex::new(None);

fn image_id(url: &str) -> String {
    format!("lp-{}", &base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(url.as_bytes()))[..32])
}

fn remember(url: &Value) -> Value {
    url.as_str().filter(|u| !u.is_empty()).map_or(Value::Null, |u| remember_url(u).into())
}

pub(crate) fn remember_url(url: &str) -> String {
    let id = image_id(url);
    let mut images = IMAGES.lock().unwrap();
    let images = images.get_or_insert_default();
    images.known.insert(id.clone(), url.into());
    id
}

fn hot(url: &str) -> Option<Map<String, Value>> {
    let lock = PREVIEWS.lock().unwrap();
    let fresh = lock.as_ref()?.entries.iter().find(|(u, card, at)| u == url && at.elapsed() < fresh_for(card));
    fresh.map(|(_, card, _)| card.clone())
}

fn cache(url: &str, card: &Map<String, Value>) {
    let mut lock = PREVIEWS.lock().unwrap();
    let previews = lock.get_or_insert_default();
    previews.entries.retain(|(k, _, _)| k != url);
    if previews.entries.len() >= CACHE_MAX {
        previews.entries.remove(0);
    }
    previews.entries.push((url.into(), card.clone(), Instant::now()));
}

pub(crate) fn normalise(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    u.set_fragment(None);
    Some(u.to_string())
}

async fn original_image(card: &mut Map<String, Value>) -> Option<(Bytes, String)> {
    let image = card["image"].as_str()?.to_string();
    if let Some(got) = fetch_image(&image).await {
        return Some(got);
    }
    let fallback = image.strip_prefix("https://i.ytimg.com/vi/")?.strip_suffix("/maxresdefault.jpg").map(|id| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))?;
    let got = fetch_image(&fallback).await?;
    card.insert("image".into(), fallback.into());
    Some(got)
}

type Answer = Option<Result<Map<String, Value>, String>>;

// A gif from the search or an old link asked for by a viewer answers before the image is cut; one fetched on send waits for it.
async fn keep_image(state: &State, card: &mut Map<String, Value>, early: Option<&watch::Sender<Answer>>) -> Option<crate::link_store::Image> {
    if !crate::link_store::can_keep(state) {
        return None;
    }
    if let Some(image) = crate::link_store::keep(state, card, &image_id(card["image"].as_str()?), None).await {
        return Some(image);
    }
    measure(card).await;
    if let Some(tx) = early {
        tx.send_replace(Some(Ok(card.clone())));
    }
    let (body, ty) = original_image(card).await?;
    crate::link_store::keep(state, card, &image_id(card["image"].as_str()?), Some((body.to_vec(), ty))).await
}

async fn refresh(state: &State, url: &str, early: Option<&watch::Sender<Answer>>) -> Result<Map<String, Value>, String> {
    let mut card = fetch_preview(url).await?;
    crate::link_store::shorten(&mut card);
    if !answered(&card) {
        return Ok(card);
    }
    let kept = keep_image(state, &mut card, early).await;
    measure(&mut card).await;
    crate::link_store::save(state, url, &card, kept.as_ref());
    Ok(card)
}

fn begin(state: &Arc<State>, url: &str, early: bool) -> Pending {
    let mut lock = PREVIEWS.lock().unwrap();
    let previews = lock.get_or_insert_default();
    if let Some(rx) = previews.in_flight.get(url) {
        return rx.clone();
    }
    let (tx, rx) = watch::channel(None);
    previews.in_flight.insert(url.into(), rx.clone());
    let (state, u) = (state.clone(), url.to_string());
    tokio::spawn(async move {
        let result = refresh(&state, &u, early.then_some(&tx)).await;
        let keep_stored = result.as_ref().is_ok_and(|c| !answered(c)) && crate::link_store::load(&state, &u).is_some();
        if let Some(card) = result.as_ref().ok().filter(|_| !keep_stored) {
            cache(&u, card);
        }
        PREVIEWS.lock().unwrap().get_or_insert_default().in_flight.remove(&u);
        let _ = tx.send(Some(result));
    });
    rx
}

async fn settled(mut rx: Pending) -> Result<Map<String, Value>, String> {
    loop {
        if let Some(r) = rx.borrow().clone() {
            return r;
        }
        if rx.changed().await.is_err() {
            return Err("dropped".into());
        }
    }
}

// What's known about a page, or what it says now.
pub(crate) async fn card(state: &Arc<State>, url: &str) -> Option<Map<String, Value>> {
    if let Some(card) = hot(url).or_else(|| crate::link_store::load(state, url).map(|(card, _)| card)) {
        return Some(card);
    }
    settled(begin(state, url, true)).await.ok()
}

pub(crate) fn warm(state: &State, db: &rusqlite::Connection, p: &crate::auth::tokens::TokenPayload, text: &str) {
    if text.is_empty() || crate::api::may(db, p, "use_link_previews").is_err() {
        return;
    }
    let Some(me) = state.this.get().and_then(std::sync::Weak::upgrade) else { return };
    let now = crate::time::now_ms();
    for url in gryt_core::links::extract_urls(text).into_iter().take(WARM_MAX) {
        if gryt_core::embeds::embed_type(&url) == gryt_core::embeds::Embed::Image {
            continue;
        }
        let Some(url) = normalise(&url) else { continue };
        if hot(&url).is_some() || crate::link_store::fetched_at(db, &url).is_some_and(|at| now - at < crate::link_store::STALE_MS) {
            continue;
        }
        if !crate::rate::check_as(state, "http:outbound", Some(&p.server_user_id), None, &crate::api::OUTBOUND).allowed {
            return;
        }
        if WARMING.fetch_add(1, Ordering::Relaxed) >= WARM_QUEUE {
            WARMING.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        let me = me.clone();
        tokio::spawn(async move {
            if crate::safe_fetch::check(&url).await.is_ok() {
                let _turn = POOL.acquire().await;
                let _ = settled(begin(&me, &url, crate::gifs::shown(&url).is_some())).await;
            }
            WARMING.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

pub(crate) async fn get(state: &Arc<State>, auth: Option<&str>, host: &str, query: Option<&str>, ip: &str) -> Res {
    {
        let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, auth, host) {
            Ok(p) => p,
            Err(res) => return res,
        };
        if let Err(res) = crate::api::may(&db, &p, "use_link_previews") {
            return res;
        }
    }
    let q = crate::uploads::query(query);
    let Some(asked) = q.get("url").cloned().flatten().filter(|u| !u.is_empty()) else {
        return json(StatusCode::BAD_REQUEST, &json!({ "error": "missing_url", "message": "URL parameter is required" }));
    };
    if let Err(reason) = crate::safe_fetch::check(&asked).await {
        let message = if reason == "blocked_host" { "Private URLs are not allowed" } else { "Invalid URL" };
        return json(StatusCode::BAD_REQUEST, &json!({ "error": reason, "message": message }));
    }
    let url = normalise(&asked).unwrap_or(asked.clone());
    if let Some(card) = hot(&url) {
        return reply(card, &asked);
    }
    let stored = crate::link_store::load(state, &url);
    let is_channel = gryt_core::embeds::twitch_channel_login(&url).is_some();
    let live_stale = |card: &Map<String, Value>, at: i64| is_channel && (!card.contains_key("twitch") || crate::time::now_ms() - at >= TWITCH_FRESH.as_millis() as i64);
    if let Some((card, at)) = stored.clone().filter(|(c, at)| !live_stale(c, *at)) {
        if crate::time::now_ms() - at >= crate::link_store::STALE_MS {
            drop(begin(state, &url, false));
        }
        cache(&url, &card);
        return reply(card, &asked);
    }
    let waiting = PREVIEWS.lock().unwrap().as_ref().and_then(|p| p.in_flight.get(&url).cloned());
    if waiting.is_none()
        && let Some(res) = crate::api::limited(state, ip, "http:outbound", &crate::api::OUTBOUND)
    {
        return res;
    }
    let result = settled(waiting.unwrap_or_else(|| begin(state, &url, true))).await;
    match result {
        Ok(card) => reply(card, &asked),
        Err(e) => {
            let lock = PREVIEWS.lock().unwrap();
            let previous = lock.as_ref().and_then(|p| p.entries.iter().find(|(u, card, at)| *u == url && answered(card) && at.elapsed() < MAX_AGE).map(|e| e.1.clone()));
            drop(lock);
            let previous = previous.or(stored.map(|(card, _)| card));
            match previous {
                Some(card) => {
                    eprintln!("[link-preview] refresh failed, serving the previous card {url}");
                    reply(card, &asked)
                }
                None => {
                    eprintln!("Link preview fetch failed: {url} {e}");
                    json(StatusCode::BAD_GATEWAY, &json!({ "error": "fetch_failed", "message": "Failed to fetch link preview" }))
                }
            }
        }
    }
}

fn reply(mut card: Map<String, Value>, url: &str) -> Res {
    let image = remember(&card["image"]);
    let favicon = remember(&card["favicon"]);
    card.insert("url".into(), url.into());
    card.entry("imagePalette").or_insert(Value::Null);
    card.insert("imageId".into(), image);
    card.insert("faviconId".into(), favicon);
    if let Some(Value::Object(info)) = card.get_mut("twitch") {
        for k in ["avatar", "banner", "thumbnail"] {
            let id = remember(info.get(k).unwrap_or(&Value::Null));
            info.insert(format!("{k}Id"), id);
        }
    }
    json(StatusCode::OK, &Value::Object(card))
}

async fn fetch_image(url: &str) -> Option<(Bytes, String)> {
    let fetched = tokio::time::timeout(Duration::from_secs(8), crate::safe_fetch::get(url, "image/avif,image/webp,image/png,image/jpeg,image/gif,image/x-icon", Limit::Refuse(IMAGE_MAX))).await;
    let reply = fetched.ok()?.ok()?;
    let ty = reply.header("content-type").unwrap_or("").split(';').next().map(crate::js::trim).unwrap_or("").to_lowercase();
    let ty = if SERVABLE.contains(&ty.as_str()) { ty } else { sniffed(&reply.body, &ty)?.to_string() };
    (200..300).contains(&reply.status).then(|| (Bytes::from(reply.body), ty))
}

// Some CDNs, Twitch's among them, label every file binary/octet-stream.
fn sniffed(body: &[u8], ty: &str) -> Option<&'static str> {
    if !matches!(ty, "" | "application/octet-stream" | "binary/octet-stream") {
        return None;
    }
    match image::guess_format(body).ok()? {
        image::ImageFormat::Png => Some("image/png"),
        image::ImageFormat::Jpeg => Some("image/jpeg"),
        image::ImageFormat::Gif => Some("image/gif"),
        image::ImageFormat::WebP => Some("image/webp"),
        image::ImageFormat::Avif => Some("image/avif"),
        _ => None,
    }
}

pub(crate) async fn image(state: &Arc<State>, id: &str, host: &str, query: Option<&str>) -> Res {
    let q = crate::uploads::query(query);
    let reader = state.db.as_ref().and_then(|db| crate::uploads::signed_reader(state, &db.lock().unwrap(), &q, id, false, host)).flatten();
    if reader.is_none() {
        return json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required", "message": "A signed link is required." }));
    }
    if let Some((body, ty)) = crate::link_store::body(state, id) {
        return serve(Bytes::from(body), &ty);
    }
    match load(id, None).await {
        Some((body, ty)) => serve(body, &ty),
        None => json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })),
    }
}

fn cached(images: &Images, id: &str) -> Option<(Bytes, String)> {
    images.cached.iter().find(|(k, _, _, at)| k == id && at.elapsed() < MAX_AGE).map(|(_, body, ty, _)| (body.clone(), ty.clone()))
}

pub(crate) fn cached_url(url: &str) -> Option<(Bytes, String)> {
    cached(IMAGES.lock().unwrap().get_or_insert_default(), &image_id(url))
}

pub(crate) async fn fetch_url(url: &str) -> Option<(Bytes, String)> {
    load(&image_id(url), Some(url)).await
}

async fn load(id: &str, url: Option<&str>) -> Option<(Bytes, String)> {
    let mut rx = {
        let mut lock = IMAGES.lock().unwrap();
        let images = lock.get_or_insert_default();
        if let Some(hit) = cached(images, id) {
            return Some(hit);
        }
        let url = match url {
            Some(u) => u.to_string(),
            None => images.known.get(id)?,
        };
        match images.in_flight.get(id) {
            Some(rx) => rx.clone(),
            None => {
                let (tx, rx) = watch::channel(None);
                images.in_flight.insert(id.into(), rx.clone());
                let key = id.to_string();
                tokio::spawn(async move {
                    let got = fetch_image(&url).await;
                    if let Some((body, ty)) = &got {
                        hold(&key, body, ty);
                    }
                    IMAGES.lock().unwrap().get_or_insert_default().in_flight.remove(&key);
                    let _ = tx.send(Some(got));
                });
                rx
            }
        }
    };
    loop {
        if let Some(g) = rx.borrow().clone() {
            return g;
        }
        if rx.changed().await.is_err() {
            return None;
        }
    }
}

fn hold(key: &str, body: &Bytes, ty: &str) {
    let mut lock = IMAGES.lock().unwrap();
    let images = lock.get_or_insert_default();
    images.cached.retain(|(k, ..)| k != key);
    while images.cached.iter().map(|c| c.1.len()).sum::<usize>() + body.len() > IMAGES_BYTES_MAX && !images.cached.is_empty() {
        images.cached.remove(0);
    }
    images.cached.push((key.into(), body.clone(), ty.into(), Instant::now()));
}

pub(crate) fn serve(body: Bytes, ty: &str) -> Res {
    let len = body.len();
    let mut res = Response::new(full(body));
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(ty) {
        h.insert("content-type", v);
    }
    h.insert("content-length", HeaderValue::from(len));
    h.insert("cache-control", HeaderValue::from_static("private, max-age=3600"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("content-security-policy", HeaderValue::from_static("default-src 'none'; sandbox"));
    res
}

fn not_found() -> Res {
    json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }))
}

fn public_for_a_day(mut res: Res) -> Res {
    res.headers_mut().insert("cache-control", HeaderValue::from_static("public, max-age=86400"));
    res
}

pub(crate) fn game_icon_source(app_id: &str) -> String {
    format!("https://cdn.jsdelivr.net/gh/Gryt-chat/rich-presence@main/icons/{app_id}.avif")
}

pub(crate) async fn game_icon(app_id: &str) -> Res {
    let valid = (1..=32).contains(&app_id.len()) && app_id.bytes().all(|b| b.is_ascii_digit());
    let image = if valid { fetch_url(&game_icon_source(app_id)).await } else { None };
    match image {
        Some((body, ty)) => public_for_a_day(serve(body, &ty)),
        None => not_found(),
    }
}

type CardIcon = watch::Receiver<Option<Option<String>>>;

static CARD_ICONS: Mutex<Vec<(String, CardIcon)>> = Mutex::new(Vec::new());

fn card_icon_body(svg: &str) -> Option<String> {
    static SVG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^<svg[^>]*>([\s\S]*)</svg>\s*$").expect("a fixed pattern"));
    static UNSAFE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<script|\son[A-Za-z0-9_]+=|href=").expect("a fixed pattern"));
    let body = SVG.captures(svg)?.get(1)?.as_str();
    (!body.is_empty() && !UNSAFE.is_match(body)).then(|| body.to_string())
}

async fn fetch_card_icon(name: &str) -> Result<Option<String>, ()> {
    let url = format!("https://cdn.jsdelivr.net/npm/@phosphor-icons/core@2/assets/regular/{name}.svg");
    match tokio::time::timeout(Duration::from_secs(8), crate::safe_fetch::get(&url, "image/svg+xml", Limit::Refuse(16 * 1024))).await {
        Err(_) | Ok(Err(Failure::Failed(_))) => Err(()),
        Ok(Err(_)) => Ok(None),
        Ok(Ok(r)) if !(200..300).contains(&r.status) => Ok(None),
        Ok(Ok(r)) => Ok(card_icon_body(&String::from_utf8_lossy(&r.body))),
    }
}

pub(crate) async fn card_icon(name: &str) -> Res {
    if !(1..=48).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
        return not_found();
    }
    let mut rx = {
        let mut icons = CARD_ICONS.lock().unwrap();
        match icons.iter().find(|(k, _)| k == name) {
            Some((_, rx)) => rx.clone(),
            None => {
                if icons.len() >= 2000 {
                    icons.remove(0);
                }
                let (tx, rx) = watch::channel(None);
                icons.push((name.to_string(), rx.clone()));
                let key = name.to_string();
                tokio::spawn(async move {
                    let got = fetch_card_icon(&key).await;
                    if got.is_err() {
                        CARD_ICONS.lock().unwrap().retain(|(k, _)| *k != key);
                    }
                    let _ = tx.send(Some(got.unwrap_or(None)));
                });
                rx
            }
        }
    };
    let body = loop {
        if let Some(b) = rx.borrow().clone() {
            break b;
        }
        if rx.changed().await.is_err() {
            break None;
        }
    };
    match body {
        Some(body) => public_for_a_day(json(StatusCode::OK, &json!({ "body": body }))),
        None => not_found(),
    }
}

pub(crate) fn start() {
    tokio::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(300));
        loop {
            tick.tick().await;
            if let Some(p) = PREVIEWS.lock().unwrap().as_mut() {
                p.entries.retain(|(_, card, at)| at.elapsed() <= if answered(card) { MAX_AGE } else { FAILED_FRESH });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_drops_the_least_recently_remembered_url() {
        let mut known = Known::default();
        for i in 0..KNOWN_MAX {
            known.insert(format!("id-{i}"), format!("u{i}"));
        }
        known.insert("id-0".into(), "u0".into());
        known.insert("id-new".into(), "new".into());
        assert_eq!(known.urls.len(), KNOWN_MAX);
        assert_eq!((known.get("id-0").as_deref(), known.get("id-1"), known.get("id-new").as_deref()), (Some("u0"), None, Some("new")));
        for _ in 0..3 * KNOWN_MAX {
            known.insert("id-new".into(), "new".into());
        }
        assert!(known.order.len() <= 2 * KNOWN_MAX && known.urls.len() == KNOWN_MAX);
    }

    #[test]
    fn a_card_icon_is_the_svgs_inside_and_nothing_that_runs() {
        assert_eq!(card_icon_body("<svg xmlns=\"x\" viewBox=\"0 0 256 256\"><path d=\"M1 2\"/></svg>\n").as_deref(), Some("<path d=\"M1 2\"/>"));
        for svg in ["<svg><script>x</script></svg>", "<svg><path onload=\"x\"/></svg>", "<svg><a href=\"x\"/></svg>", "<svg></svg>", "<path/>", "<svg><path/></svg> trailing"] {
            assert_eq!(card_icon_body(svg), None, "{svg}");
        }
    }

    #[tokio::test]
    async fn icons_only_take_a_game_id_or_an_icon_name() {
        assert_eq!(game_icon("abc").await.status(), StatusCode::NOT_FOUND);
        assert_eq!(game_icon(&"1".repeat(33)).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(card_icon("Bad").await.status(), StatusCode::NOT_FOUND);
        assert_eq!(card_icon(&"a".repeat(49)).await.status(), StatusCode::NOT_FOUND);
        assert!(CARD_ICONS.lock().unwrap().is_empty());
    }

    #[test]
    fn youtube_links_go_to_the_maxres_still() {
        let still = "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg";
        for url in ["https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42", "https://youtu.be/dQw4w9WgXcQ", "https://www.youtube.com/shorts/dQw4w9WgXcQ"] {
            assert_eq!(youtube_thumbnail(url).as_deref(), Some(still), "{url}");
            assert_eq!(provider(url).map(|p| p.site), Some("YouTube"));
        }
        assert_eq!(youtube_thumbnail("https://www.youtube.com/watch?v=a%2F..%2Fb"), None);
        assert_eq!(youtube_thumbnail("https://github.com/tokio-rs/tokio"), None);
    }

    #[test]
    fn only_known_providers_skip_the_page() {
        let site = |u: &str| provider(u).map(|p| p.site);
        assert_eq!(site("https://vimeo.com/76979871"), Some("Vimeo"));
        assert_eq!(site("https://www.reddit.com/r/rust/comments/1/x/"), Some("Reddit"));
        assert_eq!(site("https://x.com/a/status/1"), Some("X"));
        assert_eq!(site("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"), None);
        assert_eq!(site("https://github.com/tokio-rs/tokio"), None);
        assert_eq!(site("https://notreddit.com/r/x"), None);
    }

    #[test]
    fn a_post_on_x_is_read_from_its_quote() {
        let html = r#"<blockquote class="twitter-tweet"><p lang="en" dir="ltr">Rust 1.83 is out &amp; it<br>ships <a href="https://t.co/x">const</a></p>&mdash; Rust (@rustlang)</blockquote>"#;
        assert_eq!(quote(html).as_deref(), Some("Rust 1.83 is out & it ships const"));
        assert_eq!(quote("<blockquote></blockquote>"), None);
    }

    #[test]
    fn a_fragment_is_the_same_link() {
        assert_eq!(normalise("https://Example.com:443/a?b=1#top").as_deref(), Some("https://example.com/a?b=1"));
    }
}
