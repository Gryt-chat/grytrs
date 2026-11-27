//! `runMigrations` from the TS server's `db/sqlite/connection.ts`, in its order, so an
//! older `gryt.db` upgrades here exactly as it would there.

use rusqlite::{Connection, OptionalExtension};

use crate::time::{iso_now, now_ms};

/// `ALTER TABLE t ADD COLUMN` for each definition, when the first one's column is missing.
/// The text is TS's, since SQLite appends it to the table's stored SQL.
const COLUMNS: &[(&str, &[&str])] = &[
    ("bots", &["more_permissions TEXT NOT NULL DEFAULT '[]'"]),
    ("bots", &["declined_permissions TEXT NOT NULL DEFAULT '[]'"]),
    ("push_devices", &["muted TEXT NOT NULL DEFAULT '[]'"]),
    ("push_devices", &["loud TEXT NOT NULL DEFAULT '[]'"]),
    ("push_devices", &["everyone INTEGER NOT NULL DEFAULT 0"]),
    ("push_devices", &["preview_key TEXT"]),
    ("push_devices", &["mls_device_id TEXT", "dm_preview_key TEXT", "dm_preview_sig TEXT"]),
    ("users", &["created_at TEXT DEFAULT ''"]),
    ("users", &["token_version INTEGER NOT NULL DEFAULT 0"]),
    ("channels", &["post_min_rank INTEGER"]),
    ("channels", &["view_min_rank INTEGER"]),
    ("channels", &["permission_scope_id TEXT"]),
    ("reports", &["unverified INTEGER NOT NULL DEFAULT 0"]),
    ("sidebar_items", &["parent_item_id TEXT"]),
    ("sidebar_items", &["permission_scope_id TEXT"]),
    ("channels", &["follows_folder INTEGER NOT NULL DEFAULT 1"]),
    ("role_definitions", &["grantable_by_invite INTEGER NOT NULL DEFAULT 0"]),
    ("role_definitions", &["mentionable INTEGER NOT NULL DEFAULT 0"]),
    ("mentions", &["kind TEXT NOT NULL DEFAULT 'user'"]),
    ("invites", &["granted_role_id TEXT"]),
    ("invites", &["granted_role_rank INTEGER"]),
    ("server_config", &["lan_open INTEGER NOT NULL DEFAULT 0"]),
    ("server_config", &["discoverable INTEGER NOT NULL DEFAULT 1"]),
    ("server_config", &["sfu_secret TEXT"]),
    ("users", &["nickname_change_count INTEGER NOT NULL DEFAULT 0"]),
    ("users", &["nickname_changed_at TEXT"]),
    // TS checks not_after; the two only ever arrive together.
    ("mls_key_packages", &["not_before INTEGER NOT NULL DEFAULT 0", "not_after INTEGER NOT NULL DEFAULT 0"]),
    ("mls_groups", &["group_info BLOB", "group_info_epoch INTEGER"]),
    ("server_config", &["join_policy TEXT NOT NULL DEFAULT 'invite'"]),
    ("files", &["dominant_color TEXT"]),
    ("files", &["thumbnail_px INTEGER"]),
    ("server_config", &["avatar_thumb_px INTEGER"]),
    ("bans", &["expires_at TEXT"]),
    ("users", &["is_server_muted INTEGER NOT NULL DEFAULT 0"]),
    ("users", &["is_server_deafened INTEGER NOT NULL DEFAULT 0"]),
    ("users", &["server_mute_expires_at TEXT"]),
    ("server_config", &["default_role_account TEXT NOT NULL DEFAULT 'member'"]),
    ("server_config", &["default_role_local TEXT NOT NULL DEFAULT 'member'"]),
    ("role_definitions", &["auto_grant_after_days INTEGER"]),
    ("role_definitions", &["auto_grant_after_messages INTEGER"]),
    ("server_config", &["bot_join_policy TEXT NOT NULL DEFAULT 'request'"]),
    ("users", &["avatar_worn TEXT"]),
    ("users", &["card_style TEXT"]),
    ("users", &["bio TEXT"]),
    ("users", &["pronouns TEXT"]),
    ("users", &["status_line TEXT"]),
    ("conversations", &["name TEXT"]),
    ("conversations", &["icon_file_id TEXT"]),
    ("users", &["banner_file_id TEXT"]),
    ("conversation_members", &["hidden_at TEXT"]),
    ("server_config", &["allow_dms INTEGER NOT NULL DEFAULT 1"]),
    ("server_config", &["spam_filter INTEGER NOT NULL DEFAULT 1"]),
    ("server_config", &["spam_sensitivity TEXT NOT NULL DEFAULT 'normal'"]),
    ("server_config", &["video_profiles INTEGER NOT NULL DEFAULT 1"]),
    ("server_config", &["chat_video_mode TEXT NOT NULL DEFAULT 'original'"]),
    ("server_config", &["plan_video_max TEXT"]),
    ("server_config", &["plan_mode TEXT NOT NULL DEFAULT 'active'"]),
    ("server_config", &["link_history INTEGER NOT NULL DEFAULT 1"]),
    ("server_config", &["external_emojis INTEGER NOT NULL DEFAULT 0"]),
    ("server_config", &["unread_from TEXT"]),
    ("users", &["dm_key_binding TEXT"]),
    ("users", &["dm_key_reset_binding TEXT", "dm_key_reset_at INTEGER"]),
    ("users", &["dm_key_seen_at INTEGER", "dm_key_holder TEXT"]),
    ("users", &["dm_key_handover TEXT", "dm_key_handover_from TEXT"]),
    ("users", &["account_key TEXT"]),
    ("users", &["person_key_binding TEXT"]),
    ("messages", &["sealed TEXT"]),
    ("messages", &["thread_id TEXT"]),
    ("channels", &["layout TEXT NOT NULL DEFAULT 'chat'"]),
    ("channels", &["automated INTEGER NOT NULL DEFAULT 0"]),
    ("channels", &["default_notification TEXT"]),
    ("channels", &["forum_tags TEXT"]),
    ("channels", &["poster TEXT"]),
    ("channels", &["color TEXT"]),
    ("threads", &["tags TEXT"]),
    ("threads", &["answer_message_id TEXT"]),
    ("messages", &["cards TEXT"]),
    ("messages", &["text_fallback INTEGER NOT NULL DEFAULT 0"]),
    ("messages", &["sender_display_name TEXT"]),
    ("messages", &["sender_avatar_file_id TEXT"]),
    ("messages", &["poll TEXT"]),
    ("messages", &["mls_seq INTEGER", "mls_sender_server_id TEXT"]),
    ("messages", &["pinned_at TEXT", "pinned_by TEXT"]),
    ("discord_bridge", &["direction TEXT"]),
    ("discord_bridge", &["copy_status TEXT NOT NULL DEFAULT 'idle'"]),
    ("discord_bridge", &["copy_progress TEXT"]),
    ("discord_bridge", &["copy_started_by TEXT"]),
    ("discord_bridge", &["sync_new_channels INTEGER NOT NULL DEFAULT 1"]),
    ("discord_bridge", &["sync_off TEXT NOT NULL DEFAULT '[]'"]),
    ("discord_bridge", &["claim_id TEXT"]),
    ("discord_bridge", &["copy_identity INTEGER NOT NULL DEFAULT 0"]),
    ("discord_bridge_channels", &["webhook_id TEXT"]),
    ("discord_bridge_channels", &["webhook_token TEXT"]),
    ("discord_bridge_channels", &["skip INTEGER NOT NULL DEFAULT 0"]),
    ("files", &["deleted_at TEXT"]),
    ("files", &["uploaded_by_server_user_id TEXT"]),
];

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT count(*) > 0 FROM pragma_table_info(?1) WHERE name = ?2", [table, column], |r| r.get(0))
}

