//! `discord/live.ts` and `layout.ts`: new Discord messages into Gryt, and Discord's channel
//! layout as it changes. shortcut: edits, pins, deletes, reactions and profile changes come in
//! the next slice.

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

fn upload_max(db: &Connection) -> u64 {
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
