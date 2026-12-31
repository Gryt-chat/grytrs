use std::sync::OnceLock;
use std::time::Duration;

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{HeaderMap, Response, StatusCode};
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::http::{Res, State, full, json};
use crate::safe_fetch::Limit;

const BTTV_API: &str = "https://api.betterttv.net/3";
const BTTV_CDN: &str = "https://cdn.betterttv.net/emote";
const FFZ_ROOM_API: &str = "https://api.frankerfacez.com/v1/room";
const GG: &str = "https://emoji.gg";
const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0 Safari/537.36";
const USER_PAGES: usize = 40;
const BODY_MAX: usize = 64 * 1024 * 1024;

struct Got {
    status: u16,
    body: Vec<u8>,
}

async fn fetch(url: &str, accept: &str) -> Result<Got, Res> {
    match crate::safe_fetch::get(url, accept, Limit::Refuse(BODY_MAX)).await {
        Ok(r) => Ok(Got { status: r.status, body: r.body }),
        Err(_) => Err(json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "fetch failed" }))),
    }
}

async fn fetch_file(url: &str, max: i64, error: &str) -> Res {
    match crate::safe_fetch::get(url, "*/*", Limit::Refuse(usize::try_from(max).unwrap_or(0))).await {
        Ok(r) => file(Got { status: r.status, body: r.body }, max, error),
        Err(crate::safe_fetch::Failure::TooLarge) => json(StatusCode::PAYLOAD_TOO_LARGE, &json!({ "error": "emoji_too_large", "message": format!("Emoji is larger than max allowed ({max} bytes)."), "maxBytes": max })),
        Err(_) => json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "fetch failed" })),
    }
}

fn ok(s: u16) -> bool {
    (200..300).contains(&s)
}

fn status(s: u16) -> StatusCode {
    StatusCode::from_u16(s).unwrap_or(StatusCode::BAD_GATEWAY)
}

fn bttv_id(id: &str) -> bool {
    (20..=30).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn emoji_max(state: &State) -> i64 {
    state.db.as_ref().and_then(|db| db.lock().unwrap().query_row("SELECT emoji_max_bytes FROM server_config WHERE id = 'config'", [], |r| r.get::<_, Option<i64>>(0)).ok().flatten()).unwrap_or(2 * 1024 * 1024)
}

fn file(got: Got, max: i64, error: &str) -> Res {
    if !ok(got.status) {
        return json(status(got.status), &json!({ "error": error, "message": format!("CDN returned {}", got.status) }));
    }
    if got.body.len() as i64 > max {
        return json(StatusCode::PAYLOAD_TOO_LARGE, &json!({ "error": "emoji_too_large", "message": format!("Emoji is larger than max allowed ({max} bytes)."), "bytes": got.body.len(), "maxBytes": max }));
    }
    let Some(ty) = crate::upload_post::sniff(&got.body).filter(|t| t.starts_with("image/")) else {
        return json(StatusCode::UNSUPPORTED_MEDIA_TYPE, &json!({ "error": "not_an_image", "message": "The CDN didn't return an image." }));
    };
    let len = got.body.len();
    let mut res = Response::new(full(Bytes::from(got.body)));
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("no-store"));
    h.insert("content-length", HeaderValue::from(len));
    h.insert("content-type", HeaderValue::from_static(ty));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    res
}

fn listing(data: &Value) -> Value {
    let pick = |list: &Value| -> Vec<Value> {
        list.as_array().into_iter().flatten().map(|e| Value::Object(["id", "code", "imageType", "animated"].iter().filter_map(|k| e.get(*k).map(|v| ((*k).to_string(), v.clone()))).collect())).collect()
    };
    let name = data.get("displayName").filter(|v| crate::js::truthy(Some(v))).or_else(|| data.get("name"));
    let mut m = Map::new();
    if let Some(n) = name {
        m.insert("username".into(), n.clone());
    }
    m.insert("channelEmotes".into(), pick(&data["channelEmotes"]).into());
    m.insert("sharedEmotes".into(), pick(&data["sharedEmotes"]).into());
    Value::Object(m)
}

