//! `db/sqlite/discordBridge.ts`: the bridge's one row, its channel matches, message links,
//! member links and who's left out.

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

/// What the owner can switch off in the live bridge. Messages off stops new ones both ways.
pub(crate) const SYNC_KINDS: [&str; 9] = ["messages", "edits", "deletes", "replies", "reactions", "emoji", "pins", "threads", "files"];
pub(crate) const DIRECTIONS: [&str; 3] = ["to_gryt", "both", "to_discord"];

#[derive(Clone)]
pub(crate) struct Bridge {
    pub(crate) application_id: String,
    pub(crate) bot_token: String,
    pub(crate) guild_id: Option<String>,
    pub(crate) guild_name: Option<String>,
    pub(crate) status: String,
    pub(crate) direction: Option<String>,
    pub(crate) copy_status: String,
    pub(crate) copy_progress: Option<Value>,
    pub(crate) copy_started_by: Option<String>,
    pub(crate) sync_new_channels: bool,
    pub(crate) sync_off: Vec<String>,
    pub(crate) copy_identity: bool,
    pub(crate) claim_id: Option<String>,
}

fn sync_off(raw: Option<String>) -> Vec<String> {
    let v: Value = raw.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(Value::Null);
    v.as_array().into_iter().flatten().filter_map(Value::as_str).filter(|k| SYNC_KINDS.contains(k)).map(String::from).collect()
}

pub(crate) fn get(db: &Connection) -> rusqlite::Result<Option<Bridge>> {
    db.query_row(
        "SELECT application_id, bot_token, guild_id, guild_name, status, direction, copy_status, copy_progress, copy_started_by, sync_new_channels, sync_off, copy_identity, claim_id FROM discord_bridge WHERE id = 'bridge'",
        [],
        |r| {
            Ok(Bridge {
                application_id: r.get(0)?,
                bot_token: r.get(1)?,
                guild_id: r.get(2)?,
                guild_name: r.get(3)?,
                status: r.get(4)?,
                direction: r.get(5)?,
                copy_status: r.get(6)?,
                copy_progress: r.get::<_, Option<String>>(7)?.filter(|p| !p.is_empty()).and_then(|p| serde_json::from_str(&p).ok()),
                copy_started_by: r.get(8)?,
                sync_new_channels: r.get::<_, i64>(9)? != 0,
                sync_off: sync_off(r.get(10)?),
                copy_identity: r.get::<_, i64>(11)? == 1,
                claim_id: r.get(12)?,
            })
        },
    )
    .optional()
}

/// A new token keeps the linked guild, so a fresh token after a reset picks up where it was.
pub(crate) fn save_app(db: &Connection, application_id: &str, bot_token: &str, claim_id: Option<&str>) -> rusqlite::Result<()> {
    let now = crate::time::iso_now();
    db.execute(
        "INSERT INTO discord_bridge (id, application_id, bot_token, status, claim_id, created_at, updated_at) VALUES ('bridge', ?1, ?2, 'connecting', ?3, ?4, ?4)
         ON CONFLICT(id) DO UPDATE SET application_id = excluded.application_id, bot_token = excluded.bot_token,
           status = 'connecting', claim_id = COALESCE(excluded.claim_id, discord_bridge.claim_id), updated_at = excluded.updated_at",
        rusqlite::params![application_id, bot_token, claim_id, now],
    )
    .map(drop)
}

/// `updateDiscordBridge`: only the columns given.
pub(crate) fn update(db: &Connection, patch: &[(&str, rusqlite::types::Value)]) -> rusqlite::Result<()> {
    if patch.is_empty() {
        return Ok(());
    }
    let sets: String = patch.iter().map(|(k, _)| format!("{k} = ?, ")).collect();
    let mut values: Vec<rusqlite::types::Value> = patch.iter().map(|(_, v)| v.clone()).collect();
    values.push(crate::time::iso_now().into());
    db.execute(&format!("UPDATE discord_bridge SET {sets}updated_at = ? WHERE id = 'bridge'"), rusqlite::params_from_iter(values)).map(drop)
}

pub(crate) fn text(v: Option<&str>) -> rusqlite::types::Value {
    v.map_or(rusqlite::types::Value::Null, |s| s.to_string().into())
}


pub(crate) fn clear(db: &Connection) -> rusqlite::Result<()> {
    db.execute("DELETE FROM discord_bridge WHERE id = 'bridge'", []).map(drop)
}



pub(crate) fn list_excluded(db: &Connection, kind: &str) -> rusqlite::Result<Vec<String>> {
    db.prepare("SELECT id FROM discord_bridge_excluded WHERE kind = ?")?.query_map([kind], |r| r.get(0))?.collect()
}

/// Cheap enough per event: one row, read by its key.
pub(crate) fn syncs(db: &Connection, kind: &str) -> bool {
    !get(db).ok().flatten().is_some_and(|b| b.sync_off.iter().any(|k| k == kind))
}

