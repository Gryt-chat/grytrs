use hyper::body::Incoming;
use hyper::{HeaderMap, Method, Request, StatusCode};
use rusqlite::{Connection, OptionalExtension, Row};
use serde_json::{Map, Value, json};

use crate::auth::tokens::TokenPayload;
use crate::http::{Res, State, json};

const DISPLAY_NAME_MAX: usize = 64;

fn record(r: &Row) -> rusqlite::Result<Map<String, Value>> {
    let text = |k: &str| r.get::<_, Option<String>>(k);
    let date = |k: &str| text(k).map(|s| crate::time::reiso(&s.filter(|s| !s.is_empty()).unwrap_or_else(|| crate::time::iso(0))));
    let mut m = Map::new();
    for (k, v) in [
        ("webhook_id", json!(text("webhook_id")?)),
        ("token", json!(text("token")?)),
        ("channel_id", json!(text("channel_id")?)),
        ("display_name", json!(text("display_name")?)),
        ("avatar_file_id", json!(text("avatar_file_id")?)),
        ("created_by_server_user_id", json!(text("created_by_server_user_id")?)),
        ("created_at", json!(date("created_at")?)),
        ("updated_at", json!(date("updated_at")?)),
    ] {
        m.insert(k.into(), v);
    }
    Ok(m)
}

fn by_id(db: &Connection, id: &str) -> rusqlite::Result<Option<Map<String, Value>>> {
    db.query_row("SELECT * FROM webhooks WHERE webhook_id = ?", [id], record).optional()
}

fn scheme(headers: &HeaderMap, hops: usize) -> &'static str {
    if hops == 0 {
        return "http";
    }
    let joined = headers.get_all("x-forwarded-proto").iter().filter_map(|v| v.to_str().ok()).collect::<Vec<_>>().join(",");
    let chain: Vec<String> = joined.split(',').map(|s| crate::js::trim(s).to_lowercase()).filter(|s| !s.is_empty()).collect();
    match chain.get(chain.len().saturating_sub(hops)).map(String::as_str) {
        Some("https") => "https",
        _ => "http",
    }
}

fn with_url(mut w: Map<String, Value>, headers: &HeaderMap, hops: usize) -> Value {
    let host = headers.get("host").and_then(|v| v.to_str().ok()).unwrap_or("localhost");
    let url = format!("{}://{host}/api/webhooks/{}/{}", scheme(headers, hops), w["webhook_id"].as_str().unwrap_or(""), w["token"].as_str().unwrap_or(""));
    w.insert("url".into(), url.into());
    Value::Object(w)
}

fn received(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn wrong_type(path: &str, expected: &str, v: &Value) -> Value {
    json!({ "path": path, "message": format!("Invalid input: expected {expected}, received {}", received(v)), "code": "wrong_type" })
}

fn invalid(problems: Vec<Value>) -> Res {
    let n = problems.len();
    let message = if n == 1 { "The payload has 1 problem.".to_string() } else { format!("The payload has {n} problems.") };
    json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_payload", "message": message, "problems": problems }))
}

fn parse(body: &Value) -> Result<(Option<String>, Option<String>, Option<Option<String>>), Res> {
    let Value::Object(b) = body else { return Err(invalid(vec![wrong_type("", "object", body)])) };
    let mut problems = Vec::new();
    let mut text = |k: &str, nullable: bool| match b.get(k) {
        None => None,
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(Value::Null) if nullable => Some(None),
        Some(v) => {
            problems.push(wrong_type(k, "string", v));
            None
        }
    };
    let channel = text("channel_id", false).flatten();
    let name = text("display_name", false).flatten();
    let avatar = text("avatar_file_id", true);
    if problems.is_empty() { Ok((channel, name, avatar)) } else { Err(invalid(problems)) }
}

fn may_use_avatar(db: &Connection, p: &TokenPayload, id: Option<&str>) -> bool {
    id.is_none_or(|id| matches!(crate::files::read_verdict(db, id, Some(&p.server_user_id), Some(&p.gryt_user_id)), crate::files::Verdict::Allowed))
}

fn channel_ok(visible: &std::collections::HashSet<String>, channel: &str, may_send: impl FnOnce() -> bool) -> bool {
    channel.is_empty() || (visible.contains(channel) && may_send())
}

fn seen(visible: &std::collections::HashSet<String>, w: &Map<String, Value>) -> bool {
    channel_ok(visible, w.get("channel_id").and_then(Value::as_str).unwrap_or(""), || true)
}

fn not_found() -> Res {
    json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }))
}

fn failed(e: rusqlite::Error) -> Res {
    eprintln!("{e}");
    json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ERR_SQLITE_ERROR", "message": e.to_string() }))
}

