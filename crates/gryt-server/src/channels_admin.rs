//! Channels, the sidebar, permission templates and scopes from `socket/handlers/adminChannels.ts`.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::channels::{self, ChannelWrite, ItemWrite, ResolvedScope};
use crate::http::State;
use crate::moderation::audit;
use crate::permissions::Standing;
use crate::reports::auth_with;
use crate::socket::Conn;

fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

fn sockets(state: &State) -> Vec<Conn> {
    let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    s.sort_by_key(|c| c.seq);
    s
}

/// `broadcastDetails`: every caller moved a scope, a rule or a channel, so a call may owe the SFU.
fn broadcast_details(state: &State) {
    for s in sockets(state) {
        if state.clients.lock().unwrap().get(&s.id).is_some_and(|c| c.gryt_user_id.as_deref().is_some_and(|g| !g.is_empty())) {
            crate::details::send_details(state, &s);
        }
    }
    crate::voice::push_all_capabilities(state);
}

/// `invalidateBroadcastDedupe`: the next lists go out even if they look the same.
fn forget_dedupe(state: &State) {
    state.last_clients.lock().unwrap().clear();
    state.last_members.lock().unwrap().clear();
}

/// `evictNewlyHidden`, for one channel or every voice channel: the gate only decides who arrives,
/// so whoever can't see the channel any more is taken out of it.
fn evict_hidden(state: &State, only: Option<&str>) {
    let mut out = Vec::new();
    if let Some(db) = &state.db {
        let db = db.lock().unwrap();
        let voice: Vec<String> = match only {
            Some(c) => vec![c.to_string()],
            None => channels::list_channels(&db).unwrap_or_default().into_iter().filter(|c| c.kind == "voice").map(|c| c.channel_id).collect(),
        };
        let clients = state.clients.lock().unwrap().clone();
        for ch in &voice {
            for s in sockets(state) {
                let Some(c) = clients.get(&s.id).filter(|c| c.gryt_user_id.is_some() && c.voice.voice_channel_id == *ch) else { continue };
                let sid = c.server_user_id.as_deref().unwrap_or("");
                if !crate::permissions::may_view_channel(&db, ch, sid, c.gryt_user_id.as_deref()).unwrap_or(false) {
                    out.push(s.id.clone());
                }
            }
        }
    }
    for id in &out {
        crate::voice::leave_channel(state, id, false);
    }
    if !out.is_empty() {
        crate::members::sync_all_clients(state);
        crate::members::broadcast_member_list(state);
    }
}

/// `refreshChannelAccess`: after a write that moved which scope decides a channel.
fn refresh_access(state: &State) {
    forget_dedupe(state);
    evict_hidden(state, None);
    crate::members::sync_all_clients(state);
    crate::members::broadcast_member_list(state);
}

fn scope_map(db: &Connection) -> rusqlite::Result<HashMap<String, ResolvedScope>> {
    channels::scopes_now(db)
}

fn scopes_differ(before: &HashMap<String, ResolvedScope>, after: &HashMap<String, ResolvedScope>) -> bool {
    before.len() != after.len() || before.iter().any(|(id, was)| after.get(id).map(|a| &a.scope_id) != Some(&was.scope_id))
}

/// `movesChangeAccess`: a channel following its folder takes the next one's scope when it moves,
/// and choosing a scope needs `manage_channels`.
fn moves_change_access(db: &Connection, moves: &[(String, Option<String>)]) -> rusqlite::Result<bool> {
    let chans = channels::list_channels(db)?;
    let items = channels::list_sidebar_items(db)?;
    let scopes: HashMap<String, ResolvedScope> = channels::resolve_scopes(&chans, &items).into_iter().collect();
    let folders: HashMap<&str, Option<&str>> = items.iter().filter(|i| i.kind == "folder").map(|i| (i.item_id.as_str(), i.permission_scope_id.as_deref())).collect();
    Ok(moves.iter().any(|(channel_id, parent)| {
        let Some(parent) = parent.as_deref().filter(|p| !p.is_empty() && folders.contains_key(p)) else { return false };
        if chans.iter().find(|c| c.channel_id == *channel_id).is_some_and(|c| c.permission_scope_id.as_deref().is_some_and(|s| !s.is_empty()) || !c.follows_folder) {
            return false;
        }
        let now = scopes.get(channel_id);
        if now.and_then(|n| n.folder_id.as_deref()) == Some(parent) {
            return false;
        }
        folders[parent] != now.and_then(|n| n.scope_id.as_deref())
    }))
}

