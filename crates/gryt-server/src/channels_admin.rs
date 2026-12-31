use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::channels::{self, ChannelWrite, ItemWrite, ResolvedScope};
use crate::http::State;
use crate::moderation::audit;
use crate::permissions::Standing;
use crate::reports::auth_with;
use crate::socket::Conn;

#[track_caller]
fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

fn sockets(state: &State) -> Vec<Conn> {
    let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    s.sort_by_key(|c| c.seq);
    s
}

pub(crate) fn broadcast_details(state: &State) {
    for s in sockets(state) {
        if state.clients.lock().unwrap().get(&s.id).is_some_and(|c| c.gryt_user_id.as_deref().is_some_and(|g| !g.is_empty())) {
            crate::details::send_details(state, &s);
        }
    }
    crate::voice::push_all_capabilities(state);
}

fn forget_dedupe(state: &State) {
    state.last_clients.lock().unwrap().clear();
    state.last_members.lock().unwrap().clear();
}

fn evict_hidden(state: &State, only: Option<&str>) {
    let mut out = Vec::new();
    let mut held = Vec::new();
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
        held = state.stash.lock().unwrap().iter().map(|(sid, s)| (sid.clone(), s.voice_channel_id().to_string())).collect();
        held.retain(|(sid, ch)| voice.contains(ch) && !crate::permissions::may_view_channel(&db, ch, sid, None).unwrap_or(false));
    }
    for (sid, _) in &held {
        crate::voice::drop_held(state, sid);
    }
    for id in &out {
        crate::voice::leave_channel(state, id, false);
    }
    if !out.is_empty() || !held.is_empty() {
        crate::members::sync_all_clients(state);
        crate::members::broadcast_member_list(state);
    }
}

pub(crate) fn refresh_access(state: &State) {
    forget_dedupe(state);
    evict_hidden(state, None);
    if let Some(db) = &state.db {
        let db = db.lock().unwrap();
        crate::readme_draft::drop_editors(state, &db, |sid| !crate::permissions::effective_standing(&db, sid, None).has("manage_channels"));
    }
    crate::members::sync_all_clients(state);
    crate::members::broadcast_member_list(state);
}

fn scope_map(db: &Connection) -> rusqlite::Result<HashMap<String, ResolvedScope>> {
    channels::scopes_now(db)
}