pub(crate) async fn route(state: &State, req: Request<Incoming>, rest: &str) -> Res {
    let (parts, body) = req.into_parts();
    let headers = &parts.headers;
    let id = rest.strip_prefix('/').map(|r| r.strip_suffix('/').unwrap_or(r)).filter(|r| !r.is_empty());
    if let (&Method::POST, Some(r)) = (&parts.method, id)
        && let Some((hook, token)) = r.split_once('/').filter(|(_, t)| !t.is_empty() && !t.contains('/'))
    {
        return post(state, headers, body, &crate::http::percent_decode(hook), &crate::http::percent_decode(token)).await;
    }
    let id = match id {
        None => None,
        Some(r) if !r.contains('/') => Some(crate::http::percent_decode(r)),
        Some(_) => return crate::http::cannot(&parts.method, &format!("/api/webhooks{rest}")),
    };
    let known = matches!((&parts.method, &id), (&Method::GET | &Method::HEAD | &Method::POST, None) | (&Method::GET | &Method::HEAD | &Method::PATCH | &Method::DELETE, Some(_)));
    if !known {
        return crate::http::cannot(&parts.method, &format!("/api/webhooks{rest}"));
    }
    let host = headers.get("host").and_then(|v| v.to_str().ok()).unwrap_or("unknown").to_string();
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let p = match crate::api::bearer(state, &db.lock().unwrap(), auth.as_deref(), &host) {
        Ok(p) => p,
        Err(res) => return res,
    };
    let body = if matches!(parts.method, Method::POST | Method::PATCH) {
        match crate::json_body::read(headers, body, 100 * 1024).await {
            Ok(v) => v,
            Err(res) => return res,
        }
    } else {
        json!({})
    };
    let db = db.lock().unwrap();
    if let Err(res) = crate::api::may(&db, &p, "manage_webhooks") {
        return res;
    }
    let hops = state.cfg.trusted_proxy_hops;
    let visible = crate::permissions::visible_channel_ids(&db, Some(&p.server_user_id), Some(&p.gryt_user_id));
    let may_post = |c: &str| channel_ok(&visible, c, || crate::permissions::may_in_channel(&db, c, Some(&p.server_user_id), "send_messages", Some(&p.gryt_user_id)));
    let forbidden = || json(StatusCode::FORBIDDEN, &json!({ "error": "forbidden", "message": "You can only add webhooks to channels you can post in." }));
    let run = || -> rusqlite::Result<Res> {
        Ok(match (&parts.method, id) {
            (&Method::POST, None) => {
                let (channel, name, avatar) = match parse(&body) {
                    Ok(v) => v,
                    Err(res) => return Ok(res),
                };
                let channel = crate::js::trim(&channel.unwrap_or_default()).to_string();
                if !may_post(&channel) {
                    return Ok(forbidden());
                }
                let name = name.map(|n| crate::js::trim(&n).to_string()).filter(|n| !n.is_empty()).map_or("Webhook".to_string(), |n| crate::js::slice(&n, DISPLAY_NAME_MAX).to_string());
                let avatar = avatar.flatten();
                if !may_use_avatar(&db, &p, avatar.as_deref()) {
                    return Ok(json(StatusCode::NOT_FOUND, &json!({ "error": "file_not_found" })));
                }
                let id = crate::db::members::random_uuid();
                let mut token = [0u8; 32];
                rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut token);
                let token: String = token.iter().map(|b| format!("{b:02x}")).collect();
                let now = crate::time::iso_now();
                db.execute(
                    "INSERT INTO webhooks (webhook_id, token, channel_id, display_name, avatar_file_id, created_by_server_user_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    rusqlite::params![id, token, channel, name, avatar, p.server_user_id, now, now],
                )?;
                let w = by_id(&db, &id)?.unwrap_or_default();
                json(StatusCode::CREATED, &with_url(w, headers, hops))
            }
            (_, None) => {
                let items: Vec<Value> = db
                    .prepare("SELECT * FROM webhooks ORDER BY created_at DESC")?
                    .query_map([], record)?
                    .collect::<rusqlite::Result<Vec<_>>>()?
                    .into_iter()
                    .filter(|w| seen(&visible, w))
                    .map(Value::Object)
                    .collect();
                json(StatusCode::OK, &json!({ "items": items }))
            }
            (_, Some(id)) if !by_id(&db, &id)?.is_some_and(|w| seen(&visible, &w)) => not_found(),
            (&Method::PATCH, Some(id)) => {
                let (channel, name, avatar) = match parse(&body) {
                    Ok(v) => v,
                    Err(res) => return Ok(res),
                };
                if channel.as_deref().is_some_and(|c| !may_post(c)) {
                    return Ok(forbidden());
                }
                if !may_use_avatar(&db, &p, avatar.clone().flatten().as_deref()) {
                    return Ok(json(StatusCode::NOT_FOUND, &json!({ "error": "file_not_found" })));
                }
                let mut sets = Vec::new();
                let mut vals: Vec<Option<String>> = Vec::new();
                if let Some(n) = name {
                    sets.push("display_name = ?");
                    vals.push(Some(crate::js::slice(crate::js::trim(&n), DISPLAY_NAME_MAX).to_string()));
                }
                if let Some(c) = channel {
                    sets.push("channel_id = ?");
                    vals.push(Some(c));
                }
                if let Some(a) = avatar {
                    sets.push("avatar_file_id = ?");
                    vals.push(a);
                }
                if !sets.is_empty() {
                    sets.push("updated_at = ?");
                    vals.push(Some(crate::time::iso_now()));
                    vals.push(Some(id.clone()));
                    db.execute(&format!("UPDATE webhooks SET {} WHERE webhook_id = ?", sets.join(", ")), rusqlite::params_from_iter(vals))?;
                }
                match by_id(&db, &id)? {
                    Some(w) => json(StatusCode::OK, &Value::Object(w)),
                    None => not_found(),
                }
            }
            (&Method::DELETE, Some(id)) => {
                let gone = db.execute("DELETE FROM webhooks WHERE webhook_id = ?", [&id])?;
                db.execute("DELETE FROM webhook_media WHERE webhook_id = ?", [&id])?;
                if gone == 0 { not_found() } else { json(StatusCode::OK, &json!({ "ok": true })) }
            }
            (_, Some(id)) => match by_id(&db, &id)? {
                Some(w) => json(StatusCode::OK, &with_url(w, headers, hops)),
                None => not_found(),
            },
        })
    };
    run().unwrap_or_else(failed)
}