fn may_move(conn: &Conn, st: &Standing) -> bool {
    if !st.has("manage_channels") {
        conn.emit("server:error", json!({ "error": "forbidden", "message": "You do not have permission to do that (manage_channels).", "permission": "manage_channels" }));
    }
    st.has("manage_channels")
}

/// What a handler asks for once its write is in: `Some(true)` when access moved too.
fn finish(state: &State, conn: &Conn, done: rusqlite::Result<Option<bool>>, event: &str, error: &str, message: &str) {
    match done {
        Ok(Some(moved)) => {
            if moved {
                refresh_access(state);
            }
            broadcast_details(state);
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("{event} failed {e}");
            fail(conn, error, message);
        }
    }
}

/// Behind `manage_channels`, since it names every hidden channel and its gate.
pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_channels"))?.is_none() {
            return Ok(());
        }
        let chans = channels::list_channels(&db)?;
        let scopes: HashMap<String, ResolvedScope> = channels::resolve_scopes(&chans, &channels::list_sidebar_items(&db)?).into_iter().collect();
        let list: Vec<Value> = chans
            .iter()
            .map(|c| {
                let s = scopes.get(&c.channel_id);
                json!({
                    "id": c.channel_id, "name": c.name, "type": c.kind, "description": c.description, "position": c.position,
                    "requirePushToTalk": c.require_push_to_talk, "disableRnnoise": c.disable_rnnoise, "maxBitrate": c.max_bitrate,
                    "eSportsMode": c.esports_mode, "textInVoice": c.text_in_voice, "layout": c.layout, "automated": c.automated,
                    "defaultNotificationLevel": c.notification_level(), "forumTags": c.forum_tags,
                    "permissionScopeId": s.and_then(|s| s.scope_id.clone()), "followsFolder": s.is_some_and(|s| s.follows_folder),
                })
            })
            .collect();
        conn.emit("server:channels", json!({ "serverId": state.cfg.server_id, "channels": list }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:channels:list failed {e}");
        fail(conn, "channels_failed", "Failed to list channels.");
    }
}

/// The scope isn't touched: only the scope handlers decide who can see a channel.
pub(crate) fn upsert(state: &State, conn: &Conn, p: &Value) {
    if !(p.get("name").is_some_and(Value::is_string) && p.get("type").is_some_and(Value::is_string)) {
        return fail(conn, "invalid_payload", "name and type required.");
    }
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        // `payload.channelId?.trim()` throws on anything but a string.
        let given = match p.get("channelId") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(crate::js::trim(s).to_string()).filter(|s| !s.is_empty()),
            Some(_) => return Err(rusqlite::Error::InvalidQuery),
        };
        let channel_id = given.unwrap_or_else(|| format!("chan_{}", &crate::db::members::random_uuid()[..10]));
        // An edit adds no sidebar row, so a rename can't undo one taken out on purpose.
        let is_new = match channels::list_channels(&db) {
            Ok(c) => !c.iter().any(|c| c.channel_id == channel_id),
            Err(e) => {
                eprintln!("could not tell whether the channel is new {e}");
                false
            }
        };
        let kind = p["type"].as_str().unwrap();
        let truthy = |k: &str| crate::js::truthy(p.get(k));
        let text_in_voice = match p.get("textInVoice").filter(|v| !v.is_null()) {
            Some(v) => crate::js::truthy(Some(v)),
            None => is_new && kind == "voice",
        };
        let now = crate::time::iso_now();
        channels::upsert_channel(
            &db,
            &ChannelWrite {
                channel_id: &channel_id, name: p["name"].as_str().unwrap(), voice: kind == "voice", position: p.get("position").and_then(Value::as_f64),
                description: p.get("description").filter(|v| !v.is_null()).map(crate::js::string), push_to_talk: truthy("requirePushToTalk"),
                disable_rnnoise: truthy("disableRnnoise"), max_bitrate: p.get("maxBitrate").and_then(Value::as_f64), esports_mode: truthy("eSportsMode"),
                text_in_voice, forum: p.get("layout").and_then(Value::as_str) == Some("forum"), automated: truthy("automated"),
                forum_tags: p.get("forumTags").and_then(Value::as_array).map(Vec::as_slice), notification: p.get("defaultNotificationLevel").and_then(Value::as_str),
            },
            &now,
        )?;
        if is_new {
            let parent = p.get("parentItemId").filter(|v| !v.is_null()).map(crate::js::string);
            if let Err(e) = channels::add_channel_row(&db, &channel_id, parent, &now) {
                eprintln!("could not add a sidebar row for the new channel {e}");
            }
        }
        audit(&db, Some(&auth.server_user_id), "channel_upsert", Some(&channel_id), Some(json!({ "name": p["name"], "type": p["type"] })));
        Ok(Some(false))
    })();
    finish(state, conn, done, "server:channels:upsert", "channels_update_failed", "Failed to update channel.");
}

