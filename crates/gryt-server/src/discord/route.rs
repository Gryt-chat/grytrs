//! `routes/discordBridge.ts`: `/api/discord/bridge`, the owner's. shortcut: the copy, preview,
//! people, channels and sync routes come with their slices, and answer 404 until then.

use std::sync::Arc;

use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use serde_json::{Value, json};

use super::bridge;
use crate::http::{Res, State, json};

/// Text, announcement and forum; voice and stage. Counted on the server card.
const TEXT_TYPES: [i64; 3] = [0, 5, 15];
const VOICE_TYPES: [i64; 2] = [2, 13];

/// The token never leaves the server once it's pasted.
fn view(db: &rusqlite::Connection) -> rusqlite::Result<Value> {
    let Some(b) = super::db::get(db)? else { return Ok(json!({ "configured": false })) };
    let guild = b.guild_id.as_deref().map(|id| match bridge::cached_guild(id) {
        Some(g) => {
            let icon = g.info.get("icon").and_then(Value::as_str).map(|h| format!("https://cdn.discordapp.com/icons/{id}/{h}.png?size=128"));
            let channels = g.channels.values().filter(|c| c["type"].as_i64().is_some_and(|t| TEXT_TYPES.contains(&t) || VOICE_TYPES.contains(&t))).count();
            json!({ "id": id, "name": g.name(), "icon": icon, "members": g.member_count(), "channels": channels })
        }
        None => json!({ "id": id, "name": b.guild_name, "icon": null, "members": null, "channels": null }),
    });
    let stats = if b.copy_status == "idle" {
        Value::Null
    } else {
        let (n, last) = super::db::stats(db)?;
        json!({ "messagesMatched": n, "lastMessageAt": last })
    };
    Ok(json!({
        "configured": true,
        "applicationId": b.application_id,
        "status": b.status,
        "guild": guild,
        "inviteUrl": bridge::invite_url(&b.application_id),
        "direction": b.direction,
        "copy": { "status": b.copy_status, "progress": b.copy_progress },
        "syncNewChannels": b.sync_new_channels,
        "excludedMembers": super::db::list_excluded(db, "gryt")?,
        "syncOff": b.sync_off,
        "stats": stats,
    }))
}

