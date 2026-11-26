//! Channels and the sidebar from `socket/handlers/adminChannels.ts`. Scopes and templates follow.
//! shortcut: no rate limits until those are ported.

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

/// `evictNewlyHiddenEverywhere`: the gate only decides who arrives, so whoever can't see a voice
/// channel any more is taken out of it.
fn evict_hidden(state: &State) {
    let mut out = Vec::new();
    if let Some(db) = &state.db {
        let db = db.lock().unwrap();
        let voice: Vec<String> = channels::list_channels(&db).unwrap_or_default().into_iter().filter(|c| c.kind == "voice").map(|c| c.channel_id).collect();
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
    evict_hidden(state);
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