/// Its own event, so a rename from a client that doesn't know posters can't clear one.
pub(crate) fn look(state: &State, conn: &Conn, p: &Value) {
    let Some(channel_id) = p.get("channelId").and_then(Value::as_str) else { return fail(conn, "invalid_payload", "channelId required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let channel_id = crate::js::trim(channel_id);
        let poster = p.get("poster").and_then(crate::card::poster);
        let color = crate::card::hex(p.get("color"));
        if !channels::set_look(&db, channel_id, poster.as_ref(), color.as_deref(), &crate::time::iso_now())? {
            fail(conn, "channel_not_found", "That channel doesn't exist.");
            return Ok(None);
        }
        audit(&db, Some(&auth.server_user_id), "channel_look", Some(channel_id), None);
        Ok(Some(false))
    })();
    finish(state, conn, done, "server:channels:look", "channels_update_failed", "Failed to update channel.");
}

pub(crate) fn delete(state: &State, conn: &Conn, p: &Value) {
    let Some(channel_id) = p.get("channelId").and_then(Value::as_str).map(|c| crate::js::trim(c).to_string()) else {
        return fail(conn, "invalid_payload", "channelId required.");
    };
    let Some(db) = &state.db else { return };
    let auth = auth_with(state, &db.lock().unwrap(), conn, p, Some("manage_channels"));
    let auth = match auth {
        Ok(Some((a, _))) => a,
        Ok(None) => return,
        Err(e) => return finish(state, conn, Err(e), "server:channels:delete", "channels_delete_failed", "Failed to delete channel."),
    };
    let voice = channels::list_channels(&db.lock().unwrap()).unwrap_or_default().iter().any(|c| c.channel_id == channel_id && c.kind == "voice");
    // Nothing to restore them into, so a held call goes too.
    if voice {
        let inside: Vec<String> = {
            let clients = state.clients.lock().unwrap();
            sockets(state)
                .into_iter()
                .filter(|s| clients.get(&s.id).is_some_and(|c| c.gryt_user_id.is_some() && c.voice.has_joined_channel && c.voice.voice_channel_id == channel_id))
                .map(|s| s.id)
                .collect()
        };
        for id in &inside {
            crate::voice::leave_channel(state, id, true);
        }
        crate::members::sync_all_clients(state);
        crate::members::broadcast_member_list(state);
    }
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        channels::delete_channel(&db, &channel_id)?;
        forget_dedupe(state);
        let now = crate::time::iso_now();
        // TS ignores a failure here: the channel is already gone.
        if let Ok(items) = channels::list_sidebar_items(&db) {
            for it in items.iter().filter(|i| i.kind == "channel" && i.channel_id.as_deref() == Some(channel_id.as_str())) {
                if channels::delete_sidebar_item(&db, &it.item_id, &now).is_err() {
                    break;
                }
            }
        }
        audit(&db, Some(&auth.server_user_id), "channel_delete", Some(&channel_id), None);
        Ok(Some(false))
    })();
    finish(state, conn, done, "server:channels:delete", "channels_delete_failed", "Failed to delete channel.");
}