fn scopes_differ(before: &HashMap<String, ResolvedScope>, after: &HashMap<String, ResolvedScope>) -> bool {
    before.len() != after.len() || before.iter().any(|(id, was)| after.get(id).map(|a| &a.scope_id) != Some(&was.scope_id))
}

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
                let layout = if crate::readme::is_book(&db, &c.channel_id).unwrap_or(false) { "readme" } else { c.layout };
                json!({
                    "id": c.channel_id, "name": c.name, "type": c.kind, "description": c.description, "position": c.position,
                    "requirePushToTalk": c.require_push_to_talk, "disableRnnoise": c.disable_rnnoise, "maxBitrate": c.max_bitrate,
                    "eSportsMode": c.esports_mode, "textInVoice": c.text_in_voice, "layout": layout, "automated": c.automated,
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

pub(crate) fn upsert(state: &State, conn: &Conn, p: &Value) {
    if !(p.get("name").is_some_and(Value::is_string) && p.get("type").is_some_and(Value::is_string)) {
        return fail(conn, "invalid_payload", "name and type required.");
    }
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let given = match p.get("channelId") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(crate::js::trim(s).to_string()).filter(|s| !s.is_empty()),
            Some(_) => return Err(rusqlite::Error::InvalidQuery),
        };
        let channel_id = given.unwrap_or_else(|| format!("chan_{}", &crate::db::members::random_uuid()[..10]));
        if crate::dm::is_conversation_id(&channel_id) {
            fail(conn, "invalid_channel_id", "Channel ids cannot start with dm_.");
            return Ok(None);
        }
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
        // An app that doesn't know the kind sends "chat" back, and the pages stay.
        match p.get("layout").and_then(Value::as_str) {
            Some("readme") if kind == "text" => crate::readme::set_book(&db, &channel_id, true)?,
            _ if crate::js::truthy(p.get("readmeOff")) => crate::readme::set_book(&db, &channel_id, false)?,
            _ => {}
        }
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
        // An app that doesn't know icons leaves the key out, and the icon stays.
        if let Some(icon) = p.get("icon") {
            channels::set_icon(&db, channel_id, icon.as_str().filter(|i| channels::is_icon(i)))?;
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
        crate::readme::forget(&db, &channel_id)?;
        crate::message_cache::forget(state, &channel_id);
        crate::browser::forget_channel(state, &channel_id);
        forget_dedupe(state);
        let now = crate::time::iso_now();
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
        // As they're stored, so what is checked here is what gets written.
        let kind = channels::sidebar_kind(kind);
        let (channel_id, parent_item_id) = (text("channelId").map(|c| channels::sidebar_id(&c)), text("parentItemId").map(|p| channels::sidebar_id(&p)));
        if let Some(ch) = channel_id.clone().filter(|c| kind == "channel" && !c.is_empty()) {
            if moves_change_access(&db, &[(ch, parent_item_id.clone())])? && !may_move(conn, &st) {
                return Ok(None);
            }
        }
        let before = scope_map(&db)?;
        let item = ItemWrite {
            item_id, kind, position: p.get("position").and_then(Value::as_f64), channel_id,
            spacer_height: p.get("spacerHeight").filter(|v| !v.is_null()).map(crate::polls::js_number), label: text("label"), parent_item_id,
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
            .filter_map(|(it, parent)| it.channel_id.clone().filter(|c| it.kind == "channel" && !c.is_empty()).map(|c| (c, parent.as_ref().map(|p| channels::sidebar_id(&crate::js::string(p))))))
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

fn template_names(db: &Connection) -> rusqlite::Result<Value> {
    Ok(channels::templates(db)?.into_iter().map(|t| json!({ "id": t.scope_id, "name": t.name, "isSystem": t.is_system })).collect())
}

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

// Custom rules, a template and "none" all replace what old_scope applies, so every choice goes through the same rank check.
fn may_set_rules(db: &Connection, conn: &Conn, st: &Standing, old_scope: Option<&str>, p: &Value) -> rusqlite::Result<bool> {
    let Some(new) = target_rules(db, p)? else { return Ok(true) };
    may_change_rules(db, conn, st, &scope_rule_keys(db, old_scope)?, &new)
}

// A new or dropped rule needs the editor to outrank its role, and an allow needs the permission.
fn may_change_rules(db: &Connection, conn: &Conn, st: &Standing, old: &[RuleKey], new: &[RuleKey]) -> rusqlite::Result<bool> {
    if st.is_owner {
        return Ok(true);
    }
    let ranks: HashMap<String, i64> = crate::db::roles::list_role_definitions(db)?.into_iter().map(|d| (d.role_id, d.rank)).collect();
    match rules_refusal(old, new, |r| ranks.get(r).copied(), st) {
        Some(why) => {
            fail(conn, "forbidden", why);
            Ok(false)
        }
        None => Ok(true),
    }
}

type RuleKey = (String, String, bool);

fn rule_key(role: &str, perm: &str, allow: bool) -> RuleKey {
    (crate::js::slice(crate::js::trim(role), 64).to_string(), perm.to_string(), allow)
}

fn scope_rule_keys(db: &Connection, scope: Option<&str>) -> rusqlite::Result<Vec<RuleKey>> {
    let Some(scope) = scope.filter(|s| !s.is_empty()) else { return Ok(Vec::new()) };
    Ok(channels::all_permission_rules(db)?.remove(scope).unwrap_or_default().iter().map(|r| rule_key(&r.role_id, &r.permission, r.allow)).collect())
}

// None for a templateId that isn't a template, so the caller's not-found reply wins.
fn target_rules(db: &Connection, p: &Value) -> rusqlite::Result<Option<Vec<RuleKey>>> {
    if crate::js::truthy(p.get("custom")) {
        let rules = payload_rules(p)?
            .iter()
            .filter(|(_, perm, effect)| crate::permissions::CHANNEL_PERMISSIONS.contains(&perm.as_str()) && (effect == "allow" || effect == "deny"))
            .map(|(role, perm, effect)| rule_key(role, perm, effect == "allow"))
            .collect();
        return Ok(Some(rules));
    }
    if let Some(t) = p.get("templateId").filter(|t| crate::js::truthy(Some(t))) {
        let Some(id) = t.as_str() else { return Ok(None) };
        if !channels::scope(db, id)?.is_some_and(|s| s.is_template) {
            return Ok(None);
        }
        return scope_rule_keys(db, Some(id)).map(Some);
    }
    Ok(Some(Vec::new()))
}

fn resolved_scope(db: &Connection, channel_id: &str) -> rusqlite::Result<Option<ResolvedScope>> {
    let scopes = channels::resolve_scopes(&channels::list_channels(db)?, &channels::list_sidebar_items(db)?);
    Ok(scopes.into_iter().find(|(c, _)| c == channel_id).map(|(_, r)| r))
}

// Added rules in payload order, then dropped ones, as TS walks them, so the same edit always gives the same refusal.
fn rules_refusal(old: &[RuleKey], new: &[RuleKey], rank: impl Fn(&str) -> Option<i64>, st: &Standing) -> Option<&'static str> {
    for (role, perm, allow) in new.iter().filter(|k| !old.contains(k)).chain(old.iter().filter(|k| !new.contains(k))) {
        if rank(role).is_some_and(|r| r >= st.rank) {
            return Some("Cannot change channel rules for a role at or above your own.");
        }
        if *allow && new.contains(&(role.clone(), perm.clone(), true)) && !st.has(perm) {
            return Some("Cannot allow a permission you do not have.");
        }
    }
    None
}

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

pub(crate) fn templates(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        if auth_with(state, &db, conn, p, Some("manage_roles"))?.is_none() {
            return Ok(());
        }
        let rules = channels::all_permission_rules(&db)?;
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

pub(crate) fn template_save(state: &State, conn: &Conn, p: &Value) {
    if !p.get("name").and_then(Value::as_str).is_some_and(|n| !crate::js::trim(n).is_empty()) {
        return fail(conn, "invalid_payload", "name required.");
    }
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_roles"))? else { return Ok(None) };
        let given = match p.get("templateId") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.as_str()),
            Some(_) => return Err(rusqlite::Error::InvalidQuery),
        };
        if !may_set_rules(&db, conn, &st, given, &json!({ "custom": true, "rules": p.get("rules") }))? {
            return Ok(None);
        }
        let now = crate::time::iso_now();
        let id = channels::create_scope(&db, given, p["name"].as_str(), true, &now)?;
        let rules = payload_rules(p)?;
        channels::replace_rules(&db, &id, &rules, &now)?;
        audit(&db, Some(&auth.server_user_id), "permission_template_save", Some(&id), Some(json!({ "name": p["name"], "rules": rules.len() })));
        Ok(Some(true))
    })();
    finish(state, conn, done, "server:permissions:template:save", "template_save_failed", "Failed to save the template.");
}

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