#[cfg(test)]
mod visibility_tests {
    use super::{channel_ok, seen};
    use serde_json::{Map, Value, json};

    #[test]
    fn webhooks_stay_in_channels_the_caller_can_see_and_post_in() {
        let visible = ["general".to_string()].into_iter().collect();
        assert!(channel_ok(&visible, "general", || true));
        assert!(!channel_ok(&visible, "general", || false));
        assert!(!channel_ok(&visible, "staff", || true));
        assert!(channel_ok(&visible, "", || false));
        let hook = |c: &str| -> Map<String, Value> { json!({ "channel_id": c }).as_object().unwrap().clone() };
        assert!(seen(&visible, &hook("general")));
        assert!(!seen(&visible, &hook("staff")));
    }
}

const SEND: crate::rate::Rule = crate::rate::Rule { limit: 30, window_ms: 60_000, ban_ms: Some(60_000), score_per_action: 1.0, max_score: 15.0, score_decay_ms: 2000 };

fn fallback_text(cards: &[Value]) -> String {
    let first = cards.first();
    let title = first.and_then(|c| c["title"].as_str()).or_else(|| first.and_then(|c| c["author"]["name"].as_str()));
    let label = title.map_or_else(|| if cards.len() == 1 { "Posted a card".to_string() } else { format!("Posted {} cards", cards.len()) }, String::from);
    let more = if title.is_some_and(|t| !t.is_empty()) && cards.len() > 1 { format!(" (+{} more)", cards.len() - 1) } else { String::new() };
    crate::js::slice(&format!("{label}{more}").replace('@', "@\u{200b}").replace("://", ":\u{200b}//"), 4000).to_string()
}

