//! `GET /api/oembed` (`routes/oembed.ts`): a player's embed, from a known endpoint or the one
//! the page advertises. Every endpoint is checked before it's fetched, since a page picks it.
//! shortcut: discovery reads to 1 MB and cuts at the first `</head>`, as link previews do.

use std::sync::OnceLock;
use std::time::Duration;

use hyper::StatusCode;
use regex::Regex;
use serde_json::{Map, Value, json};

use crate::http::{Res, State, json};
use crate::safe_fetch::Limit;

const TIMEOUT: Duration = Duration::from_secs(6);
const PAGE_MAX: usize = 1_048_576;
/// TS reads the JSON whole; this bounds a response from somebody else's server.
const JSON_MAX: usize = 16 * 1024 * 1024;

fn as_string(v: Option<&Value>) -> Value {
    v.and_then(Value::as_str).filter(|s| !crate::js::trim(s).is_empty()).map_or(Value::Null, Value::from)
}

/// `asNumber`: a number as it is, or a string's leading integer, as several providers send.
fn as_number(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Number(n)) => n.as_f64().map_or(Value::Null, crate::moderation::js_number),
        Some(Value::String(s)) => {
            let t = crate::js::trim(s);
            let (neg, t) = t.strip_prefix('-').map_or((false, t.strip_prefix('+').unwrap_or(t)), |r| (true, r));
            let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<f64>().map_or(Value::Null, |n| crate::moderation::js_number(if neg { -n } else { n }))
        }
        _ => Value::Null,
    }
}

fn pick(json: &Value, url: &str) -> Option<Value> {
    let r = json.as_object()?;
    let html = as_string(r.get("html"));
    if html.is_null() {
        return None;
    }
    let mut out = Map::new();
    for (k, v) in [
        ("html", html),
        ("providerName", as_string(r.get("provider_name"))),
        ("type", as_string(r.get("type"))),
        ("width", as_number(r.get("width"))),
        ("height", as_number(r.get("height"))),
        ("thumbnailUrl", as_string(r.get("thumbnail_url"))),
        ("thumbnailWidth", as_number(r.get("thumbnail_width"))),
        ("thumbnailHeight", as_number(r.get("thumbnail_height"))),
        ("title", as_string(r.get("title"))),
        ("authorName", as_string(r.get("author_name"))),
        ("authorUrl", as_string(r.get("author_url"))),
        ("url", url.into()),
    ] {
        out.insert(k.into(), v);
    }
    Some(Value::Object(out))
}

/// `getKnownOEmbedEndpoint`: the providers that want their own parameters.
fn known(url: &str, theme: Option<&str>) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let base = match host {
        "x.com" | "twitter.com" => "https://publish.twitter.com/oembed",
        "soundcloud.com" | "on.soundcloud.com" => "https://soundcloud.com/oembed",
        "open.spotify.com" => "https://open.spotify.com/oembed",
        "tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com" => "https://www.tiktok.com/oembed",
        "reddit.com" | "old.reddit.com" => "https://www.reddit.com/oembed",
        "bsky.app" => "https://embed.bsky.app/oembed",
        _ => return None,
    };
    let mut e = url::Url::parse(base).ok()?;
    {
        let mut q = e.query_pairs_mut();
        match base {
            "https://publish.twitter.com/oembed" => {
                q.append_pair("url", url).append_pair("dnt", "true").append_pair("omit_script", "true");
                if let Some(t) = theme.filter(|t| matches!(*t, "dark" | "light")) {
                    q.append_pair("theme", t);
                }
            }
            "https://soundcloud.com/oembed" => {
                q.append_pair("format", "json").append_pair("url", url);
            }
            _ => {
                q.append_pair("url", url);
            }
        }
    }
    Some(e.to_string())
}

/// `discoverOEmbedEndpoint`: the `<link type="application/json+oembed">` in the page's head.
async fn discover(page: &str) -> Option<String> {
    let reply = tokio::time::timeout(TIMEOUT, crate::safe_fetch::get(page, "text/html,application/xhtml+xml", Limit::Cut(PAGE_MAX))).await.ok()?.ok()?;
    if !(200..300).contains(&reply.status) {
        return None;
    }
    let text = String::from_utf8_lossy(&reply.body);
    let html = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let html = html.find("</head>").map_or(html, |i| &html[..i + 7]);
    static RES: OnceLock<[Regex; 3]> = OnceLock::new();
    let ws = crate::page_metadata::WS;
    let [link, ty, href] = RES.get_or_init(|| {
        let re = |p: &str| Regex::new(p).expect("fixed");
        [re(r"(?i)<link\b[^>]*>"), re(&format!(r#"(?i)type[{ws}]*=[{ws}]*["']?application/json\+oembed"#)), re(&format!(r#"(?i)href[{ws}]*=[{ws}]*(?:"([^"]*)"|'([^']*)'|([^{ws}"'>]+))"#))]
    });
    for tag in link.find_iter(html).map(|m| m.as_str()).filter(|t| ty.is_match(t)) {
        let raw = href.captures(tag).and_then(|c| c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)).map(|m| m.as_str().replace("&amp;", "&")));
        let Some(raw) = raw.filter(|r| !r.is_empty()) else { continue };
        return url::Url::parse(&reply.final_url).ok()?.join(&raw).ok().map(|u| u.to_string());
    }
    None
}

/// The route: token, `use_link_previews`, the URL check, the endpoint and its own check.
pub(crate) async fn get(state: &State, auth: Option<&str>, host: &str, query: Option<&str>) -> Res {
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
    let theme = q.get("theme").cloned().flatten();
    let endpoint = match known(&url, theme.as_deref()) {
        Some(e) => Some(e),
        None => discover(&url).await,
    };
    let Some(endpoint) = endpoint else {
        return json(StatusCode::NOT_FOUND, &json!({ "error": "unsupported_url", "message": "No oEmbed provider for this URL" }));
    };
    if crate::safe_fetch::check(&endpoint).await.is_err() {
        return json(StatusCode::BAD_REQUEST, &json!({ "error": "blocked_host", "message": "Private URLs are not allowed" }));
    }
    let fetched = tokio::time::timeout(TIMEOUT, crate::safe_fetch::get(&endpoint, "application/json", Limit::Refuse(JSON_MAX))).await;
    let body = match fetched {
        Ok(Ok(r)) if (200..300).contains(&r.status) => serde_json::from_slice::<Value>(&r.body).ok(),
        _ => None,
    };
    match body {
        None => {
            eprintln!("oEmbed fetch failed: {url} {endpoint}");
            json(StatusCode::BAD_GATEWAY, &json!({ "error": "fetch_failed", "message": "Failed to fetch oEmbed" }))
        }
        Some(v) => match pick(&v, &url) {
            Some(out) => json(StatusCode::OK, &out),
            None => json(StatusCode::BAD_GATEWAY, &json!({ "error": "invalid_oembed", "message": "Invalid oEmbed response" })),
        },
    }
}
