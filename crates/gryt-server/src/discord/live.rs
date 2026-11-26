//! `discord/live.ts` and `layout.ts`: Discord's messages, edits, pins, deletes, reactions and
//! profiles into Gryt as they happen, and its channel layout as it changes.

use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use super::cache::Cache;
use crate::discord_import::cdn::{self, Cdn};
use crate::discord_import::imported_id;
use crate::discord_import::rows::{Assets, RowBuilder};
use crate::discord_import::store::{self, Media, Progress};
use crate::http::State;

const THREAD_TYPES: [i64; 3] = [10, 11, 12];

pub(crate) struct Place {
    pub(crate) conversation_id: String,
    pub(crate) discord_channel_id: String,
    pub(crate) thread_id: Option<String>,
}

/// `placeOf`: Discord's view of where a message is, in Gryt's terms. None outside the linked
/// server, for the bot's or the bridge's own messages, or for a channel not copied.
pub(crate) fn place_of(db: &Connection, cache: &Cache, m: &Value) -> rusqlite::Result<Option<Place>> {
    let Some(b) = super::db::get(db)? else { return Ok(None) };
    if m["guild_id"].as_str() != b.guild_id.as_deref() || b.guild_id.is_none() || b.direction.as_deref() == Some("to_discord") {
        return Ok(None);
    }
    let author = m["author"]["id"].as_str();
    if author.is_some() && author == cache.user.as_ref().and_then(|u| u["id"].as_str()) {
        return Ok(None);
    }
    if author.is_some_and(|a| super::db::excluded(db, "discord", a)) {
        return Ok(None);
    }
    if let Some(hook) = m["webhook_id"].as_str()
        && db.query_row("SELECT 1 FROM discord_bridge_channels WHERE webhook_id = ?", [hook], |_| Ok(())).optional()?.is_some()
    {
        return Ok(None);
    }
    let channel_id = m["channel_id"].as_str().unwrap_or_default().to_string();
    let thread = cache.guild(b.guild_id.as_deref().unwrap_or_default()).and_then(|g| g.threads.get(&channel_id).or_else(|| g.channels.get(&channel_id))).filter(|c| c["type"].as_i64().is_some_and(|t| THREAD_TYPES.contains(&t))).cloned();
    let parent = match &thread {
        Some(t) => t["parent_id"].as_str().map(String::from),
        None => Some(channel_id.clone()),
    };
    let Some(parent) = parent.filter(|p| !p.is_empty()) else { return Ok(None) };
    let Some(conversation_id) = super::db::gryt_channel_for(db, &parent, &imported_id("channel", &parent))? else { return Ok(None) };
    if db.query_row("SELECT 1 FROM channels WHERE channel_id = ?", [&conversation_id], |_| Ok(())).optional()?.is_none() {
        return Ok(None);
    }
    let thread_id = thread.as_ref().map(|_| imported_id("thread", &channel_id));
    Ok(Some(Place { conversation_id, discord_channel_id: channel_id, thread_id }))
}

/// `chat:new` to whoever the channel's messages reach, in history's shape.
pub(crate) fn emit(state: &State, db: &Connection, conversation_id: &str, event: &str, message: crate::db::messages::Message, stamp: bool) -> rusqlite::Result<()> {
    let mut shown = crate::chat::enrich_attachments(db, crate::chat::enrich_senders(db, vec![message])?)?.pop().unwrap_or_default();
    if stamp && let Some(at) = shown.get("created_at").and_then(Value::as_str).map(crate::time::reiso) {
        shown.insert("created_at".into(), at.into());
    }
    for c in crate::send::channel_recipients(state, db, conversation_id, None)? {
        c.emit(event, Value::Object(shown.clone()));
    }
    Ok(())
}

pub(crate) fn upload_max(db: &Connection) -> u64 {
    crate::db::members::server_config(db).ok().flatten().and_then(|c| c.upload_max_bytes).unwrap_or(25 * 1024 * 1024).max(0) as u64
}