/// The whole record goes back with its new position, since an upsert sets every column.
pub(crate) fn reorder(state: &State, conn: &Conn, p: &Value) {
    let Some(order) = p.get("order").and_then(Value::as_array) else { return fail(conn, "invalid_payload", "order required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let chans = channels::list_channels(&db)?;
        let now = crate::time::iso_now();
        let mut pos = 10.0;
        for id in order.iter().filter_map(Value::as_str) {
            let Some(c) = chans.iter().find(|c| c.channel_id == id) else { continue };
            channels::upsert_channel(
                &db,
                &ChannelWrite {
                    channel_id: &c.channel_id, name: &c.name, voice: c.kind == "voice", position: Some(pos), description: c.description.clone(),
                    push_to_talk: c.require_push_to_talk, disable_rnnoise: c.disable_rnnoise, max_bitrate: c.max_bitrate.map(|b| b as f64),
                    esports_mode: c.esports_mode, text_in_voice: c.text_in_voice, forum: c.layout == "forum", automated: c.automated,
                    forum_tags: Some(&c.forum_tags), notification: c.default_notification,
                },
                &now,
            )?;
            pos += 10.0;
        }
        audit(&db, Some(&auth.server_user_id), "channels_reorder", None, Some(json!({ "order": order })));
        Ok(Some(false))
    })();
    finish(state, conn, done, "server:channels:reorder", "channels_reorder_failed", "Failed to reorder.");
}

/// Filtered as `server:details` is, so a hidden channel's row can't be had by asking here.
pub(crate) fn sidebar(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, None)? else { return Ok(()) };
        channels::ensure_default_sidebar_items(&db, &state.cfg, crate::time::now_ms())?;
        let (sid, gryt) = (Some(auth.server_user_id.as_str()), Some(auth.gryt_user_id.as_str()));
        let all = channels::list_sidebar_items(&db)?;
        let visible = crate::permissions::visible_channel_ids(&db, sid, gryt);
        let visible: HashSet<&str> = visible.iter().map(String::as_str).collect();
        let items = crate::permissions::visible_sidebar_items(&all, &visible, crate::permissions::keeps_empty_folders(&db, sid, gryt));
        let items: Vec<Value> = items
            .iter()
            .map(|it| json!({ "id": it.item_id, "kind": it.kind, "position": it.position, "channelId": it.channel_id, "spacerHeight": it.spacer_height, "label": it.label }))
            .collect();
        conn.emit("server:sidebar", json!({ "serverId": state.cfg.server_id, "items": items }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:sidebar:list failed {e}");
        fail(conn, "sidebar_failed", "Failed to list sidebar.");
    }
}

pub(crate) fn item_upsert(state: &State, conn: &Conn, p: &Value) {
    let (Some(item_id), Some(kind)) = (p.get("itemId").and_then(Value::as_str), p.get("kind").and_then(Value::as_str)) else {
        return fail(conn, "invalid_payload", "itemId and kind required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_sidebar"))? else { return Ok(None) };
        let text = |k: &str| p.get(k).filter(|v| !v.is_null()).map(crate::js::string);
        if let Some(ch) = p.get("channelId").filter(|v| kind == "channel" && crate::js::truthy(Some(v))).map(crate::js::string) {
            let parent = p.get("parentItemId").and_then(Value::as_str).map(String::from);
            if moves_change_access(&db, &[(ch, parent)])? && !may_move(conn, &st) {
                return Ok(None);
            }
        }
        let before = scope_map(&db)?;
        let item = ItemWrite {
            item_id, kind, position: p.get("position").and_then(Value::as_f64), channel_id: text("channelId"),
            spacer_height: p.get("spacerHeight").filter(|v| !v.is_null()).map(crate::polls::js_number), label: text("label"), parent_item_id: text("parentItemId"),
        };
        channels::upsert_sidebar_item(&db, &item, &crate::time::iso_now())?;
        let moved = scopes_differ(&before, &scope_map(&db)?);
        audit(&db, Some(&auth.server_user_id), "sidebar_item_upsert", Some(item_id), Some(json!({ "kind": kind })));
        Ok(Some(moved))
    })();
    finish(state, conn, done, "server:sidebar:item:upsert", "sidebar_update_failed", "Failed to update sidebar.");
}