fn exists(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row("SELECT count(*) > 0 FROM sqlite_master WHERE name = ?1", [name], |r| r.get(0))
}

/// Runs inside the caller's transaction; `check` decides afterwards whether it commits.
pub(super) fn run(conn: &Connection, fresh: &Connection) -> rusqlite::Result<()> {
    let had_fts = exists(conn, "messages_fts")?;
    let had_attachments = exists(conn, "message_attachments")?;
    // createSchema's CREATE ... IF NOT EXISTS: what a fresh file has and this one lacks.
    // Tables first, as TS has them before any ALTER; the rest after, as some index a new column.
    let mut stmt = fresh.prepare(
        "SELECT type, name, sql FROM sqlite_master WHERE sql IS NOT NULL
         AND NOT (type = 'table' AND name GLOB 'messages_fts_*') ORDER BY type <> 'table', rowid",
    )?;
    let objects: Vec<(String, String, String)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    let mut later = Vec::new();
    for (kind, name, sql) in &objects {
        if exists(conn, name)? {
            continue;
        }
        if kind == "table" { conn.execute_batch(sql)? } else { later.push(sql) }
    }

    for (table, defs) in COLUMNS {
        let first = defs[0].split(' ').next().unwrap_or_default();
        if has_column(conn, table, first)? {
            continue;
        }
        for def in *defs {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {def}"))?;
        }
        match (*table, first) {
            // From this upgrade on, or every unopened channel lights up with old messages.
            ("server_config", "unread_from") => _ = conn.execute("UPDATE server_config SET unread_from = ?1", [iso_now()])?,
            ("users", "dm_key_seen_at") => {
                _ = conn.execute("UPDATE users SET dm_key_seen_at = ?1 WHERE dm_key_binding IS NOT NULL", [now_ms()])?
            }
            _ => {}
        }
    }
    conn.execute("UPDATE users SET created_at = last_seen WHERE created_at = '' OR created_at IS NULL", [])?;
    for sql in later {
        conn.execute_batch(sql)?;
    }
    if !had_fts {
        conn.execute_batch("INSERT INTO messages_fts(messages_fts) VALUES ('rebuild')")?;
    }
    if !had_attachments {
        conn.execute_batch(
            "INSERT OR IGNORE INTO message_attachments (file_id, conversation_id, message_id)
               SELECT j.value, m.conversation_id, m.message_id
               FROM messages m,
                 json_each(CASE WHEN json_valid(m.attachments) THEN m.attachments ELSE '[]' END) j
               WHERE j.type = 'text';",
        )?;
    }
    clear_hidden_conversations(conn)?;
    roles_to_multiple(conn)
}