fn admitted(state: &State, id: &str, token: &str) -> Result<(Map<String, Value>, String), Res> {
    let Some(db) = &state.db else { return Err(failed(rusqlite::Error::InvalidQuery)) };
    let hook = db.lock().unwrap().query_row("SELECT * FROM webhooks WHERE webhook_id = ? AND token = ?", [id, token], record).optional();
    let hook = match hook {
        Ok(Some(h)) => h,
        Ok(None) => return Err(json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": "Unknown webhook." }))),
        Err(e) => return Err(failed(e)),
    };
    let v = crate::rate::check_as(state, "webhook:send", Some(id), Some(id), &SEND);
    if !v.allowed {
        return Err(json(StatusCode::TOO_MANY_REQUESTS, &json!({ "error": "rate_limited", "retry_after_ms": v.retry_after_ms })));
    }
    let Some(channel) = hook["channel_id"].as_str().filter(|c| !c.is_empty()).map(String::from) else {
        return Err(json(StatusCode::BAD_REQUEST, &json!({ "error": "no_channel", "message": "Webhook has no channel configured." })));
    };
    Ok((hook, channel))
}

async fn post(state: &State, headers: &HeaderMap, body: Incoming, id: &str, token: &str) -> Res {
    let (hook, channel) = match admitted(state, id, token) {
        Ok(v) => v,
        Err(res) => return crate::upload_post::unread(Request::new(body), res),
    };
    let body = match crate::json_body::read(headers, body, 256 * 1024).await {
        Ok(v) => v,
        Err(res) => return res,
    };
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let parsed = match crate::webhook_schema::parse(&body) {
        Ok(p) => p,
        Err(problems) => return refuse(problems),
    };
    let media = crate::webhook_media::resolve(state, id, &parsed).await;
    let (res, message) = {
        let db = db.lock().unwrap();
        let mut warnings = crate::webhook_schema::unknown_keys(&body);
        warnings.extend(media.warnings);
        let cards = media.cards;
        let text = parsed.get("text").and_then(Value::as_str).unwrap_or("").to_string();
        let fallback = text.is_empty() && !cards.is_empty();
        let display = parsed.get("display_name").and_then(Value::as_str).map(crate::js::trim).filter(|d| !d.is_empty()).map(|d| crate::js::slice(d, DISPLAY_NAME_MAX).to_string());
        let message_id = crate::db::members::random_uuid();
        let now = crate::time::iso_now();
        let text = if fallback { fallback_text(&cards) } else { text };
        let cards_json = (!cards.is_empty()).then(|| Value::from(cards.clone()).to_string());
        let inserted = db.execute(
            "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, attachments, reactions, reply_to_message_id, thread_id, cards, text_fallback, sender_display_name, sender_avatar_file_id, mls_seq, mls_sender_server_id, poll, created_at) VALUES (?, ?, ?, ?, NULL, NULL, NULL, NULL, NULL, ?, ?, ?, ?, NULL, NULL, NULL, ?)",
            rusqlite::params![channel, message_id, format!("webhook:{id}"), text, cards_json, i64::from(fallback), display, media.avatar_file_id, now],
        );
        if let Err(e) = inserted {
            return failed(e);
        }
        crate::message_cache::appended(state, &db, &channel, &message_id);
        for f in &media.media_file_ids {
            if let Err(e) = db.execute("INSERT OR IGNORE INTO message_attachments (file_id, conversation_id, message_id) VALUES (?, ?, ?)", [f, &channel, &message_id]) {
                return failed(e);
            }
        }
        let mut m = Map::new();
        for (k, v) in [
            ("conversation_id", json!(channel)),
            ("sender_server_id", json!(format!("webhook:{id}"))),
            ("text", json!(text)),
            ("attachments", Value::Null),
            ("reactions", Value::Null),
            ("reply_to_message_id", Value::Null),
            ("cards", if cards.is_empty() { Value::Null } else { cards.into() }),
            ("text_fallback", fallback.into()),
            ("sender_display_name", json!(display)),
        ] {
            m.insert(k.into(), v);
        }
        if let Some(a) = media.avatar_file_id.as_deref().or(hook["avatar_file_id"].as_str()) {
            m.insert("sender_avatar_file_id".into(), a.into());
        }
        m.insert("created_at".into(), now.into());
        m.insert("message_id".into(), message_id.clone().into());
        m.insert("sender_nickname".into(), display.map_or(hook["display_name"].clone(), Value::from));
        let res = json(StatusCode::OK, &json!({ "message_id": message_id, "conversation_id": channel, "warnings": warnings }));
        (res, Value::Object(m))
    };
    let to = crate::send::channel_recipients(state, &db.lock().unwrap(), &channel, None);
    match to {
        Ok(to) => {
            for r in to {
                r.emit("chat:new", message.clone());
            }
        }
        Err(e) => eprintln!("broadcastChatNew failed {e}"),
    }
    res
}

fn refuse(problems: Vec<Value>) -> Res {
    if let [p] = problems.as_slice() {
        if p["code"] == "empty_message" {
            return json(StatusCode::BAD_REQUEST, &json!({ "error": "empty_message", "message": "Send text, cards or both." }));
        }
        if p["path"] == "text" && p["code"] == "too_long" {
            return json(StatusCode::BAD_REQUEST, &json!({ "error": "message_too_long", "message": "Messages are limited to 4,000 characters." }));
        }
    }
    invalid(problems)
}

#[cfg(test)]
mod send_tests {
    use super::*;

    #[test]
    fn a_wrong_token_is_turned_away_before_the_body_is_read() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let db = crate::db::open(&dir).unwrap();
        db.execute("INSERT INTO webhooks (webhook_id, token, channel_id, display_name, created_by_server_user_id, created_at, updated_at) VALUES ('h1', 'right', 'general', 'Hook', 'u1', '', '')", []).unwrap();
        let state = State::new(crate::Config::from_map(&Default::default()), Some(db));
        let Err(res) = admitted(&state, "h1", "wrong") else { panic!("a wrong token got in") };
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let Ok((_, channel)) = admitted(&state, "h1", "right") else { panic!("the right token was refused") };
        assert_eq!(channel, "general");
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }
}
