//! `routes/linkPreview.ts` with `utils/linkResolvers.ts` and `utils/previewImages.ts`: a card for
//! a pasted link, its picture and icon served from here so a client never contacts the site.
//! shortcut: a page is read to 1 MB and cut at its first `</head>`, where TS stops at the chunk
//! that holds it, so a tag just past the head can show in TS and not here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use bytes::Bytes;
use hyper::header::HeaderValue;
use hyper::{Response, StatusCode};
use serde_json::{Map, Value, json};
use sha2::Digest;
use tokio::sync::watch;

use crate::http::{Res, State, full, json};
use crate::safe_fetch::{Failure, Limit};

const FRESH: Duration = Duration::from_secs(3600);
const FAILED_FRESH: Duration = Duration::from_secs(300);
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

/// `summaryToText`: tags out, a few entities in, collapsed and cut to 300 with an ellipsis.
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

/// `makerWorldModelId`: the number in front of the slug after `models`.
fn maker_world_id(url: &url::Url) -> Option<String> {
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let slug = parts.get(parts.iter().position(|p| *p == "models")? + 1)?;
    let digits: String = slug.chars().take_while(char::is_ascii_digit).collect();
    let rest = &slug[digits.len()..];
    (!digits.is_empty() && (rest.is_empty() || rest.starts_with('-'))).then_some(digits)
}

/// `fetchJson` for a resolver: the guarded fetch, one retry past a Cloudflare challenge.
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

/// The MakerWorld resolver, for pages that answer us with a challenge.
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
        // `searchParams.set`: the first one replaced in place, any others dropped, else appended.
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

/// `measureIfUnsized`: the card reserves the picture's shape, so a picture with no size is measured.
async fn measure(card: &mut Map<String, Value>) {
    let Some(image) = card["image"].as_str().map(String::from) else { return };
    if !card["imageWidth"].is_null() || !card["imageHeight"].is_null() || crate::safe_fetch::check(&image).await.is_err() {
        return;
    }
    let meta = crate::media_metadata::metadata(&image).await;
    card.insert("imageWidth".into(), meta["width"].clone());
    card.insert("imageHeight".into(), meta["height"].clone());
}

/// `fetchPreview`. Err is a fetch that threw, which the route answers with a 502.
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
struct Images {
    known: Vec<(String, String)>,
    cached: Vec<(String, Bytes, String, Instant)>,
    in_flight: HashMap<String, watch::Receiver<Option<Option<(Bytes, String)>>>>,
}

static PREVIEWS: Mutex<Option<Previews>> = Mutex::new(None);
static IMAGES: Mutex<Option<Images>> = Mutex::new(None);

/// `previewImageId`: a short hash of the URL, so a client can only ask for what a preview named.
fn image_id(url: &str) -> String {
    format!("lp-{}", &base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(url.as_bytes()))[..32])
}

fn remember(url: &Value) -> Value {
    let Some(url) = url.as_str().filter(|u| !u.is_empty()) else { return Value::Null };
    let id = image_id(url);
    let mut images = IMAGES.lock().unwrap();
    let images = images.get_or_insert_default();
    images.known.retain(|(k, _)| *k != id);
    if images.known.len() >= KNOWN_MAX {
        images.known.remove(0);
    }
    images.known.push((id.clone(), url.into()));
    id.into()
}

/// The route: token, `use_link_previews`, the URL check, then the cache. Only a fetch that
/// starts upstream is charged to `http:outbound`; a hit or joining one in flight is free.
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

/// The card plus ids for its picture and icon; `image` and `favicon` stay for older clients.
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

/// `GET /api/link-preview/image/:id`: an `<img>` can't send the token, so this takes a signed link.
pub(crate) async fn image(state: &Arc<State>, id: &str, host: &str, query: Option<&str>) -> Res {
    let q = crate::uploads::query(query);
    let reader = state.db.as_ref().and_then(|db| crate::uploads::signed_reader(state, &db.lock().unwrap(), &q, id, false, host)).flatten();
    if reader.is_none() {
        return json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required", "message": "A signed link is required." }));
    }
    let mut rx = {
        let mut lock = IMAGES.lock().unwrap();
        let images = lock.get_or_insert_default();
        if let Some((_, body, ty, _)) = images.cached.iter().find(|(k, _, _, at)| k == id && at.elapsed() < MAX_AGE) {
            return serve(body.clone(), ty);
        }
        let Some(url) = images.known.iter().find(|(k, _)| k == id).map(|(_, u)| u.clone()) else { return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })) };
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
    let got = loop {
        if let Some(g) = rx.borrow().clone() {
            break g;
        }
        if rx.changed().await.is_err() {
            break None;
        }
    };
    match got {
        Some((body, ty)) => serve(body, &ty),
        None => json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })),
    }
}

fn serve(body: Bytes, ty: &str) -> Res {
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

/// `sweep`, every five minutes: answered cards kept a day, the rest five minutes.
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