fn read_meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM schema_meta WHERE key = ?1", [key], |r| r.get(0)).optional()
}

fn write_meta(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute("INSERT INTO schema_meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", [key, value])?;
    Ok(())
}

/// Anything hidden before per-device hiding is still filtered by old clients. Once, then stamped.
fn clear_hidden_conversations(conn: &Connection) -> rusqlite::Result<()> {
    if read_meta(conn, "hidden_conversations_cleared")?.is_some() {
        return Ok(());
    }
    conn.execute("UPDATE conversation_members SET hidden_at = NULL WHERE hidden_at IS NOT NULL", [])?;
    write_meta(conn, "hidden_conversations_cleared", "1")
}

/// SQLite can't widen a primary key in place, so this is the standard rebuild, as TS does it.
fn roles_to_multiple(conn: &Connection) -> rusqlite::Result<()> {
    let keyed: bool = conn.query_row("SELECT count(*) > 0 FROM pragma_table_info('roles') WHERE pk > 0 AND name = 'role'", [], |r| r.get(0))?;
    if keyed {
        return Ok(());
    }
    conn.execute_batch(
        "
      CREATE TABLE roles_multi (
        server_user_id TEXT NOT NULL,
        role TEXT NOT NULL DEFAULT 'member',
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        PRIMARY KEY (server_user_id, role)
      );
      INSERT INTO roles_multi (server_user_id, role, created_at, updated_at)
        SELECT server_user_id, role, created_at, updated_at FROM roles;
      DROP TABLE roles;
      ALTER TABLE roles_multi RENAME TO roles;
      CREATE INDEX IF NOT EXISTS idx_roles_role ON roles(role);
    ",
    )
}