fn link(db: &Connection, discord_message: &Value, conversation_id: &str) -> rusqlite::Result<()> {
    let (Some(id), Some(channel)) = (discord_message["id"].as_str(), discord_message["channel_id"].as_str()) else { return Ok(()) };
    db.execute(
        "INSERT OR IGNORE INTO discord_bridge_messages (gryt_message_id, gryt_conversation_id, discord_channel_id, discord_message_id, from_gryt) VALUES (?, ?, ?, ?, 0)",
        [&imported_id("message", id), conversation_id, channel, id],
    )
    .map(drop)
}

/// `MessageCreate`.
pub(crate) async fn created(state: &Arc<State>, cache: &std::sync::Mutex<Cache>, m: &Value) {
    let Some(db) = &state.db else { return };
    let (place, max) = {
        let db = db.lock().unwrap();
        let place = place_of(&db, &cache.lock().unwrap(), m).ok().flatten();
        let off = |k: &str| !super::db::syncs(&db, k);
        match place {
            Some(p) if !off("messages") && !(p.thread_id.is_some() && off("threads")) => (p, upload_max(&db)),
            _ => return,
        }
    };
    let dir = state.cfg.data_dir.join("tmp").join(format!("discord-live-{}-{}", crate::time::now_ms(), &crate::db::members::random_uuid()[..8]));
    let media = Media::Uploads(state.clone());
    // TS means to copy a new thread's history here, but never does: GRYT-2321.
    let mut dce = super::adapter::to_dce(m);
    {
        let db = db.lock().unwrap();
        if !super::db::syncs(&db, "files") {
            dce["attachments"] = Value::Array(Vec::new());
        }
        if !super::db::syncs(&db, "replies")
            && let Some(o) = dce.as_object_mut()
        {
            o.remove("reference");
        }
    }
    let files = Cdn::fetch(dir, max, cdn::refs(&dce)).await;
    let mut rows = RowBuilder::new(&media);
    let mut progress = Progress::default();
    let row = rows.build(&mut progress, &mut |w| eprintln!("[DiscordBridge] {w}"), &dce, &Assets::Cdn(&files), &HashMap::new(), &place.conversation_id, &place.discord_channel_id, place.thread_id.as_deref());
    let Some(row) = row else { return };
    {
        let db = db.lock().unwrap();
        if store::insert_rows(&db, std::slice::from_ref(&row)).unwrap_or(0) == 0 {
            return;
        }
        let _ = link(&db, m, &place.conversation_id);
        if let Some(t) = &place.thread_id {
            let _ = store::refresh_thread(&db, t);
        }
    }
    let db = db.lock().unwrap();
    let id = imported_id("message", m["id"].as_str().unwrap_or_default());
    if let Some(stored) = crate::db::messages::message_by_id(&db, &place.conversation_id, &id).ok().flatten()
        && let Err(e) = emit(state, &db, &place.conversation_id, "chat:new", stored, true)
    {
        eprintln!("[DiscordBridge] new message failed {e}");
    }
}

/// The layout syncs once a copy has started, and only into Gryt.
fn syncing(db: &Connection, guild_id: Option<&str>) -> bool {
    super::db::get(db).ok().flatten().is_some_and(|b| b.guild_id.as_deref() == guild_id && guild_id.is_some() && b.direction.as_deref() != Some("to_discord") && b.copy_status != "idle")
}

fn kind_of(t: i64) -> Option<&'static str> {
    match t {
        0 | 5 => Some("text"),
        2 | 13 => Some("voice"),
        15 => Some("forum"),
        _ => None,
    }
}

/// `renameServerChannel`: name and topic only; every other setting stays as the owner left it.
fn rename(db: &Connection, channel_id: &str, name: &str, topic: Option<&str>) -> rusqlite::Result<bool> {
    let n = crate::js::slice(crate::js::trim(name), 80);
    if n.is_empty() {
        return Ok(false);
    }
    let d = topic.map(|t| crate::js::slice(crate::js::trim(t), 200).to_string());
    Ok(db.execute("UPDATE channels SET name = ?, description = ?, updated_at = ? WHERE channel_id = ?", rusqlite::params![n, d, crate::time::iso_now(), channel_id])? > 0)
}