fn snowflake(s: &str) -> bool {
    (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

fn bad(code: &str, message: Option<&str>) -> Res {
    let body = match message {
        Some(m) => json!({ "error": code, "message": m }),
        None => json!({ "error": code }),
    };
    json(StatusCode::BAD_REQUEST, &body)
}

/// `POST /api/discord/link`, for any member: a code from `/link` proves the Discord account is theirs.
pub(crate) async fn link(state: &Arc<State>, req: Request<Incoming>, rest: &str) -> Res {
    let (parts, body) = req.into_parts();
    let payload = if matches!(parts.method, Method::GET | Method::HEAD) {
        Value::Null
    } else {
        match crate::json_body::read(&parts.headers, body, 2 * 1024 * 1024).await {
            Ok(v) => v,
            Err(res) => return crate::metrics::mark(res, crate::metrics::Counted::Not),
        }
    };
    let header = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok());
    let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
    let p = match crate::api::bearer(state, &db.lock().unwrap(), header("authorization"), header("host").unwrap_or("unknown")) {
        Ok(p) => p,
        Err(res) => return crate::metrics::mark(res, crate::metrics::Counted::Within("/api/discord/link")),
    };
    if !(parts.method == Method::POST && rest.trim_end_matches('/').is_empty()) {
        return crate::http::cannot(&parts.method, &format!("/api/discord/link{rest}"));
    }
    let pending = payload.get("code").and_then(Value::as_str).filter(|_| !p.server_user_id.is_empty()).and_then(super::commands::redeem);
    let Some((discord_user_id, discord_name)) = pending else {
        return bad("invalid_code", Some("That code didn't work. Run /link on Discord again for a new one."));
    };
    let sid = p.server_user_id.clone();
    {
        let db = db.lock().unwrap();
        if let Err(e) = super::commands::link(&db, &discord_user_id, &sid, &sid, "code") {
            eprintln!("[DiscordBridge] {e}");
        }
    }
    let (s2, d2, sid2) = (state.clone(), discord_user_id.clone(), sid.clone());
    tokio::spawn(async move { super::commands::give_roles(&s2, &d2, &sid2).await });
    crate::moderation::audit(&db.lock().unwrap(), Some(&sid), "discord_link", Some(&sid), Some(json!({ "discordUserId": discord_user_id, "proof": "code" })));
    json(StatusCode::OK, &json!({ "discordName": discord_name }))
}

pub(crate) async fn route(state: &Arc<State>, req: Request<Incoming>, rest: &str) -> Res {
    let (parts, body) = req.into_parts();
    let payload = if matches!(parts.method, Method::GET | Method::HEAD) {
        Value::Null
    } else {
        match crate::json_body::read(&parts.headers, body, 2 * 1024 * 1024).await {
            Ok(v) => v,
            Err(res) => return crate::metrics::mark(res, crate::metrics::Counted::Not),
        }
    };
    let guard = |r: Res| crate::metrics::mark(r, crate::metrics::Counted::Within("/api/discord/bridge"));
    let header = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok());
    let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
    {
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, header("authorization"), header("host").unwrap_or("unknown")) {
            Ok(p) => p,
            Err(res) => return guard(res),
        };
        if p.server_user_id.is_empty() {
            return guard(json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required" })));
        }
        if !crate::permissions::effective_standing(&db, &p.server_user_id, Some(&p.gryt_user_id)).is_owner {
            return guard(json(StatusCode::FORBIDDEN, &json!({ "error": "forbidden", "message": "Only the server's owner can import from Discord." })));
        }
    }
    let answer = |_: &State| match view(&db.lock().unwrap()) {
        Ok(v) => json(StatusCode::OK, &v),
        Err(e) => {
            eprintln!("[DiscordBridge] {e}");
            json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" }))
        }
    };
    let at = rest.trim_end_matches('/').to_lowercase();
    match (&parts.method, at.as_str()) {
        (&Method::GET | &Method::HEAD, "") => answer(state),
        (&Method::PUT, "") => {
            let field = |k: &str| payload.get(k).and_then(Value::as_str).map(|s| crate::js::trim(s).to_string()).unwrap_or_default();
            let (application_id, token) = (field("applicationId"), field("botToken"));
            if !snowflake(&application_id) || token.is_empty() || crate::js::len(&token) > 200 {
                return bad("invalid_payload", Some("Paste the application ID and the bot token from the Discord Developer Portal."));
            }
            let Some(owner) = bridge::application_for(&token).await else {
                return bad("token_invalid", Some("Discord didn't accept that bot token. Reset it under Bot and paste the new one."));
            };
            if owner != application_id {
                return bad("app_mismatch", Some("That token belongs to a different application than the ID you pasted."));
            }
            let claim_id = super::db::get(&db.lock().unwrap()).ok().flatten().and_then(|b| b.claim_id).unwrap_or_else(crate::db::members::random_uuid);
            if matches!(bridge::claim(&token, &claim_id).await, Ok(false)) {
                return json(StatusCode::CONFLICT, &json!({ "error": "app_in_use", "message": "This Discord app is already linked to another Gryt server. Make a new application for this one. If that server is gone, remove “(gryt:…)” from the app's description in the Developer Portal and try again." }));
            }
            if let Err(e) = super::db::save_app(&db.lock().unwrap(), &application_id, &token, Some(&claim_id)) {
                eprintln!("[DiscordBridge] {e}");
            }
            bridge::start(state);
            answer(state)
        }
        (&Method::PUT, "/settings") => {
            let sync_new = payload.get("syncNewChannels");
            let off = payload.get("syncOff");
            let kinds: Option<Vec<String>> = off.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter(|k| super::db::SYNC_KINDS.contains(k)).map(String::from).collect());
            let way = payload.get("direction").and_then(Value::as_str).filter(|d| super::db::DIRECTIONS.contains(d));
            let wrong = sync_new.is_some_and(|v| !v.is_boolean()) || (off.is_some() && kinds.is_none()) || (payload.get("direction").is_some() && way.is_none());
            if wrong || (sync_new.is_none() && kinds.is_none() && way.is_none()) {
                return bad("invalid_payload", None);
            }
            let mut patch = Vec::new();
            if let Some(b) = sync_new.and_then(Value::as_bool) {
                patch.push(("sync_new_channels", rusqlite::types::Value::Integer(i64::from(b))));
            }
            if let Some(k) = kinds {
                let mut seen: Vec<String> = Vec::new();
                for x in k {
                    if !seen.contains(&x) {
                        seen.push(x);
                    }
                }
                patch.push(("sync_off", Value::from(seen).to_string().into()));
            }
            if let Some(w) = way {
                patch.push(("direction", w.to_string().into()));
            }
            if let Err(e) = super::db::update(&db.lock().unwrap(), &patch) {
                eprintln!("[DiscordBridge] {e}");
            }
            answer(state)
        }
        (&Method::DELETE, "") => {
            let b = super::db::get(&db.lock().unwrap()).ok().flatten();
            if let Some(b) = b
                && let Err(e) = bridge::release(&b.bot_token, b.claim_id.as_deref()).await
            {
                eprintln!("[DiscordBridge] couldn't release the app {e}");
            }
            bridge::stop();
            if let Err(e) = super::db::clear(&db.lock().unwrap()) {
                eprintln!("[DiscordBridge] {e}");
            }
            answer(state)
        }
        _ => crate::http::cannot(&parts.method, &format!("/api/discord/bridge{rest}")),
    }
}