pub(crate) fn item_delete(state: &State, conn: &Conn, p: &Value) {
    let Some(item_id) = p.get("itemId").and_then(Value::as_str) else { return fail(conn, "invalid_payload", "itemId required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_sidebar"))? else { return Ok(None) };
        let before = scope_map(&db)?;
        channels::delete_sidebar_item(&db, item_id, &crate::time::iso_now())?;
        let moved = scopes_differ(&before, &scope_map(&db)?);
        audit(&db, Some(&auth.server_user_id), "sidebar_item_delete", Some(item_id), None);
        Ok(Some(moved))
    })();
    finish(state, conn, done, "server:sidebar:item:delete", "sidebar_delete_failed", "Failed to delete sidebar item.");
}

/// One drag moves order and folder together. A bare id keeps its folder, or every folder empties.
pub(crate) fn sidebar_reorder(state: &State, conn: &Conn, p: &Value) {
    let Some(order) = p.get("order").and_then(Value::as_array) else { return fail(conn, "invalid_payload", "order required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_sidebar"))? else { return Ok(None) };
        let items = channels::list_sidebar_items(&db)?;
        let placed: Vec<(&channels::SidebarItem, Option<Value>)> = order
            .iter()
            .filter_map(|entry| {
                let object = entry.is_object() || entry.is_array();
                let raw = if object { entry.get("itemId").cloned().unwrap_or(Value::Null) } else { entry.clone() };
                let id = if crate::js::truthy(Some(&raw)) { crate::js::trim(&crate::js::string(&raw)).to_string() } else { String::new() };
                let it = items.iter().find(|i| i.item_id == id)?;
                let parent = match entry.as_object().and_then(|o| o.get("parentItemId")) {
                    Some(v) => (!v.is_null()).then(|| v.clone()),
                    None => it.parent_item_id.clone().map(Value::from),
                };
                Some((it, parent))
            })
            .collect();
        let moves: Vec<(String, Option<String>)> = placed
            .iter()
            .filter_map(|(it, parent)| it.channel_id.clone().filter(|c| it.kind == "channel" && !c.is_empty()).map(|c| (c, parent.as_ref().and_then(Value::as_str).map(String::from))))
            .collect();
        if moves_change_access(&db, &moves)? && !may_move(conn, &st) {
            return Ok(None);
        }
        let before = scope_map(&db)?;
        let now = crate::time::iso_now();
        let mut pos = 10.0;
        for (it, parent) in &placed {
            let item = ItemWrite {
                item_id: &it.item_id, kind: it.kind, position: Some(pos), channel_id: it.channel_id.clone(), spacer_height: it.spacer_height.map(|h| h as f64),
                label: it.label.clone(), parent_item_id: parent.as_ref().map(crate::js::string),
            };
            channels::upsert_sidebar_item(&db, &item, &now)?;
            pos += 10.0;
        }
        let moved = scopes_differ(&before, &scope_map(&db)?);
        audit(&db, Some(&auth.server_user_id), "sidebar_reorder", None, Some(json!({ "order": order })));
        Ok(Some(moved))
    })();
    finish(state, conn, done, "server:sidebar:reorder", "sidebar_reorder_failed", "Failed to reorder sidebar.");
}

fn effect(allow: bool) -> &'static str {
    if allow { "allow" } else { "deny" }
}

fn rules_json(rules: &[channels::Rule]) -> Vec<Value> {
    rules.iter().map(|r| json!({ "roleId": r.role_id, "permission": r.permission, "effect": effect(r.allow) })).collect()
}

/// `describeScope`: null is Everyone, a template shows its name, anything else is Custom.
fn describe(db: &Connection, scope_id: Option<&str>) -> rusqlite::Result<serde_json::Map<String, Value>> {
    let id = scope_id.filter(|s| !s.is_empty());
    let scope = match id {
        Some(s) => channels::scope(db, s)?,
        None => None,
    };
    let rules = match id {
        Some(s) => rules_json(&channels::rules_of(db, s)?),
        None => Vec::new(),
    };
    let mut m = serde_json::Map::new();
    m.insert("scopeId".into(), json!(scope_id));
    m.insert("isTemplate".into(), scope.as_ref().is_some_and(|s| s.is_template).into());
    m.insert("name".into(), json!(scope.and_then(|s| s.name)));
    m.insert("rules".into(), rules.into());
    Ok(m)
}

