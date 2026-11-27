//! `routes/discordBridge.ts`: `/api/discord/bridge`, the owner's, and the two any member uses.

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

fn not_linked() -> Res {
    json(StatusCode::CONFLICT, &json!({ "error": "not_linked", "message": "Add the bot to your Discord server first." }))
}

/// The linked guild from the running bot, with the token to ask Discord about it.
fn linked(db: &rusqlite::Connection) -> Option<(super::cache::Guild, super::rest::Rest)> {
    let b = super::db::get(db).ok().flatten()?;
    Some((bridge::cached_guild(b.guild_id.as_deref()?)?, super::rest::Rest::new(&b.bot_token)))
}

/// What "Before you start" asks about: a name here already, messages, and emoji that clash.
async fn preview(db: &std::sync::Mutex<rusqlite::Connection>) -> Res {
    let Some((guild, rest)) = linked(&db.lock().unwrap()) else { return not_linked() };
    let (emojis, roles) = (rest.get(&format!("/guilds/{}/emojis", guild.id())).await, rest.get(&format!("/guilds/{}/roles", guild.id())).await);
    let (Ok(emojis), Ok(roles)) = (emojis, roles) else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" })) };
    let db = db.lock().unwrap();
    let mine: Vec<String> = db.prepare("SELECT name FROM emojis").and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()).unwrap_or_default();
    let theirs: Vec<String> = emojis.as_array().into_iter().flatten().filter_map(|e| crate::discord_import::content::emoji_name(e.get("name"))).collect();
    let roles = roles.as_array().into_iter().flatten().filter(|r| r["managed"] != true && r["id"].as_str() != Some(guild.id())).count();
    let name: Option<String> = db.query_row("SELECT display_name FROM server_config WHERE id = 'config'", [], |r| r.get(0)).ok().flatten();
    json(StatusCode::OK, &json!({
        "hasMessages": super::db::channels_have_messages(&db),
        "name": name,
        "emoji": theirs.len(),
        "emojiClashes": theirs.iter().filter(|n| mine.contains(n)).collect::<Vec<_>>(),
        "roles": roles,
    }))
}

/// Everyone on the Discord server and everyone whose messages came from it, and who they're linked to.
async fn people(db: &std::sync::Mutex<rusqlite::Connection>) -> rusqlite::Result<Value> {
    let gid = linked(&db.lock().unwrap()).map(|(g, _)| g.id().to_string());
    if let Some(g) = &gid {
        super::presence::ensure_members(g).await;
    }
    let db = db.lock().unwrap();
    let links = super::db::links(&db)?;
    let excluded = super::db::list_excluded(&db, "discord")?;
    let mut list: Vec<(String, Value, Value, i64)> = super::db::authors(&db)?.into_iter().map(|(id, name, n)| (id, name.into(), Value::Null, n)).collect();
    if let Some(guild) = gid.as_deref().and_then(bridge::cached_guild) {
        for (id, m) in &guild.members {
            if m["user"]["bot"] == true {
                continue;
            }
            let entry = (Value::from(super::presence::display_name(m)), Value::from(super::presence::avatar_url(guild.id(), m, 64)));
            match list.iter_mut().find(|p| p.0 == *id) {
                Some(p) => (p.1, p.2) = entry,
                None => list.push((id.clone(), entry.0, entry.1, 0)),
            }
        }
    }
    Ok(json!({ "people": list.into_iter().map(|(id, name, avatar, messages)| {
        let l = links.iter().find(|l| l.0 == id);
        json!({ "discordUserId": id, "name": name, "avatar": avatar, "messages": messages, "linkedTo": l.map(|l| &l.1), "proof": l.map(|l| &l.2), "sync": !excluded.contains(&id) })
    }).collect::<Vec<_>>() }))
}