/// `attachLayoutSync`: new channels, renames and topics. A deleted Discord channel stops syncing
/// and keeps its Gryt channel; removing that is the owner's call.
pub(crate) fn layout(state: &State, cache: &std::sync::Mutex<Cache>, t: &str, d: &Value, before: Option<&Value>) -> rusqlite::Result<()> {
    let Some(db) = &state.db else { return Ok(()) };
    let db = db.lock().unwrap();
    let gid = d["guild_id"].as_str();
    if gid.is_none() || !syncing(&db, gid) {
        return Ok(());
    }
    let id = d["id"].as_str().unwrap_or_default();
    let derived = imported_id("channel", id);
    match t {
        "CHANNEL_CREATE" => {
            let Some(kind) = d["type"].as_i64().and_then(kind_of) else { return Ok(()) };
            if !super::db::get(&db)?.is_some_and(|b| b.sync_new_channels) {
                return super::db::set_channel_match(&db, id, None);
            }
            let Some(target) = super::db::gryt_channel_for(&db, id, &derived)? else { return Ok(()) };
            let clip = |v: &Value, n| crate::discord_import::content::clip(Some(v), n);
            let parent = d["parent_id"].as_str().map(String::from);
            let parent_name = parent.as_deref().and_then(|p| cache.lock().unwrap().guild(gid.unwrap_or_default())?.channels.get(p).cloned()).and_then(|p| clip(&p["name"], 80));
            // Passed as the owner's match even when it's new, so it gets no sidebar row: GRYT-2322.
            let plan = crate::discord_import::run::Channel::planned(id.into(), Some(target.clone()), clip(&d["name"], 80).unwrap_or_else(|| format!("channel-{id}")), kind, clip(&d["topic"], 200), parent, parent_name);
            crate::discord_import::run::create_channels(&db, &[plan])?;
            db.execute(
                "INSERT INTO discord_bridge_channels (discord_channel_id, gryt_channel_id, backfill_before, backfill_done) VALUES (?, ?, NULL, 1)
                 ON CONFLICT(discord_channel_id) DO UPDATE SET gryt_channel_id = excluded.gryt_channel_id, backfill_before = excluded.backfill_before, backfill_done = excluded.backfill_done",
                [id, &target],
            )?;
            drop(db);
            crate::details::broadcast_ui_update(state);
        }
        "CHANNEL_UPDATE" => {
            let topic = |c: &Value| c["topic"].as_str().map(String::from);
            if before.is_some_and(|b| b["name"] == d["name"] && topic(b) == topic(d)) {
                return Ok(());
            }
            let Some(target) = super::db::gryt_channel_for(&db, id, &derived)? else { return Ok(()) };
            if rename(&db, &target, d["name"].as_str().unwrap_or_default(), topic(d).as_deref())? {
                drop(db);
                crate::details::broadcast_ui_update(state);
            }
        }
        "CHANNEL_DELETE" => super::db::set_channel_match(&db, id, None)?,
        _ => {}
    }
    Ok(())
}

/// discord.js's `partial`: a message without its content or author.
fn partial(m: &Value) -> bool {
    !m["content"].is_string() || !m["author"].is_object()
}

