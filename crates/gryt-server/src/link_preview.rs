use std::collections::{HashMap, VecDeque};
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
pub(crate) const FAILED_FRESH: Duration = Duration::from_secs(300);
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);
const CACHE_MAX: usize = 2000;
const PAGE_MAX: usize = 1_048_576;
const JSON_MAX: usize = 512 * 1024;
const IMAGE_MAX: usize = 5 * 1024 * 1024;
const KNOWN_MAX: usize = 4000;
const IMAGES_BYTES_MAX: usize = 64 * 1024 * 1024;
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

async fn fetch_preview(url: &str) -> Result<Map<String, Value>, String> {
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
        measure(&mut card).await;
        return Ok(card);
    }
    let fetched = tokio::time::timeout(Duration::from_secs(8), crate::safe_fetch::get(url, "text/html,application/xhtml+xml", Limit::Cut(PAGE_MAX))).await;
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
    measure(&mut card).await;
    Ok(card)
}

fn answered(card: &Map<String, Value>) -> bool {
    card["status"].as_u64().is_some_and(|s| (200..300).contains(&s))
}

type Pending = watch::Receiver<Option<Result<Map<String, Value>, String>>>;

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

pub(crate) async fn get(state: &State, auth: Option<&str>, host: &str, query: Option<&str>, ip: &str) -> Res {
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
    let Some(url) = q.get("url").cloned().flatten().filter(|u| !u.is_empty()) else {
        return json(StatusCode::BAD_REQUEST, &json!({ "error": "missing_url", "message": "URL parameter is required" }));
    };
    if let Err(reason) = crate::safe_fetch::check(&url).await {
        let message = if reason == "blocked_host" { "Private URLs are not allowed" } else { "Invalid URL" };
        return json(StatusCode::BAD_REQUEST, &json!({ "error": reason, "message": message }));
    }
    let mut rx = {
        let mut lock = PREVIEWS.lock().unwrap();
        let previews = lock.get_or_insert_default();
        let fresh = previews.entries.iter().find(|(u, card, at)| *u == url && at.elapsed() < if answered(card) { FRESH } else { FAILED_FRESH });
        if let Some((_, card, _)) = fresh {
            return reply(card.clone());
        }
        match previews.in_flight.get(&url) {
            Some(rx) => rx.clone(),
            None => {
                if let Some(res) = crate::api::limited(state, ip, "http:outbound", &crate::api::OUTBOUND) {
                    return res;
                }
                let (tx, rx) = watch::channel(None);
                previews.in_flight.insert(url.clone(), rx.clone());
                let u = url.clone();
                tokio::spawn(async move {
                    let result = fetch_preview(&u).await;
                    let mut lock = PREVIEWS.lock().unwrap();
                    let previews = lock.get_or_insert_default();
                    previews.in_flight.remove(&u);
                    if let Ok(card) = &result {
                        previews.entries.retain(|(k, _, _)| *k != u);
                        if previews.entries.len() >= CACHE_MAX {
                            previews.entries.remove(0);
                        }
                        previews.entries.push((u.clone(), card.clone(), Instant::now()));
                    }
                    let _ = tx.send(Some(result));
                });
                rx
            }
        }
    };
    let result = loop {
        if let Some(r) = rx.borrow().clone() {
            break r;
        }
        if rx.changed().await.is_err() {
            break Err("dropped".into());
        }
    };
    match result {
        Ok(card) => reply(card),
        Err(e) => {
            let lock = PREVIEWS.lock().unwrap();
            let previous = lock.as_ref().and_then(|p| p.entries.iter().find(|(u, card, at)| *u == url && answered(card) && at.elapsed() < MAX_AGE).map(|e| e.1.clone()));
            drop(lock);
            match previous {
                Some(card) => {
                    eprintln!("[link-preview] refresh failed, serving the previous card {url}");
                    reply(card)
                }
                None => {
                    eprintln!("Link preview fetch failed: {url} {e}");
                    json(StatusCode::BAD_GATEWAY, &json!({ "error": "fetch_failed", "message": "Failed to fetch link preview" }))
                }
            }
        }
    }
}

fn reply(mut card: Map<String, Value>) -> Res {
    let image = remember(&card["image"]);
    let favicon = remember(&card["favicon"]);
    card.insert("imageId".into(), image);
    card.insert("faviconId".into(), favicon);
    json(StatusCode::OK, &Value::Object(card))
}

async fn fetch_image(url: &str) -> Option<(Bytes, String)> {
    let fetched = tokio::time::timeout(Duration::from_secs(8), crate::safe_fetch::get(url, "image/avif,image/webp,image/png,image/jpeg,image/gif,image/x-icon", Limit::Refuse(IMAGE_MAX))).await;
    let reply = fetched.ok()?.ok()?;
    let ty = reply.header("content-type").unwrap_or("").split(';').next().map(crate::js::trim).unwrap_or("").to_lowercase();
    ((200..300).contains(&reply.status) && SERVABLE.contains(&ty.as_str())).then(|| (Bytes::from(reply.body), ty))
}

pub(crate) async fn image(state: &Arc<State>, id: &str, host: &str, query: Option<&str>) -> Res {
    let q = crate::uploads::query(query);
    let reader = state.db.as_ref().and_then(|db| crate::uploads::signed_reader(state, &db.lock().unwrap(), &q, id, false, host)).flatten();
    if reader.is_none() {
        return json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required", "message": "A signed link is required." }));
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
                    let mut lock = IMAGES.lock().unwrap();
                    let images = lock.get_or_insert_default();
                    images.in_flight.remove(&key);
                    if let Some((body, ty)) = &got {
                        images.cached.retain(|(k, ..)| *k != key);
                        while images.cached.iter().map(|c| c.1.len()).sum::<usize>() + body.len() > IMAGES_BYTES_MAX && !images.cached.is_empty() {
                            images.cached.remove(0);
                        }
                        images.cached.push((key, body.clone(), ty.clone(), Instant::now()));
                    }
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
}