/// The Discord server's channels, what each copies into now, and suggested matches for the ones with none.
async fn channels(db: &std::sync::Mutex<rusqlite::Connection>) -> rusqlite::Result<Res> {
    let Some((guild, rest)) = linked(&db.lock().unwrap()) else { return Ok(not_linked()) };
    let Ok(fetched) = rest.get(&format!("/guilds/{}/channels", guild.id())).await else { return Err(rusqlite::Error::InvalidQuery) };
    let all = fetched.as_array().cloned().unwrap_or_default();
    let mut discord = Vec::new();
    for c in &all {
        let t = c["type"].as_i64().unwrap_or(-1);
        let kind = if TEXT_TYPES.contains(&t) { "text" } else if VOICE_TYPES.contains(&t) { "voice" } else { continue };
        let parent = c["parent_id"].as_str().and_then(|p| all.iter().find(|x| x["id"].as_str() == Some(p))).and_then(|p| p["name"].as_str());
        discord.push((super::matching::Side { id: c["id"].as_str().unwrap_or_default().into(), name: c["name"].as_str().unwrap_or_default().into(), kind }, parent.map(String::from)));
    }
    let db = db.lock().unwrap();
    let gryt: Vec<super::matching::Side> = crate::db::channels::list_channels(&db)?.into_iter().map(|c| super::matching::Side { id: c.channel_id, name: c.name, kind: if c.kind == "voice" { "voice" } else { "text" } }).collect();
    let sides: Vec<super::matching::Side> = discord.iter().map(|(d, _)| super::matching::Side { id: d.id.clone(), name: d.name.clone(), kind: d.kind }).collect();
    let suggested = super::matching::suggest(&sides, &gryt);
    let mut out = Vec::new();
    for (d, category) in &discord {
        let derived = crate::discord_import::imported_id("channel", &d.id);
        let current = super::db::gryt_channel_for(&db, &d.id, &derived)?;
        let mut target = current.clone().unwrap_or_else(|| "skip".into());
        // Already copied into its own channel: that channel is the match now.
        if current.as_deref() == Some(derived.as_str()) && !gryt.iter().any(|g| g.id == derived) {
            target = "new".into();
        }
        let s = if target == "new" { suggested.get(&d.id).cloned() } else { None };
        out.push(json!({ "id": d.id, "name": d.name, "kind": d.kind, "category": category, "target": target, "suggested": s }));
    }
    Ok(json(StatusCode::OK, &json!({ "gryt": gryt.iter().map(|g| json!({ "id": g.id, "name": g.name, "kind": g.kind })).collect::<Vec<_>>(), "discord": out })))
}