pub(crate) fn excluded(db: &Connection, kind: &str, id: &str) -> bool {
    db.query_row("SELECT 1 FROM discord_bridge_excluded WHERE kind = ? AND id = ?", [kind, id], |_| Ok(())).optional().ok().flatten().is_some()
}

pub(crate) fn set_excluded(db: &Connection, kind: &str, id: &str, out: bool) -> rusqlite::Result<()> {
    if out {
        db.execute("INSERT OR IGNORE INTO discord_bridge_excluded (kind, id, created_at) VALUES (?, ?, ?)", [kind, id, &crate::time::iso_now()])
    } else {
        db.execute("DELETE FROM discord_bridge_excluded WHERE kind = ? AND id = ?", [kind, id])
    }
    .map(drop)
}

/// Discord user → (member, proof), in row order.
pub(crate) fn links(db: &Connection) -> rusqlite::Result<Vec<(String, String, String)>> {
    db.prepare("SELECT discord_user_id, server_user_id, proof FROM discord_member_links")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
}

pub(crate) fn unlink(db: &Connection, discord_user_id: &str) -> rusqlite::Result<bool> {
    Ok(db.execute("DELETE FROM discord_member_links WHERE discord_user_id = ?", [discord_user_id])? > 0)
}

/// The Discord person a member is linked to; an admin link is one to one.
pub(crate) fn linked_to(db: &Connection, server_user_id: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT discord_user_id FROM discord_member_links WHERE server_user_id = ?", [server_user_id], |r| r.get(0)).optional()
}

/// Everyone who wrote something that came from Discord, most messages first.
pub(crate) fn authors(db: &Connection) -> rusqlite::Result<Vec<(String, Option<String>, i64)>> {
    db.prepare(
        "SELECT substr(sender_server_id, 9) AS discord_user_id, MAX(sender_display_name) AS name, COUNT(*) AS messages
         FROM messages WHERE sender_server_id LIKE 'discord:%' GROUP BY sender_server_id ORDER BY messages DESC LIMIT 500",
    )?
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
    .collect()
}

/// The Gryt channel a Discord channel copies into: the owner's match, `derived` by default, or none when skipped.
pub(crate) fn gryt_channel_for(db: &Connection, discord_channel_id: &str, derived: &str) -> rusqlite::Result<Option<String>> {
    let row: Option<(String, i64)> = db.query_row("SELECT gryt_channel_id, skip FROM discord_bridge_channels WHERE discord_channel_id = ?", [discord_channel_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(match row {
        None => Some(derived.to_string()),
        Some((_, 1)) => None,
        Some((g, _)) => Some(g),
    })
}

/// The owner's match. A changed one only moves what's copied from now on.
pub(crate) fn set_channel_match(db: &Connection, discord_channel_id: &str, target: Option<&str>) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO discord_bridge_channels (discord_channel_id, gryt_channel_id, backfill_before, backfill_done, skip) VALUES (?, ?, NULL, 0, ?)
         ON CONFLICT(discord_channel_id) DO UPDATE SET gryt_channel_id = CASE WHEN excluded.skip = 1 THEN gryt_channel_id ELSE excluded.gryt_channel_id END, skip = excluded.skip",
        rusqlite::params![discord_channel_id, target.unwrap_or(""), i64::from(target.is_none())],
    )
    .map(drop)
}

/// Whether any channel here has a message yet: an empty server just becomes a copy of the Discord one.
pub(crate) fn channels_have_messages(db: &Connection) -> bool {
    db.query_row("SELECT 1 FROM messages m JOIN channels c ON c.channel_id = m.conversation_id LIMIT 1", [], |_| Ok(())).optional().ok().flatten().is_some()
}

/// The live tab's header: how much is matched, and when the last matched message was.
pub(crate) fn stats(db: &Connection) -> rusqlite::Result<(i64, Option<String>)> {
    db.query_row(
        "SELECT COUNT(*), MAX(m.created_at) FROM discord_bridge_messages b LEFT JOIN messages m ON m.conversation_id = b.gryt_conversation_id AND m.message_id = b.gryt_message_id",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}


#[cfg(test)]
mod tests {
    #[test]
    fn the_row_round_trips() {
        let dir = std::env::temp_dir().join(format!("gryt-bridge-db-{}", crate::db::members::random_uuid()));
        let db = crate::db::open(&dir).unwrap();
        assert!(super::get(&db).unwrap().is_none());
        super::save_app(&db, "1", "tok", Some("c")).unwrap();
        super::update(&db, &[("sync_off", r#"["edits","nope","pins"]"#.to_string().into()), ("status", "linked".to_string().into())]).unwrap();
        super::save_app(&db, "2", "tok2", None).unwrap();
        let b = super::get(&db).unwrap().unwrap();
        assert_eq!((b.application_id.as_str(), b.status.as_str(), b.claim_id.as_deref(), b.sync_off.clone()), ("2", "connecting", Some("c"), vec!["edits".to_string(), "pins".into()]));
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