/// `templateNames`: names without the rules they hold.
fn template_names(db: &Connection) -> rusqlite::Result<Value> {
    Ok(channels::templates(db)?.into_iter().map(|t| json!({ "id": t.scope_id, "name": t.name, "isSystem": t.is_system })).collect())
}

/// `channelScopeReply`: while a channel follows a folder, the folder's scope is what it reads.
fn channel_scope_reply(state: &State, db: &Connection, channel_id: &str) -> rusqlite::Result<Value> {
    let items = channels::list_sidebar_items(db)?;
    let scopes: HashMap<String, ResolvedScope> = channels::resolve_scopes(&channels::list_channels(db)?, &items).into_iter().collect();
    let resolved = scopes.get(channel_id);
    let folder = resolved.and_then(|r| r.folder_id.as_deref()).and_then(|f| items.iter().find(|i| i.item_id == f));
    let mut m = serde_json::Map::new();
    m.insert("serverId".into(), json!(state.cfg.server_id));
    m.insert("channelId".into(), json!(channel_id));
    m.insert("permissions".into(), json!(crate::permissions::CHANNEL_PERMISSIONS));
    m.extend(describe(db, resolved.and_then(|r| r.scope_id.as_deref()))?);
    m.insert("templates".into(), template_names(db)?);
    m.insert("followsFolder".into(), resolved.is_some_and(|r| r.follows_folder).into());
    m.insert("folder".into(), folder.map_or(Value::Null, |f| json!({ "id": f.item_id, "name": f.label })));
    Ok(Value::Object(m))
}

/// The rules a payload sends. A missing role reads as "undefined", and a list that isn't one throws
/// after the scope is written, both as in TS (GRYT-2310).
fn payload_rules(p: &Value) -> rusqlite::Result<Vec<(String, String, String)>> {
    let list = match p.get("rules") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(a)) => a,
        Some(_) => return Err(rusqlite::Error::InvalidQuery),
    };
    list.iter()
        .map(|r| {
            let o = r.as_object().ok_or(rusqlite::Error::InvalidQuery)?;
            let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            Ok((o.get("roleId").map_or("undefined".into(), crate::js::string), text("permission"), text("effect")))
        })
        .collect()
}

/// `chosenScope`: `custom` reuses the private scope it already has, `templateId` must name a
/// template (None if it doesn't), and neither is Everyone.
fn chosen_scope(db: &Connection, current: Option<&str>, p: &Value, now: &str) -> rusqlite::Result<Option<Option<String>>> {
    if crate::js::truthy(p.get("custom")) {
        let existing = match current.filter(|c| !c.is_empty()) {
            Some(c) => channels::scope(db, c)?,
            None => None,
        };
        let id = match existing.filter(|s| !s.is_template) {
            Some(s) => s.scope_id,
            None => channels::create_scope(db, None, None, false, now)?,
        };
        channels::replace_rules(db, &id, &payload_rules(p)?, now)?;
        return Ok(Some(Some(id)));
    }
    if let Some(t) = p.get("templateId").filter(|t| crate::js::truthy(Some(t))) {
        let is_template = match t.as_str() {
            Some(id) => channels::scope(db, id)?.is_some_and(|s| s.is_template),
            None => false,
        };
        return Ok(is_template.then(|| Some(t.as_str().unwrap().to_string())));
    }
    Ok(Some(None))
}

fn audit_choice(p: &Value) -> Value {
    json!({ "templateId": p.get("templateId").cloned().unwrap_or(Value::Null), "custom": crate::js::truthy(p.get("custom")) })
}

/// Templates only: a channel's private scope comes with the channel's own scope reply.
pub(crate) fn templates(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_roles"))?.is_none() {
            return Ok(());
        }
        let rules = channels::all_permission_rules(&db)?;
        // Editing a template changes every channel on it at once, so this is the number to know first.
        let mut used: HashMap<String, usize> = HashMap::new();
        for (_, r) in channels::resolve_scopes(&channels::list_channels(&db)?, &channels::list_sidebar_items(&db)?) {
            if let Some(s) = r.scope_id.filter(|s| !s.is_empty()) {
                *used.entry(s).or_default() += 1;
            }
        }
        let list: Vec<Value> = channels::templates(&db)?
            .iter()
            .map(|t| {
                json!({
                    "id": t.scope_id, "name": t.name, "isSystem": t.is_system, "channelCount": used.get(&t.scope_id).copied().unwrap_or(0),
                    "rules": rules.get(&t.scope_id).map(|r| rules_json(r)).unwrap_or_default(),
                })
            })
            .collect();
        conn.emit("server:permissions:templates", json!({ "serverId": state.cfg.server_id, "permissions": crate::permissions::CHANNEL_PERMISSIONS, "templates": list }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:permissions:templates:list failed {e}");
        fail(conn, "templates_failed", "Failed to list permission templates.");
    }
}