pub(crate) fn scope_set(state: &State, conn: &Conn, p: &Value) {
    let Some(channel_id) = p.get("channelId").and_then(Value::as_str).map(|c| crate::js::trim(c).to_string()) else {
        return fail(conn, "invalid_payload", "channelId required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<String>> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let Some(channel) = channels::list_channels(&db)?.into_iter().find(|c| c.channel_id == channel_id) else {
            fail(conn, "not_found", "No such channel.");
            return Ok(None);
        };
        let applied = resolved_scope(&db, &channel_id)?.and_then(|r| r.scope_id);
        if !may_set_rules(&db, conn, &st, applied.as_deref(), p)? {
            return Ok(None);
        }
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

pub(crate) fn scope_follow(state: &State, conn: &Conn, p: &Value) {
    let Some(channel_id) = p.get("channelId").and_then(Value::as_str).map(|c| crate::js::trim(c).to_string()) else {
        return fail(conn, "invalid_payload", "channelId required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        if !channels::list_channels(&db)?.iter().any(|c| c.channel_id == channel_id) {
            fail(conn, "not_found", "No such channel.");
            return Ok(None);
        }
        let applied = resolved_scope(&db, &channel_id)?;
        let items = channels::list_sidebar_items(&db)?;
        let folder = applied.as_ref().and_then(|r| r.folder_id.as_deref()).and_then(|f| items.iter().find(|i| i.item_id == f));
        let old = scope_rule_keys(&db, applied.as_ref().and_then(|r| r.scope_id.as_deref()))?;
        if !may_change_rules(&db, conn, &st, &old, &scope_rule_keys(&db, folder.and_then(|f| f.permission_scope_id.as_deref()))?)? {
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

pub(crate) fn folder_scope_set(state: &State, conn: &Conn, p: &Value) {
    let Some(folder_id) = p.get("folderId").and_then(Value::as_str).map(|f| crate::js::trim(f).to_string()) else {
        return fail(conn, "invalid_payload", "folderId required.");
    };
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<Option<bool>> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_channels"))? else { return Ok(None) };
        let items = channels::list_sidebar_items(&db)?;
        let Some(folder) = items.iter().find(|i| i.item_id == folder_id && i.kind == "folder") else {
            fail(conn, "not_found", "No such folder.");
            return Ok(None);
        };
        if !may_set_rules(&db, conn, &st, folder.permission_scope_id.as_deref(), p)? {
            return Ok(None);
        }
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

#[cfg(test)]
mod rule_tests {
    use super::{RuleKey, rules_refusal};
    use crate::permissions::Standing;

    fn rule(role: &str, perm: &str, allow: bool) -> RuleKey {
        (role.into(), perm.into(), allow)
    }

    #[test]
    fn channel_rules_stay_below_the_editor() {
        let rank = |r: &str| match r {
            "admin" => Some(80),
            "mod" => Some(50),
            "member" => Some(10),
            _ => None,
        };
        let st = Standing { role_id: "mod".into(), role_ids: vec!["mod".into()], rank: 50, permissions: vec!["read_messages", "send_messages"], is_owner: false, is_main_owner: false, gate: None };
        let set = |rules: &[RuleKey]| rules.to_vec();
        let kept = set(&[rule("admin", "read_messages", false)]);
        assert_eq!(rules_refusal(&kept, &set(&[rule("admin", "read_messages", false), rule("member", "send_messages", true)]), rank, &st), None);
        assert!(rules_refusal(&kept, &set(&[]), rank, &st).is_some());
        assert!(rules_refusal(&set(&[]), &set(&[rule("mod", "send_messages", true)]), rank, &st).is_some());
        assert!(rules_refusal(&set(&[]), &set(&[rule("member", "manage_messages", true)]), rank, &st).is_some());
        assert_eq!(rules_refusal(&set(&[]), &set(&[rule("member", "manage_messages", false)]), rank, &st), None);
        let (perm, high) = (rule("member", "manage_messages", true), rule("mod", "send_messages", true));
        assert_eq!(rules_refusal(&[], &[perm.clone(), high.clone()], rank, &st), Some("Cannot allow a permission you do not have."));
        assert_eq!(rules_refusal(&[], &[high, perm], rank, &st), Some("Cannot change channel rules for a role at or above your own."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scope_choice_names_the_rules_it_applies() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let db = crate::db::open(&dir).unwrap();
        let staff = channels::create_scope(&db, None, Some("Staff"), true, "x").unwrap();
        channels::replace_rules(&db, &staff, &[("admin".into(), "read_messages".into(), "deny".into())], "x").unwrap();
        let own = channels::create_scope(&db, None, None, false, "x").unwrap();
        let deny = vec![rule_key("admin", "read_messages", false)];
        assert_eq!(target_rules(&db, &json!({ "templateId": staff })).unwrap(), Some(deny.clone()));
        assert_eq!(target_rules(&db, &json!({ "templateId": own })).unwrap(), None);
        assert_eq!(target_rules(&db, &json!({ "templateId": null })).unwrap(), Some(Vec::new()));
        let custom = json!({ "custom": true, "rules": [{ "roleId": "member", "permission": "send_messages", "effect": "allow" }] });
        assert_eq!(target_rules(&db, &custom).unwrap(), Some(vec![rule_key("member", "send_messages", true)]));
        assert_eq!(scope_rule_keys(&db, Some(&staff)).unwrap(), deny);
        assert_eq!(scope_rule_keys(&db, None).unwrap(), Vec::<RuleKey>::new());
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn whoever_loses_a_channel_leaves_its_call_held_or_live() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let db = crate::db::open(&dir).unwrap();
        db.execute_batch(
            "INSERT INTO channel_permission_scopes (scope_id, created_at, updated_at) VALUES ('s', 'x', 'x');
             INSERT INTO channel_permission_rules (scope_id, role_id, permission, effect, created_at) VALUES ('s', 'member', 'read_messages', 'deny', 'x');
             INSERT INTO channels (channel_id, name, type, permission_scope_id, created_at, updated_at) VALUES ('lounge', 'Lounge', 'voice', 's', 'x', 'x'), ('open', 'Open', 'voice', NULL, 'x', 'x');",
        )
        .unwrap();
        let sid = |id: &str| crate::db::members::upsert_user(&db, id, id, None, 0).unwrap().server_user_id;
        let (ada, kari, nils) = (sid("acct-ada"), sid("acct-kari"), sid("acct-nils"));
        for s in [&ada, &kari, &nils] {
            crate::db::members::set_member_roles(&db, s, &["member"], 0).unwrap();
        }
        let state = State::new(crate::Config::from_map(&Default::default()), Some(db));
        let (sfu, _rx) = crate::sfu::attached(&state.cfg.server_id);
        let _ = state.sfu.set(sfu);
        let call = |sid: &str, room: &str| {
            let mut c = crate::http::Client { server_user_id: Some(sid.into()), gryt_user_id: Some(format!("acct-{sid}")), ..Default::default() };
            (c.voice.has_joined_channel, c.voice.voice_channel_id) = (true, room.into());
            c
        };
        for (id, who, room) in [("a", &ada, "lounge"), ("n", &nils, "open")] {
            state.sockets.lock().unwrap().insert(id.into(), Conn::test(id));
            state.clients.lock().unwrap().insert(id.into(), call(who, room));
        }
        crate::voice::socket_gone(&state, &Conn::test("k"), &call(&kari, "lounge"));
        refresh_access(&state);
        let rooms: Vec<String> = ["a", "n"].iter().map(|id| state.clients.lock().unwrap()[*id].voice.voice_channel_id.clone()).collect();
        assert_eq!(rooms, ["", "open"]);
        assert_eq!(crate::voice::held_channel(&state, &kari), None);
        drop(state);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