/// `MessageUpdate`: an edit and a pin change, each only when it changed or the old copy wasn't known.
pub(crate) async fn updated(state: &Arc<State>, rest: &super::rest::Rest, cache: &std::sync::Mutex<Cache>, before: Option<Value>, d: &Value) {
    let Some(db) = &state.db else { return };
    let (channel, id) = (d["channel_id"].as_str().unwrap_or_default().to_string(), d["id"].as_str().unwrap_or_default().to_string());
    let cached = cache.lock().unwrap().message(&channel, &id).cloned().unwrap_or_else(|| d.clone());
    let m = if partial(&cached) {
        match rest.get(&format!("/channels/{channel}/messages/{id}")).await {
            Ok(full) => full,
            Err(e) => return eprintln!("[DiscordBridge] edit failed {e}"),
        }
    } else {
        cached
    };
    let (place, max, edits, pins) = {
        let db = db.lock().unwrap();
        let Some(place) = place_of(&db, &cache.lock().unwrap(), &m).ok().flatten() else { return };
        let was = before.as_ref().filter(|b| !partial(b));
        let edits = super::db::syncs(&db, "edits") && was.is_none_or(|b| b["content"] != m["content"]);
        let pins = super::db::syncs(&db, "pins") && was.is_none_or(|b| (b["pinned"] == true) != (m["pinned"] == true));
        (place, upload_max(&db), edits, pins)
    };
    let gid = imported_id("message", &id);
    if edits {
        let dce = super::adapter::to_dce(&m);
        let dir = state.cfg.data_dir.join("tmp").join(format!("discord-live-{}-{}", crate::time::now_ms(), &crate::db::members::random_uuid()[..8]));
        let files = Cdn::fetch(dir, max, cdn::refs(&dce)).await;
        let media = Media::Uploads(state.clone());
        let mut rows = RowBuilder::new(&media);
        let row = rows.build(&mut Progress::default(), &mut |w| eprintln!("[DiscordBridge] {w}"), &dce, &Assets::Cdn(&files), &HashMap::new(), &place.conversation_id, &place.discord_channel_id, place.thread_id.as_deref());
        if let Some(text) = row.and_then(|r| r.text) {
            let db = db.lock().unwrap();
            let changed = db.execute("UPDATE messages SET text = ?, edited_at = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![text, crate::time::iso_now(), place.conversation_id, gid]).unwrap_or(0);
            if changed > 0
                && let Some(updated) = crate::db::messages::message_by_id(&db, &place.conversation_id, &gid).ok().flatten()
                && let Err(e) = emit(state, &db, &place.conversation_id, "chat:edited", updated, false)
            {
                eprintln!("[DiscordBridge] edit failed {e}");
            }
        }
    }
    if pins {
        let db = db.lock().unwrap();
        let by = (m["pinned"] == true).then(|| "discord:0".to_string());
        let at = by.as_ref().map(|_| crate::time::iso_now());
        let changed = db.execute("UPDATE messages SET pinned_at = ?, pinned_by = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![at, by, place.conversation_id, gid]).unwrap_or(0);
        if changed > 0 && let Some(updated) = crate::db::messages::message_by_id(&db, &place.conversation_id, &gid).ok().flatten() {
            let event = serde_json::json!({ "conversation_id": place.conversation_id, "message_id": gid, "pinned_at": updated.get("pinned_at").cloned().unwrap_or(Value::Null), "pinned_by": updated.get("pinned_by").cloned().unwrap_or(Value::Null) });
            for c in crate::send::channel_recipients(state, &db, &place.conversation_id, None).unwrap_or_default() {
                c.emit("chat:pinned", event.clone());
            }
        }
    }
}

/// `MessageDelete`: the copy goes the way a moderator's delete does it.
pub(crate) fn deleted(state: &State, cache: &std::sync::Mutex<Cache>, before: Option<Value>, d: &Value) -> rusqlite::Result<()> {
    let Some(db) = &state.db else { return Ok(()) };
    let db = db.lock().unwrap();
    let m = before.unwrap_or_else(|| d.clone());
    let Some(place) = place_of(&db, &cache.lock().unwrap(), &m)? else { return Ok(()) };
    if !super::db::syncs(&db, "deletes") {
        return Ok(());
    }
    let id = imported_id("message", d["id"].as_str().unwrap_or_default());
    let Some(message) = crate::db::messages::message_by_id(&db, &place.conversation_id, &id)? else { return Ok(()) };
    crate::edits::delete_everywhere(state, &db, &place.conversation_id, &id, &message, false).map(drop)
}

/// `MessageReactionAdd` and `Remove`: a Discord person's reaction on the copy.
pub(crate) fn reacted(state: &State, cache: &std::sync::Mutex<Cache>, d: &Value, add: bool) -> rusqlite::Result<()> {
    let Some(db) = &state.db else { return Ok(()) };
    let db = db.lock().unwrap();
    let user = d["user_id"].as_str().unwrap_or_default();
    if !cache.lock().unwrap().knows_user(user) {
        return Ok(());
    }
    let bot = cache.lock().unwrap().user.as_ref().and_then(|u| u["id"].as_str().map(String::from));
    if Some(user) == bot.as_deref() || super::db::excluded(&db, "discord", user) || !super::db::syncs(&db, "reactions") {
        return Ok(());
    }
    let emoji = &d["emoji"];
    if emoji["id"].is_string() && !super::db::syncs(&db, "emoji") {
        return Ok(());
    }
    let (channel, mid) = (d["channel_id"].as_str().unwrap_or_default(), d["message_id"].as_str().unwrap_or_default());
    let known = cache.lock().unwrap().message(channel, mid).cloned();
    let m = known.unwrap_or_else(|| serde_json::json!({ "id": mid, "channel_id": channel, "guild_id": d["guild_id"] }));
    let place = place_of(&db, &cache.lock().unwrap(), &m)?;
    let src = if emoji["id"].is_string() { crate::discord_import::content::emoji_name(Some(&emoji["name"])).map(|n| format!(":{n}:")) } else { emoji["name"].as_str().map(String::from) };
    let (Some(place), Some(src)) = (place, src) else { return Ok(()) };
    let id = imported_id("message", mid);
    let Some(mut message) = crate::db::messages::message_by_id(&db, &place.conversation_id, &id)? else { return Ok(()) };
    let sid = format!("discord:{user}");
    let old = message.get("reactions").and_then(Value::as_array).cloned().unwrap_or_default();
    let src = Value::from(src);
    let next = if add {
        crate::edits::toggle(&old, &src, &sid)
    } else {
        if !old.iter().any(|r| r["src"] == src && r["users"].as_array().is_some_and(|u| u.iter().any(|x| x == &Value::from(sid.as_str())))) {
            return Ok(());
        }
        old.iter()
            .map(|r| {
                if r["src"] != src {
                    return r.clone();
                }
                let users: Vec<Value> = r["users"].as_array().into_iter().flatten().filter(|u| *u != &Value::from(sid.as_str())).cloned().collect();
                let mut r = r.clone();
                r["amount"] = users.len().into();
                r["users"] = users.into();
                r
            })
            .filter(|r| r["amount"].as_f64().is_some_and(|a| a > 0.0))
            .collect()
    };
    let stored = (!next.is_empty()).then(|| Value::Array(next));
    db.execute("UPDATE messages SET reactions = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![stored.as_ref().map(Value::to_string), place.conversation_id, id])?;
    message.insert("reactions".into(), stored.unwrap_or(Value::Null));
    emit(state, &db, &place.conversation_id, "chat:reaction", message, false)
}

/// `GuildMemberUpdate`: their copied messages take the name and picture they have now.
/// shortcut: discord.js's `UserUpdate` isn't followed; a member update carries the same change.
pub(crate) async fn profile(state: &Arc<State>, before: Option<Value>, d: &Value) {
    let Some(db) = &state.db else { return };
    let Some(gid) = d["guild_id"].as_str().filter(|g| super::db::get(&db.lock().unwrap()).ok().flatten().and_then(|b| b.guild_id).as_deref() == Some(*g)) else { return };
    let Some(after) = super::bridge::cached_guild(gid).and_then(|g| g.members.get(d["user"]["id"].as_str().unwrap_or_default()).cloned()) else { return };
    let same = |b: &Value| super::presence::display_name(b) == super::presence::display_name(&after) && super::presence::avatar_url(gid, b, 128) == super::presence::avatar_url(gid, &after, 128);
    if before.as_ref().is_none_or(same) || after["user"]["bot"] == true {
        return;
    }
    let id = after["user"]["id"].as_str().unwrap_or_default().to_string();
    let url = super::presence::avatar_url(gid, &after, 128);
    let max = upload_max(&db.lock().unwrap());
    let dir = state.cfg.data_dir.join("tmp").join(format!("discord-live-{}-{}", crate::time::now_ms(), &crate::db::members::random_uuid()[..8]));
    let files = Cdn::fetch(dir, max, [url.clone()]).await;
    let media = Media::Uploads(state.clone());
    let avatar = RowBuilder::new(&media).avatar(&mut Progress::default(), &url, &id, &Assets::Cdn(&files));
    let done = db.lock().unwrap().execute(
        "UPDATE messages SET sender_display_name = ?, sender_avatar_file_id = COALESCE(?, sender_avatar_file_id) WHERE sender_server_id = ?",
        rusqlite::params![super::presence::display_name(&after), avatar, format!("discord:{id}")],
    );
    if let Err(e) = done {
        eprintln!("[DiscordBridge] profile failed {e}");
    }
}