/// The one edit that can hide several channels at once, so everyone's access is checked after.
pub(crate) fn template_save(state: &State, conn: &Conn, p: &Value) {
    if !p.get("name").and_then(Value::as_str).is_some_and(|n| !crate::js::trim(n).is_empty()) {
        return fail(conn, "invalid_payload", "name required.");
    }
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_roles"))? else { return Ok(None) };
        // `options.scopeId?.trim()` throws on anything but a string.
        let given = match p.get("templateId") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.as_str()),
            Some(_) => return Err(rusqlite::Error::InvalidQuery),
        };
        let now = crate::time::iso_now();
        let id = channels::create_scope(&db, given, p["name"].as_str(), true, &now)?;
        let rules = payload_rules(p)?;
        channels::replace_rules(&db, &id, &rules, &now)?;
        audit(&db, Some(&auth.server_user_id), "permission_template_save", Some(&id), Some(json!({ "name": p["name"], "rules": rules.len() })));
        Ok(Some(true))
    })();
    finish(state, conn, done, "server:permissions:template:save", "template_save_failed", "Failed to save the template.");
}

/// What used it goes to Everyone, which only widens access, so nobody is evicted.
pub(crate) fn template_delete(state: &State, conn: &Conn, p: &Value) {
    let Some(id) = p.get("templateId").and_then(Value::as_str) else { return fail(conn, "invalid_payload", "templateId required.") };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_roles"))? else { return Ok(None) };
        channels::delete_template(&db, id, &crate::time::iso_now())?;
        forget_dedupe(state);
        audit(&db, Some(&auth.server_user_id), "permission_template_delete", Some(id), None);
        Ok(Some(false))
    })();
    finish(state, conn, done, "server:permissions:template:delete", "template_delete_failed", "Failed to delete the template.");
}

/// Choosing a scope is `manage_channels`; what a template says stays behind `manage_roles`.
pub(crate) fn scope_get(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_channels"))?.is_none() {
            return Ok(());
        }
        let Some(channel_id) = p.get("channelId").and_then(Value::as_str) else {
            fail(conn, "invalid_payload", "channelId required.");
            return Ok(());
        };
        conn.emit("server:channels:scope", channel_scope_reply(state, &db, channel_id)?);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:channels:scope:get failed {e}");
        fail(conn, "scope_failed", "Failed to read channel permissions.");
    }
}

/// The channel's own scope, not its folder's: Custom from a folder copies what it shows.
pub(crate) fn scope_set(state: &State, conn: &Conn, p: &Value) {
    let Some(channel_id) = p.get("channelId").and_then(Value::as_str).map(|c| crate::js::trim(c).to_string()) else {
        return fail(conn, "invalid_payload", "channelId required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<String>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let Some(channel) = channels::list_channels(&db)?.into_iter().find(|c| c.channel_id == channel_id) else {
            fail(conn, "not_found", "No such channel.");
            return Ok(None);
        };
        let now = crate::time::iso_now();
        let Some(scope) = chosen_scope(&db, channel.permission_scope_id.as_deref(), p, &now)? else {
            fail(conn, "not_found", "No such template.");
            return Ok(None);
        };
        channels::set_channel_scope(&db, &channel_id, scope.as_deref(), false, &now)?;
        audit(&db, Some(&auth.server_user_id), "channel_scope_set", Some(&channel_id), Some(audit_choice(p)));
        Ok(Some(channel_id.clone()))
    })();
    match done {
        Ok(Some(channel)) => {
            forget_dedupe(state);
            evict_hidden(state, Some(&channel));
            crate::members::sync_all_clients(state);
            crate::members::broadcast_member_list(state);
            broadcast_details(state);
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("server:channels:scope:set failed {e}");
            fail(conn, "scope_set_failed", "Failed to set channel permissions.");
        }
    }
}