/// `GET /api/discord/people`, for any member: the synced Discord people for the member list.
pub(crate) async fn people_route(state: &Arc<State>, req: Request<Incoming>, rest: &str) -> Res {
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok());
    let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
    if let Err(res) = crate::api::bearer(state, &db.lock().unwrap(), header("authorization"), header("host").unwrap_or("unknown")) {
        return crate::metrics::mark(res, crate::metrics::Counted::Within("/api/discord/people"));
    }
    if !matches!(*req.method(), Method::GET | Method::HEAD) || !rest.trim_end_matches('/').is_empty() {
        return crate::http::cannot(req.method(), &format!("/api/discord/people{rest}"));
    }
    let guild = {
        let db = db.lock().unwrap();
        linked(&db).filter(|_| super::db::get(&db).ok().flatten().is_some_and(|b| b.status == "linked")).map(|(g, _)| g.id().to_string())
    };
    let Some(gid) = guild else { return json(StatusCode::OK, &json!({ "people": [] })) };
    super::presence::ensure_members(&gid).await;
    let list = bridge::cached_guild(&gid).map(|g| super::presence::people(&db.lock().unwrap(), &g));
    match list {
        Some(Ok(p)) => json(StatusCode::OK, &json!({ "people": p })),
        Some(Err(e)) => {
            eprintln!("[DiscordBridge] {e}");
            json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" }))
        }
        None => json(StatusCode::OK, &json!({ "people": [] })),
    }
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
    let actor = {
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
        p.server_user_id
    };
    let failed = |e: rusqlite::Error| {
        eprintln!("[DiscordBridge] {e}");
        json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" }))
    };
    let answer = |_: &State| match view(&db.lock().unwrap()) {
        Ok(v) => json(StatusCode::OK, &v),
        Err(e) => {
            eprintln!("[DiscordBridge] {e}");
            json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" }))
        }
    };
    let at = rest.trim_end_matches('/').to_lowercase();
    let person = rest.trim_end_matches('/').get(..8).filter(|p| p.eq_ignore_ascii_case("/people/")).map(|_| crate::http::percent_decode(&rest.trim_end_matches('/')[8..])).filter(|p| !p.is_empty() && !p.contains('/'));
    if let Some(discord_user_id) = person {
        return match parts.method {
            Method::PUT => {
                let sid = payload.get("serverUserId").and_then(Value::as_str);
                let exists = sid.is_some_and(|s| crate::db::members::user_by_server_id(&db.lock().unwrap(), s).ok().flatten().is_some());
                let (Some(sid), true, true) = (sid, snowflake(&discord_user_id), exists) else { return bad("invalid_payload", Some("Pick a member of this server to link.")) };
                let taken = super::db::linked_to(&db.lock().unwrap(), sid).ok().flatten();
                if taken.is_some_and(|t| t != discord_user_id) {
                    return json(StatusCode::CONFLICT, &json!({ "error": "member_taken", "message": "That member is already linked to someone else from Discord. Unlink them first." }));
                }
                if let Err(e) = super::commands::link(&db.lock().unwrap(), &discord_user_id, sid, &actor, "admin") {
                    return failed(e);
                }
                let (s2, d2, sid2) = (state.clone(), discord_user_id.clone(), sid.to_string());
                tokio::spawn(async move { super::commands::give_roles(&s2, &d2, &sid2).await });
                crate::moderation::audit(&db.lock().unwrap(), Some(&actor), "discord_link", Some(sid), Some(json!({ "discordUserId": discord_user_id, "proof": "admin" })));
                json(StatusCode::OK, &json!({ "ok": true }))
            }
            Method::DELETE => match { let gone = super::db::unlink(&db.lock().unwrap(), &discord_user_id); gone } {
                Ok(false) => json(StatusCode::NOT_FOUND, &json!({ "error": "not_linked" })),
                Ok(true) => {
                    crate::moderation::audit(&db.lock().unwrap(), Some(&actor), "discord_unlink", Some(&discord_user_id), None);
                    json(StatusCode::OK, &json!({ "ok": true }))
                }
                Err(e) => failed(e),
            },
            _ => crate::http::cannot(&parts.method, &format!("/api/discord/bridge{rest}")),
        };
    }
    match (&parts.method, at.as_str()) {
        (&Method::POST, "/copy") => {
            let direction = payload.get("direction").and_then(Value::as_str).filter(|d| super::db::DIRECTIONS.contains(d));
            let Some(direction) = direction else { return bad("invalid_payload", Some("Pick which way the bridge goes.")) };
            if super::db::get(&db.lock().unwrap()).ok().flatten().is_none_or(|b| b.status != "linked") {
                return not_linked();
            }
            let identity = i64::from(payload.get("identity") == Some(&Value::Bool(true)));
            let patch = [("direction", direction.to_string().into()), ("copy_status", "running".to_string().into()), ("copy_started_by", actor.clone().into()), ("copy_identity", identity.into())];
            if let Err(e) = super::db::update(&db.lock().unwrap(), &patch) {
                return failed(e);
            }
            let mut res = answer(state);
            super::copy::run(state);
            if res.status() == StatusCode::OK {
                *res.status_mut() = StatusCode::ACCEPTED;
            }
            res
        }
        (&Method::POST, "/copy/pause") => {
            let status = super::db::get(&db.lock().unwrap()).ok().flatten().map(|b| b.copy_status);
            let (Some(paused), true) = (payload.get("paused").and_then(Value::as_bool), matches!(status.as_deref(), Some("running" | "paused"))) else {
                return json(StatusCode::CONFLICT, &json!({ "error": "not_copying" }));
            };
            if let Err(e) = super::db::update(&db.lock().unwrap(), &[("copy_status", (if paused { "paused" } else { "running" }).to_string().into())]) {
                return failed(e);
            }
            let res = answer(state);
            if !paused {
                super::copy::run(state);
            }
            res
        }
        (&Method::GET | &Method::HEAD, "/preview") => preview(db).await,
        (&Method::GET | &Method::HEAD, "/people") => match people(db).await {
            Ok(v) => json(StatusCode::OK, &v),
            Err(e) => failed(e),
        },
        (&Method::GET | &Method::HEAD, "/channels") => channels(db).await.unwrap_or_else(failed),
        (&Method::PUT, "/channels") => {
            let Some(matches) = payload.get("matches").and_then(Value::as_array) else { return bad("invalid_payload", None) };
            let known: Vec<String> = match crate::db::channels::list_channels(&db.lock().unwrap()) {
                Ok(c) => c.into_iter().map(|c| c.channel_id).collect(),
                Err(e) => return failed(e),
            };
            let mut used: Vec<String> = Vec::new();
            let mut clean = Vec::new();
            for m in matches {
                let id = m.get("discordChannelId").and_then(Value::as_str).unwrap_or_default();
                let target = m.get("target").and_then(Value::as_str).unwrap_or_default();
                let special = target == "new" || target == "skip";
                if !snowflake(id) || !(special || known.iter().any(|k| k == target)) || (!special && used.iter().any(|u| u == target)) {
                    return bad("invalid_match", Some("Each Discord channel goes to one channel here, and one channel here takes one Discord channel."));
                }
                used.push(target.into());
                clean.push((id.to_string(), target.to_string()));
            }
            let db = db.lock().unwrap();
            for (id, target) in clean {
                let goes = match target.as_str() {
                    "skip" => None,
                    "new" => Some(crate::discord_import::imported_id("channel", &id)),
                    t => Some(t.to_string()),
                };
                if let Err(e) = super::db::set_channel_match(&db, &id, goes.as_deref()) {
                    return failed(e);
                }
            }
            json(StatusCode::OK, &json!({ "ok": true }))
        }
        (&Method::PUT, "/sync") => {
            let kind = payload.get("kind").and_then(Value::as_str).filter(|k| *k == "discord" || *k == "gryt");
            let id = payload.get("id").and_then(Value::as_str).unwrap_or_default();
            let sync = payload.get("sync").and_then(Value::as_bool);
            let (Some(kind), Some(sync), false) = (kind, sync, id.is_empty() || (kind == Some("discord") && !snowflake(id))) else { return bad("invalid_payload", None) };
            let db = db.lock().unwrap();
            if let Err(e) = super::db::set_excluded(&db, kind, id, !sync) {
                return failed(e);
            }
            let removed = if kind == "discord" && !sync && payload.get("removeCopied") == Some(&Value::Bool(true)) { super::commands::remove_person_messages(state, &db, id).unwrap_or(0) } else { 0 };
            crate::moderation::audit(&db, Some(&actor), if sync { "discord_sync_on" } else { "discord_sync_off" }, Some(id), Some(json!({ "kind": kind, "removed": removed })));
            json(StatusCode::OK, &json!({ "ok": true, "removed": removed }))
        }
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
            bridge::stop(state);
            if let Err(e) = super::db::clear(&db.lock().unwrap()) {
                eprintln!("[DiscordBridge] {e}");
            }
            answer(state)
        }
        _ => crate::http::cannot(&parts.method, &format!("/api/discord/bridge{rest}")),
    }
}