pub(crate) fn encode_component(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn decode_entities(v: &str) -> String {
    v.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#039;", "'").replace("&#39;", "'").replace("&#x27;", "'").replace("&#X27;", "'")
}

struct Res2 {
    user_card: Regex,
    pack_entry: Regex,
    og_image: Regex,
    og_title: Regex,
    user_count: Regex,
    alt_suffix: Regex,
    lead_digits: Regex,
    pack_suffix: Regex,
    emoji_suffix: Regex,
}

fn res() -> &'static Res2 {
    static R: OnceLock<Res2> = OnceLock::new();
    R.get_or_init(|| {
        let ws = crate::page_metadata::WS;
        let re = |p: &str| Regex::new(p).expect("fixed");
        Res2 {
            user_card: re(&format!(r#"data-src="(https://cdn[0-9]*\.emoji\.gg/emojis/[^"]+)"[^>]*?[{ws}]alt="([^"]*)""#)),
            pack_entry: re(r#"(?s)href="https://emoji\.gg/emoji/[^"]+".*?<img[^>]*?src="(https://cdn[0-9]*\.emoji\.gg/emojis/[^"]+)""#),
            og_image: re(&format!(r#"<meta[{ws}]+property="og:image"[{ws}]+content="(https://cdn[0-9]*\.emoji\.gg/emojis/[^"]+)""#)),
            og_title: re(&format!(r#"<meta[{ws}]+property="og:title"[{ws}]+content="([^"]*)""#)),
            user_count: re(&format!(r#"Emojis[{ws}]*<span[^>]*\beg-creator-tab-count\b[^>]*>[{ws}]*([0-9,]+)[{ws}]*</span>"#)),
            alt_suffix: re(&format!(r"(?i)[{ws}]+Emoji$")),
            lead_digits: re(r"^[0-9]+[-_]+"),
            pack_suffix: re(&format!(r"(?i)[{ws}]*-[{ws}]*Emoji Pack$")),
            emoji_suffix: re(&format!(r"(?i)[{ws}]*-[{ws}]*Discord Emoji$")),
        }
    })
}

fn slug_ok(s: &str) -> bool {
    (1..=100).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn to_emote(url: &str, alt: Option<&str>) -> Option<Value> {
    let filename = url.rsplit('/').next()?.split('?').next()?;
    let dot = filename.rfind('.').filter(|&d| d > 0)?;
    let (slug, ext) = (&filename[..dot], filename[dot + 1..].to_lowercase());
    if !slug_ok(slug) {
        return None;
    }
    let r = res();
    let from_alt = alt.map(|a| crate::js::trim(&r.alt_suffix.replace(&decode_entities(a), "")).to_string()).unwrap_or_default();
    let stripped = r.lead_digits.replace(slug, "");
    let from_file = if stripped.is_empty() { slug.to_string() } else { stripped.into_owned() };
    Some(json!({ "id": slug, "code": if from_alt.is_empty() { from_file } else { from_alt }, "imageType": ext, "animated": ext == "gif", "url": url }))
}

async fn page(url: &str) -> Result<Option<String>, Res> {
    let got = crate::safe_fetch::get_as(url, "text/html", Limit::Refuse(BODY_MAX), UA).await;
    match got {
        Ok(r) if ok(r.status) => Ok(Some(String::from_utf8_lossy(&r.body).into_owned())),
        Ok(_) => Ok(None),
        Err(_) => Err(json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "fetch failed" }))),
    }
}

async fn user_pages<F, Fut>(name: &str, mut get: F) -> Result<Option<Value>, Res>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Result<Option<String>, Res>>,
{
    let r = res();
    let (mut collected, mut seen): (Vec<Value>, Vec<String>) = (Vec::new(), Vec::new());
    let (mut expected, mut truncated): (Option<f64>, bool) = (None, false);
    for n in 0..USER_PAGES {
        let html = match get(format!("{GG}/user/{}?page={n}&sort=recent", encode_component(name))).await? {
            None if n == 0 => return Ok(None),
            None => break,
            Some(h) => h,
        };
        if expected.is_none()
            && let Some(c) = r.user_count.captures(&html)
        {
            expected = Some(crate::polls::js_number(&Value::String(c[1].replace(',', ""))));
        }
        let fresh: Vec<Value> = r.user_card.captures_iter(&html).filter_map(|c| to_emote(&decode_entities(&c[1]), Some(&c[2]))).filter(|e| !seen.iter().any(|s| e["id"] == *s.as_str())).collect();
        let added = fresh.len();
        for e in fresh {
            seen.push(e["id"].as_str().unwrap_or("").to_string());
            collected.push(e);
        }
        if added == 0 || expected.is_some_and(|x| collected.len() as f64 >= x) {
            break;
        }
        if n + 1 >= USER_PAGES {
            truncated = true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Ok(Some(json!({ "title": name, "total": expected.map(crate::moderation::js_number), "truncated": truncated, "emotes": collected })))
}

pub(crate) async fn get(state: &State, segments: &[String], query: Option<&str>) -> Option<Res> {
    let seg: Vec<&str> = segments.iter().map(String::as_str).collect();
    Some(match seg.as_slice() {
        ["bttv", "file", id] => {
            if !bttv_id(id) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_emote_id" })));
            }
            fetch_file(&format!("{BTTV_CDN}/{id}/3x"), emoji_max(state), "bttv_cdn_fetch_failed").await
        }
        ["bttv", "emote", id] => {
            if !bttv_id(id) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_emote_id" })));
            }
            let mut data = None;
            for path in [format!("/emotes/shared/{id}"), format!("/emotes/{id}")] {
                match fetch(&format!("{BTTV_API}{path}"), "*/*").await {
                    Err(res) => return Some(res),
                    Ok(g) if ok(g.status) => {
                        if let Ok(v @ (Value::Object(_) | Value::Array(_))) = serde_json::from_slice::<Value>(&g.body) {
                            data = Some(v);
                            break;
                        }
                    }
                    Ok(_) => {}
                }
            }
            let Some(d) = data else { return Some(json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": "BetterTTV emote not found." }))) };
            let code = d["code"].as_str().unwrap_or("").to_string();
            let image_type = d["imageType"].as_str().unwrap_or("png").to_string();
            let animated = d["animated"].as_bool().unwrap_or(image_type.to_lowercase() == "gif");
            if code.is_empty() {
                return Some(json(StatusCode::BAD_GATEWAY, &json!({ "error": "invalid_bttv_response", "message": "BetterTTV returned an invalid emote payload." })));
            }
            json(StatusCode::OK, &json!({ "emote": { "id": d["id"].as_str().unwrap_or(id), "code": code, "imageType": image_type, "animated": animated } }))
        }
        ["bttv", "user", id] => {
            if !bttv_id(id) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_user_id" })));
            }
            match fetch(&format!("{BTTV_API}/users/{id}"), "*/*").await {
                Err(res) => res,
                Ok(g) if !ok(g.status) => json(status(g.status), &json!({ "error": "bttv_fetch_failed", "message": format!("BetterTTV returned {}", g.status) })),
                Ok(g) => match serde_json::from_slice::<Value>(&g.body) {
                    Ok(d) => json(StatusCode::OK, &listing(&d)),
                    Err(e) => json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": e.to_string() })),
                },
            }
        }
        ["bttv", "twitch", login] => {
            let valid = (3..=25).contains(&login.len()) && login.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            if !valid {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_twitch_login" })));
            }
            let room = match fetch(&format!("{FFZ_ROOM_API}/{}", encode_component(&login.to_lowercase())), "*/*").await {
                Ok(g) => g,
                Err(res) => return Some(res),
            };
            let twitch = ok(room.status).then(|| serde_json::from_slice::<Value>(&room.body).ok()).flatten().and_then(|v| v["room"]["twitch_id"].as_f64());
            let Some(twitch) = twitch else { return Some(json(StatusCode::NOT_FOUND, &json!({ "error": "twitch_channel_not_found", "message": "No Twitch channel by that name." }))) };
            match fetch(&format!("{BTTV_API}/cached/users/twitch/{}", crate::moderation::js_number(twitch)), "*/*").await {
                Err(res) => res,
                Ok(g) if g.status == 404 => json(StatusCode::NOT_FOUND, &json!({ "error": "bttv_user_not_found", "message": "That channel has no BetterTTV emotes." })),
                Ok(g) if !ok(g.status) => json(status(g.status), &json!({ "error": "bttv_fetch_failed", "message": format!("BetterTTV returned {}", g.status) })),
                Ok(g) => json(StatusCode::OK, &listing(&serde_json::from_slice(&g.body).unwrap_or(Value::Null))),
            }
        }
        ["emojigg", "user", name] => {
            if crate::js::len(name) == 0 || crate::js::len(name) > 64 || name.contains(['/', '?', '#']) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_username" })));
            }
            match user_pages(name, |url| async move { page(&url).await }).await {
                Err(res) => res,
                Ok(None) => json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": "emoji.gg did not return that profile." })),
                Ok(Some(v)) => json(StatusCode::OK, &v),
            }
        }
        ["emojigg", "pack", slug] => {
            if !slug_ok(slug) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_slug" })));
            }
            let html = match page(&format!("{GG}/pack/{slug}")).await {
                Err(res) => return Some(res),
                Ok(None) => return Some(json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": "emoji.gg did not return that pack." }))),
                Ok(Some(h)) => h,
            };
            let r = res();
            let title = r.og_title.captures(&html).filter(|c| !c[1].is_empty()).map(|c| r.pack_suffix.replace(&decode_entities(&c[1]), "").into_owned());
            let mut emotes: Vec<Value> = Vec::new();
            for e in r.pack_entry.captures_iter(&html).filter_map(|c| to_emote(&decode_entities(&c[1]), None)) {
                if !emotes.iter().any(|x| x["id"] == e["id"]) {
                    emotes.push(e);
                }
            }
            json(StatusCode::OK, &json!({ "title": title.unwrap_or_else(|| slug.to_string()), "total": null, "truncated": false, "emotes": emotes }))
        }
        ["emojigg", "emoji", slug] => {
            if !slug_ok(slug) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_slug" })));
            }
            let html = match page(&format!("{GG}/emoji/{slug}")).await {
                Err(res) => return Some(res),
                Ok(None) => return Some(json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": "emoji.gg did not return that emoji." }))),
                Ok(Some(h)) => h,
            };
            let r = res();
            let Some(mut emote) = r.og_image.captures(&html).and_then(|c| to_emote(&decode_entities(&c[1]), None)) else {
                return Some(json(StatusCode::BAD_GATEWAY, &json!({ "error": "parse_failed", "message": "Could not find the emoji file on that page." })));
            };
            if let Some(c) = r.og_title.captures(&html) {
                let cleaned = crate::js::trim(&r.emoji_suffix.replace(&decode_entities(&c[1]), "")).to_string();
                if !cleaned.is_empty() {
                    emote["code"] = cleaned.into();
                }
            }
            json(StatusCode::OK, &json!({ "title": emote["code"], "total": 1, "truncated": false, "emotes": [emote] }))
        }
        ["emojigg", "file"] => {
            let q = crate::uploads::query(query);
            let url = q.get("url").cloned().flatten().unwrap_or_default();
            static CDN: OnceLock<Regex> = OnceLock::new();
            let cdn = CDN.get_or_init(|| Regex::new(r"^https://cdn[0-9]*\.emoji\.gg/emojis/[A-Za-z0-9_-]+\.(png|gif|webp|jpe?g|avif)$").expect("fixed"));
            if !cdn.is_match(&url) {
                return Some(json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_url" })));
            }
            fetch_file(&url, emoji_max(state), "emojigg_cdn_fetch_failed").await
        }
        _ => return None,
    })
}

pub(crate) async fn bttv_import(state: &State, headers: &HeaderMap, body: Incoming) -> Res {
    let header = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
    let p = match crate::api::bearer(state, &db.lock().unwrap(), header("authorization").as_deref(), &header("host").unwrap_or("unknown".into())) {
        Ok(p) => p,
        Err(res) => return res,
    };
    let body = match crate::json_body::read(headers, body, 100 * 1024).await {
        Ok(v) => v,
        Err(res) => return res,
    };
    let Some(emotes) = body.get("emotes").and_then(Value::as_array).filter(|e| !e.is_empty()) else {
        return json(StatusCode::BAD_REQUEST, &json!({ "error": "emotes_required", "message": "Provide an array of emotes to import." }));
    };
    if let Err(res) = crate::api::may(&db.lock().unwrap(), &p, "manage_emojis") {
        return res;
    }
    let max = emoji_max(state);
    let mut results: Vec<Value> = Vec::new();
    for e in emotes {
        let name = e["name"].as_str().map(|n| crate::js::trim(n).to_string()).unwrap_or_default();
        if name.is_empty() || !(2..=32).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            let mut r = Map::new();
            if let Some(shown) = if name.is_empty() { e.get("code").cloned() } else { Some(name.into()) } {
                r.insert("name".into(), shown);
            }
            for (k, v) in [("ok", json!(false)), ("error", json!("invalid_name")), ("message", json!("Invalid emoji name."))] {
                r.insert(k.into(), v);
            }
            results.push(Value::Object(r));
            continue;
        }
        let Some(id) = e["id"].as_str().filter(|i| bttv_id(i)) else {
            results.push(json!({ "name": name, "ok": false, "error": "invalid_bttv_id", "message": "Invalid BetterTTV emote ID." }));
            continue;
        };
        let got = match crate::safe_fetch::get(&format!("{BTTV_CDN}/{id}/3x"), "*/*", Limit::Refuse(usize::try_from(max).unwrap_or(0))).await {
            Ok(g) if ok(g.status) => Ok(g.body),
            Ok(g) => {
                results.push(json!({ "name": name, "ok": false, "error": "cdn_fetch_failed", "message": format!("CDN returned {}", g.status) }));
                continue;
            }
            Err(crate::safe_fetch::Failure::TooLarge) => {
                results.push(json!({ "name": name, "ok": false, "error": "emoji_too_large", "message": format!("Emoji is larger than max allowed ({max} bytes).") }));
                continue;
            }
            Err(_) => Err("fetch failed".to_string()),
        };
        let ty = e["imageType"].as_str().unwrap_or("");
        let mime = if ty == "gif" || ty == "webp" { format!("image/{ty}") } else { "image/png".into() };
        let processed = match got {
            Ok(bytes) => crate::emojis::process(state, &bytes, &mime).await,
            Err(e) => Err(e),
        };
        let stored = processed.and_then(|(body, mime, ext)| crate::emojis::keep(state, &name, &p.server_user_id, &body, &mime, &ext));
        match stored {
            Ok(id) => results.push(json!({ "name": name, "file_id": id, "ok": true })),
            Err(err) => {
                eprintln!("[BttvImport] Failed to import emote: {} {err}", e["code"]);
                results.push(json!({ "name": name, "ok": false, "error": "processing_failed", "message": "Failed to process image." }));
            }
        }
    }
    let done = results.iter().filter(|r| r["ok"] == true).count();
    if done > 0 {
        for c in crate::roles_admin::verified(state) {
            c.emit_args("server:emojis:updated", vec![]);
        }
    }
    json(if done > 0 { StatusCode::CREATED } else { StatusCode::BAD_REQUEST }, &json!({ "results": results }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(from: usize, to: usize) -> String {
        (from..to).map(|i| format!(r#"<img data-src="https://cdn3.emoji.gg/emojis/{i}-cat{i}.png" class="e" alt="Cat{i} Emoji">"#)).collect()
    }

    async fn run(pages: Vec<String>) -> (Value, Vec<String>) {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        let got = user_pages("someone", move |url| {
            log.lock().unwrap().push(url.clone());
            let n: usize = url.split("page=").nth(1).and_then(|s| s.split('&').next()).and_then(|s| s.parse().ok()).unwrap_or(0);
            let html = pages.get(n).cloned();
            async move { Ok(html) }
        })
        .await;
        let Ok(Some(v)) = got else { panic!("expected a listing") };
        let asked = asked.lock().unwrap().clone();
        (v, asked)
    }

    #[tokio::test]
    async fn a_user_listing_reads_every_page_up_to_the_profile_count() {
        let first = format!(r#"<button>Emojis <span>0</span></button><a>Emojis <span class="eg-creator-tab-count">30</span></a>{}"#, cards(0, 24));
        let (v, asked) = run(vec![first, cards(24, 30), cards(0, 24)]).await;
        assert_eq!(v["emotes"].as_array().unwrap().len(), 30);
        assert_eq!(v["total"], 30);
        assert_eq!(v["truncated"], false);
        assert_eq!(asked.len(), 2);
        assert!(asked[1].ends_with("/user/someone?page=1&sort=recent"));
    }

    #[tokio::test]
    async fn without_a_count_paging_stops_at_a_page_with_nothing_new() {
        let (v, asked) = run(vec![cards(0, 24), cards(24, 48), cards(24, 48)]).await;
        assert_eq!(v["emotes"].as_array().unwrap().len(), 48);
        assert_eq!(v["total"], Value::Null);
        assert_eq!(asked.len(), 3);
    }

    #[test]
    fn a_cdn_file_is_served_only_as_the_image_it_sniffs_as() {
        let served = file(Got { status: 200, body: b"GIF89a....".to_vec() }, 1024, "x");
        assert_eq!(served.headers()["content-type"], "image/gif");
        assert_eq!(served.headers()["x-content-type-options"], "nosniff");
        let page = file(Got { status: 200, body: b"<html><script></script>".to_vec() }, 1024, "x");
        assert_eq!(page.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
}
