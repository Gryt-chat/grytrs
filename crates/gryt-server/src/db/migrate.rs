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
    roles_to_multiple(conn)?;
    seed_built_in_roles(conn)?;
    backfill_role_permissions(conn)?;
    rank_gates_to_scopes(conn)?;
    reissue_access_tokens(conn)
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

/// INSERT OR IGNORE, never a replace: an operator may have edited these, and a deleted one comes back.
fn seed_built_in_roles(conn: &Connection) -> rusqlite::Result<()> {
    for line in super::SEED.lines().filter(|l| l.starts_with("INSERT INTO role_definitions ")) {
        conn.execute_batch(&line.replacen("INSERT INTO", "INSERT OR IGNORE INTO", 1))?;
    }
    conn.execute("UPDATE role_definitions SET is_system = 1 WHERE role_id IN ('owner', 'admin', 'mod', 'member', 'guest')", [])?;
    Ok(())
}

const PERMISSION_SCHEMA_VERSION: f64 = 11.0;

/// `PERMISSION_BACKFILLS`: the version a permission arrived in, and the one it was carved out of.
const PERMISSION_BACKFILLS: &[(f64, &str, Option<&str>)] = &[
    (2.0, "read_messages", None),
    (2.0, "view_members", None),
    (2.0, "report_messages", None),
    (2.0, "use_link_previews", None),
    (2.0, "edit_own_messages", Some("send_messages")),
    (2.0, "delete_own_messages", Some("send_messages")),
    (2.0, "deafen_members", Some("mute_members")),
    (2.0, "disconnect_members", Some("mute_members")),
    (2.0, "view_bans", Some("ban_members")),
    (2.0, "view_reports", Some("manage_reports")),
    (2.0, "manage_sidebar", Some("manage_channels")),
    (2.0, "replace_identity", Some("manage_server")),
    (2.0, "view_server_status", Some("view_audit_log")),
    (3.0, "manage_bots", Some("manage_server")),
    (4.0, "send_direct_messages", Some("send_messages")),
    (5.0, "start_calls", Some("send_direct_messages")),
    (6.0, "upload_avatar_image", Some("change_avatar")),
    (7.0, "set_activity", Some("change_nickname")),
    (8.0, "create_groups", Some("send_direct_messages")),
    (9.0, "mention_everyone", Some("manage_channels")),
    (10.0, "upload_banner_image", Some("upload_avatar_image")),
    (11.0, "view_diagnostics", Some("manage_server")),
];

/// `backfillFor`. A NaN version compares false both ways, so it gets every entry, as in TS.
fn backfill_for(held: &mut Vec<String>, from: f64) -> bool {
    let before = held.len();
    for &(version, permission, granted_with) in PERMISSION_BACKFILLS {
        if version <= from || version > PERMISSION_SCHEMA_VERSION || held.iter().any(|h| h == permission) {
            continue;
        }
        if granted_with.is_some_and(|g| !held.iter().any(|h| h == g)) {
            continue;
        }
        held.push(permission.to_string());
    }
    held.len() > before
}

/// Grants only: a build that adds a permission changes no stored role otherwise.
fn backfill_role_permissions(conn: &Connection) -> rusqlite::Result<()> {
    let key = "permission_schema_version";
    let stamped = read_meta(conn, key)?.map_or(0.0, |v| crate::js::number(&v));
    if stamped >= PERMISSION_SCHEMA_VERSION {
        return Ok(());
    }
    let mut stmt = conn.prepare("SELECT role_id, permissions FROM role_definitions")?;
    let rows: Vec<(String, Option<String>)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let now = iso_now();
    for (role_id, permissions) in rows {
        // Unparseable reads as none, so the role gets the ungated set.
        let mut held: Vec<String> = match serde_json::from_str(permissions.as_deref().unwrap_or("null")) {
            Ok(serde_json::Value::Array(a)) => a.into_iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            _ => Vec::new(),
        };
        if backfill_for(&mut held, stamped) {
            let json = serde_json::to_string(&held).unwrap_or_default();
            conn.execute("UPDATE role_definitions SET permissions = ?1, updated_at = ?2 WHERE role_id = ?3", [&json, &now, &role_id])?;
        }
    }
    write_meta(conn, key, "11")
}

/// A gate at 60 becomes a private scope denying every role below it. The rank columns stay.
fn rank_gates_to_scopes(conn: &Connection) -> rusqlite::Result<()> {
    let key = "channel_rank_gates_migrated";
    if read_meta(conn, key)?.is_some() {
        return Ok(());
    }
    let mut stmt = conn.prepare(
        "SELECT channel_id, post_min_rank, view_min_rank, permission_scope_id FROM channels
         WHERE post_min_rank IS NOT NULL OR view_min_rank IS NOT NULL",
    )?;
    let channels: Vec<(String, Option<f64>, Option<f64>, Option<String>)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare("SELECT role_id, rank FROM role_definitions")?;
    let roles: Vec<(String, f64)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let now = iso_now();
    for (channel_id, post, view, scope) in channels {
        if scope.is_some_and(|s| !s.is_empty()) {
            continue;
        }
        let mut rules = Vec::new();
        for (role_id, rank) in &roles {
            if view.is_some_and(|v| *rank < v) {
                rules.push((role_id, "read_messages"));
            }
            if post.is_some_and(|p| *rank < p) {
                rules.push((role_id, "send_messages"));
            }
        }
        if rules.is_empty() {
            continue;
        }
        let scope_id = crate::js::slice(&format!("scope_migrated_{channel_id}"), 64).to_string();
        conn.execute(
            "INSERT OR REPLACE INTO channel_permission_scopes (scope_id, name, is_template, is_system, created_at, updated_at)
             VALUES (?1, NULL, 0, 0, ?2, ?2)",
            [&scope_id, &now],
        )?;
        for (role_id, permission) in rules {
            conn.execute(
                "INSERT OR REPLACE INTO channel_permission_rules (scope_id, role_id, permission, effect, created_at)
                 VALUES (?1, ?2, ?3, 'deny', ?4)",
                [scope_id.as_str(), role_id, permission, &now],
            )?;
        }
        conn.execute("UPDATE channels SET permission_scope_id = ?1, updated_at = ?2 WHERE channel_id = ?3", [&scope_id, &now, &channel_id])?;
    }
    write_meta(conn, key, &now)
}

/// Access tokens leaked before GRYT-1239 and can't be recalled, so an upgrade with members retires them once.
fn reissue_access_tokens(conn: &Connection) -> rusqlite::Result<()> {
    let key = "access_token_reissue_gryt1239";
    if read_meta(conn, key)?.is_some() {
        return Ok(());
    }
    let members: i64 = conn.query_row("SELECT count(*) FROM users", [], |r| r.get(0))?;
    if members > 0 {
        conn.execute("UPDATE server_config SET token_version = token_version + 1", [])?;
    }
    write_meta(conn, key, &iso_now())
}