/// Back to whatever its folder says. The reply is the dialog's, since it can't know the folder's.
pub(crate) fn scope_follow(state: &State, conn: &Conn, p: &Value) {
    let Some(channel_id) = p.get("channelId").and_then(Value::as_str).map(|c| crate::js::trim(c).to_string()) else {
        return fail(conn, "invalid_payload", "channelId required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        if !channels::list_channels(&db)?.iter().any(|c| c.channel_id == channel_id) {
            fail(conn, "not_found", "No such channel.");
            return Ok(None);
        }
        channels::set_channel_scope(&db, &channel_id, None, true, &crate::time::iso_now())?;
        audit(&db, Some(&auth.server_user_id), "channel_scope_follow", Some(&channel_id), None);
        Ok(Some(true))
    })();
    match done {
        Ok(Some(_)) => {
            refresh_access(state);
            let reply = channel_scope_reply(state, &db.lock().unwrap(), &channel_id);
            match reply {
                Ok(r) => conn.emit("server:channels:scope", r),
                Err(e) => {
                    eprintln!("server:channels:scope:follow failed {e}");
                    return fail(conn, "scope_set_failed", "Failed to set channel permissions.");
                }
            }
            broadcast_details(state);
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("server:channels:scope:follow failed {e}");
            fail(conn, "scope_set_failed", "Failed to set channel permissions.");
        }
    }
}

/// `channelCount` is how many of its channels follow it, so how many a change reaches.
pub(crate) fn folder_scope_get(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_channels"))?.is_none() {
            return Ok(());
        }
        let Some(folder_id) = p.get("folderId").and_then(Value::as_str) else {
            fail(conn, "invalid_payload", "folderId required.");
            return Ok(());
        };
        let items = channels::list_sidebar_items(&db)?;
        let Some(folder) = items.iter().find(|i| i.item_id == folder_id && i.kind == "folder") else {
            fail(conn, "not_found", "No such folder.");
            return Ok(());
        };
        let following = channels::resolve_scopes(&channels::list_channels(&db)?, &items).into_iter().filter(|(_, r)| r.follows_folder && r.folder_id.as_deref() == Some(folder.item_id.as_str())).count();
        let mut m = serde_json::Map::new();
        m.insert("serverId".into(), json!(state.cfg.server_id));
        m.insert("folderId".into(), json!(folder.item_id));
        m.insert("permissions".into(), json!(crate::permissions::CHANNEL_PERMISSIONS));
        m.extend(describe(&db, folder.permission_scope_id.as_deref())?);
        m.insert("templates".into(), template_names(&db)?);
        m.insert("channelCount".into(), following.into());
        conn.emit("server:folders:scope", Value::Object(m));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("server:folders:scope:get failed {e}");
        fail(conn, "scope_failed", "Failed to read folder permissions.");
    }
}

/// As the channel's, for a folder, and so for every channel in it that follows it.
pub(crate) fn folder_scope_set(state: &State, conn: &Conn, p: &Value) {
    let Some(folder_id) = p.get("folderId").and_then(Value::as_str).map(|f| crate::js::trim(f).to_string()) else {
        return fail(conn, "invalid_payload", "folderId required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let items = channels::list_sidebar_items(&db)?;
        let Some(folder) = items.iter().find(|i| i.item_id == folder_id && i.kind == "folder") else {
            fail(conn, "not_found", "No such folder.");
            return Ok(None);
        };
        let now = crate::time::iso_now();
        let Some(scope) = chosen_scope(&db, folder.permission_scope_id.as_deref(), p, &now)? else {
            fail(conn, "not_found", "No such template.");
            return Ok(None);
        };
        channels::set_folder_scope(&db, &folder.item_id, scope.as_deref(), &now)?;
        audit(&db, Some(&auth.server_user_id), "folder_scope_set", Some(&folder.item_id), Some(audit_choice(p)));
        Ok(Some(true))
    })();
    finish(state, conn, done, "server:folders:scope:set", "scope_set_failed", "Failed to set folder permissions.");
}
