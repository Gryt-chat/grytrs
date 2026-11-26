//! The rows a join reads and writes: `server_config`, `users`, `roles`, `bans` and
//! `refresh_tokens`, as `server/src/db/sqlite/{servers,users,tokens}.ts` do it.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::time::iso;

pub const SERVER_CONFIG_ID: &str = "config";
pub const FALLBACK_ROLE_ID: &str = "member";

/// What a join needs from the row; the rest comes with the slices that use it.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerConfig {
    pub owner_gryt_user_id: Option<String>,
    pub token_version: i64,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub icon_url: Option<String>,
    pub lan_open: bool,
    pub join_policy: &'static str,
    pub default_role_account: String,
    pub default_role_local: String,
    pub is_configured: bool,
    pub discoverable: bool,
    pub link_history_enabled: bool,
    pub avatar_max_bytes: Option<i64>,
    pub upload_max_bytes: Option<i64>,
    pub video_profiles_enabled: bool,
    pub external_emojis_enabled: bool,
    pub plan_video_max: Option<String>,
    pub plan_mode: &'static str,
    pub allow_dms: bool,
    pub spam_filter_enabled: bool,
    pub spam_sensitivity: &'static str,
    pub profanity_mode: crate::profanity::ProfanityMode,
    pub censor_style: crate::profanity::CensorStyle,
}

/// `String(v || "").trim().toLowerCase()`, then `^[a-z0-9][a-z0-9_-]{0,31}$` or `member`.
pub fn normalize_role_id(role: Option<&str>) -> String {
    let r = crate::js::trim(role.unwrap_or("")).to_lowercase();
    let ok = r.len() <= 32
        && r.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && r.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if ok { r } else { FALLBACK_ROLE_ID.into() }
}

/// Anything unrecognised reads as `invite`, so a newer server's value fails shut.
pub fn normalize_join_policy(v: Option<&str>) -> &'static str {
    match v.unwrap_or("").to_lowercase().as_str() {
        "open" => "open",
        "request" => "request",
        _ => "invite",
    }
}

fn row_to_config(r: &Row) -> rusqlite::Result<ServerConfig> {
    let text = |k: &str| r.get::<_, Option<String>>(k);
    Ok(ServerConfig {
        owner_gryt_user_id: text("owner_gryt_user_id")?,
        token_version: r.get::<_, Option<i64>>("token_version")?.unwrap_or(0),
        display_name: text("display_name")?,
        description: text("description")?,
        icon_url: text("icon_url")?,
        lan_open: r.get::<_, Option<i64>>("lan_open")? == Some(1),
        join_policy: normalize_join_policy(text("join_policy")?.as_deref()),
        default_role_account: normalize_role_id(Some(text("default_role_account")?.as_deref().unwrap_or(FALLBACK_ROLE_ID))),
        default_role_local: normalize_role_id(Some(text("default_role_local")?.as_deref().unwrap_or(FALLBACK_ROLE_ID))),
        is_configured: r.get::<_, Option<i64>>("is_configured")? == Some(1),
        // `!== 0`, so NULL reads as on.
        discoverable: r.get::<_, Option<i64>>("discoverable")? != Some(0),
        link_history_enabled: r.get::<_, Option<i64>>("link_history")? != Some(0),
        avatar_max_bytes: r.get("avatar_max_bytes")?,
        upload_max_bytes: r.get("upload_max_bytes")?,
        video_profiles_enabled: r.get::<_, Option<i64>>("video_profiles")? != Some(0),
        external_emojis_enabled: r.get::<_, Option<i64>>("external_emojis")? == Some(1),
        plan_video_max: text("plan_video_max")?,
        allow_dms: r.get::<_, Option<i64>>("allow_dms")? != Some(0),
        spam_filter_enabled: r.get::<_, Option<i64>>("spam_filter")? != Some(0),
        profanity_mode: crate::profanity::ProfanityMode::from_setting(&text("profanity_mode")?.unwrap_or_default()),
        censor_style: crate::profanity::CensorStyle::from_setting(&text("profanity_censor_style")?.unwrap_or_default()),
        spam_sensitivity: match text("spam_sensitivity")?.as_deref() {
            Some("low") => "low",
            Some("high") => "high",
            _ => "normal",
        },
        plan_mode: match text("plan_mode")?.as_deref() {
            Some("read_only") => "read_only",
            Some("paused") => "paused",
            _ => "active",
        },
    })
}

pub fn server_config(db: &Connection) -> rusqlite::Result<Option<ServerConfig>> {
    db.query_row("SELECT * FROM server_config WHERE id = ?", [SERVER_CONFIG_ID], row_to_config).optional()
}

/// Startup makes this row, seeded from the environment. Without a seed this is for a
/// database emptied under a running server.
pub fn create_server_config_if_not_exists(db: &Connection, now_ms: i64) -> rusqlite::Result<ServerConfig> {
    seed_server_config(db, now_ms, None, None, true)
}

/// First run only; after that the config owns these.
pub fn seed_server_config(db: &Connection, now_ms: i64, display_name: Option<&str>, description: Option<&str>, discoverable: bool) -> rusqlite::Result<ServerConfig> {
    if let Some(c) = server_config(db)? {
        return Ok(c);
    }
    let now = iso(now_ms);
    db.execute(
        "INSERT OR IGNORE INTO server_config (id, owner_gryt_user_id, token_version, display_name, description, icon_url, avatar_max_bytes, upload_max_bytes, emoji_max_bytes, voice_max_bitrate_bps, profanity_mode, profanity_censor_style, lan_open, discoverable, is_configured, created_at, updated_at)
         VALUES (?, NULL, 0, ?, ?, NULL, ?, ?, ?, ?, 'censor', 'emoji', 0, ?, 0, ?, ?)",
        params![SERVER_CONFIG_ID, display_name, description, 8 * 1024 * 1024, 25 * 1024 * 1024, 2 * 1024 * 1024, 96_000, i64::from(discoverable), now, now],
    )?;
    Ok(server_config(db)?.expect("just inserted"))
}

/// The first person through takes the server. Returns whoever owns it now.
pub fn claim_server_owner(db: &Connection, gryt_user_id: &str, now_ms: i64) -> rusqlite::Result<Option<String>> {
    create_server_config_if_not_exists(db, now_ms)?;
    let changed = db.execute(
        "UPDATE server_config SET owner_gryt_user_id = ? WHERE id = ? AND owner_gryt_user_id IS NULL",
        params![gryt_user_id, SERVER_CONFIG_ID],
    )?;
    if changed > 0 {
        return Ok(Some(gryt_user_id.into()));
    }
    Ok(server_config(db)?.and_then(|c| c.owner_gryt_user_id))
}

#[derive(Debug, Clone, PartialEq)]
pub struct User {
    pub gryt_user_id: String,
    pub server_user_id: String,
    pub nickname: String,
    pub avatar_file_id: Option<String>,
    pub is_active: bool,
    pub token_version: i64,
    pub avatar_worn: Option<String>,
    pub card_style: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_line: Option<String>,
    pub is_server_muted: bool,
    pub is_server_deafened: bool,
    pub server_mute_expires_at: Option<String>,
    pub banner_file_id: Option<String>,
    pub created_at: String,
    pub last_seen: String,
    pub nickname_change_count: i64,
    pub nickname_changed_at: Option<String>,
    pub dm_key_binding: Option<String>,
    pub person_key_binding: Option<String>,
}

impl User {
    /// `effectiveModerationState`: an expired mute reads as unmuted. shortcut: compares ISO text, as bans do.
    pub fn moderation(&self, now_ms: i64) -> (bool, bool) {
        let expired = self.server_mute_expires_at.as_deref().is_some_and(|e| e <= iso(now_ms).as_str());
        (self.is_server_muted && !expired, self.is_server_deafened)
    }
}

fn row_to_user(r: &Row) -> rusqlite::Result<User> {
    // `(r.x as string) || null`: an empty string reads as absent.
    let text = |k: &str| r.get::<_, Option<String>>(k).map(|v| v.filter(|s| !s.is_empty()));
    Ok(User {
        gryt_user_id: r.get("gryt_user_id")?,
        server_user_id: r.get("server_user_id")?,
        nickname: r.get("nickname")?,
        avatar_file_id: text("avatar_file_id")?,
        is_active: r.get::<_, Option<i64>>("is_active")? == Some(1),
        token_version: r.get::<_, Option<i64>>("token_version")?.unwrap_or(0),
        avatar_worn: text("avatar_worn")?,
        card_style: text("card_style")?,
        bio: text("bio")?,
        pronouns: text("pronouns")?,
        status_line: text("status_line")?,
        is_server_muted: r.get::<_, Option<i64>>("is_server_muted")? == Some(1),
        is_server_deafened: r.get::<_, Option<i64>>("is_server_deafened")? == Some(1),
        server_mute_expires_at: text("server_mute_expires_at")?,
        banner_file_id: text("banner_file_id")?,
        created_at: r.get::<_, Option<String>>("created_at")?.unwrap_or_default(),
        last_seen: r.get::<_, Option<String>>("last_seen")?.unwrap_or_default(),
        nickname_change_count: r.get::<_, Option<i64>>("nickname_change_count")?.unwrap_or(0),
        nickname_changed_at: text("nickname_changed_at")?,
        dm_key_binding: text("dm_key_binding")?,
        person_key_binding: text("person_key_binding")?,
    })
}

/// `getAllRegisteredUsers`: rowid order, as TS reads it with no ORDER BY.
pub fn all_users(db: &Connection) -> rusqlite::Result<Vec<User>> {
    let mut stmt = db.prepare("SELECT * FROM users")?;
    stmt.query_map([], row_to_user)?.collect()
}

/// `listServerRoles`: oldest grant first, which breaks a rank tie.
pub fn all_member_roles(db: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = db.prepare("SELECT server_user_id, role FROM roles ORDER BY created_at ASC, role ASC")?;
    stmt.query_map([], |r| Ok((r.get(0)?, normalize_role_id(r.get::<_, Option<String>>(1)?.as_deref()))))?.collect()
}

pub fn user_by_gryt_id(db: &Connection, gryt_user_id: &str) -> rusqlite::Result<Option<User>> {
    db.query_row("SELECT * FROM users WHERE gryt_user_id = ?", [gryt_user_id], row_to_user).optional()
}

pub fn user_by_server_id(db: &Connection, server_user_id: &str) -> rusqlite::Result<Option<User>> {
    db.query_row("SELECT * FROM users WHERE server_user_id = ?", [server_user_id], row_to_user).optional()
}

/// `randomUUID()`: version 4, variant 1.
pub fn random_uuid() -> String {
    let mut b = [0u8; 16];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

pub fn registered_user_count(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("SELECT COUNT(*) FROM users WHERE is_active = 1", [], |r| r.get(0))
}

/// The stored nickname wins on a rejoin: a client with none sends "Unknown".
pub fn upsert_user(db: &Connection, gryt_user_id: &str, nickname: &str, invite_code: Option<&str>, now_ms: i64) -> rusqlite::Result<User> {
    let now = iso(now_ms);
    if let Some(existing) = user_by_gryt_id(db, gryt_user_id)? {
        db.execute(
            "UPDATE users SET avatar_file_id = ?, last_seen = ?, is_active = 1 WHERE gryt_user_id = ?",
            params![existing.avatar_file_id, now, gryt_user_id],
        )?;
        return Ok(User { is_active: true, ..existing });
    }
    let server_user_id = format!("user_{}", random_uuid());
    db.execute(
        "INSERT INTO users (gryt_user_id, server_user_id, nickname, avatar_file_id, joined_with_invite_code, is_active, created_at, last_seen) VALUES (?, ?, ?, ?, ?, 1, ?, ?)",
        params![gryt_user_id, server_user_id, nickname, None::<String>, invite_code, now, now],
    )?;
    Ok(User {
        gryt_user_id: gryt_user_id.into(),
        server_user_id,
        nickname: nickname.into(),
        avatar_file_id: None,
        is_active: true,
        token_version: 0,
        avatar_worn: None,
        card_style: None,
        bio: None,
        pronouns: None,
        status_line: None,
        is_server_muted: false,
        is_server_deafened: false,
        server_mute_expires_at: None,
        banner_file_id: None,
        created_at: now.clone(),
        last_seen: now,
        nickname_change_count: 0,
        nickname_changed_at: None,
        dm_key_binding: None,
        person_key_binding: None,
    })
}

pub fn set_user_account_key(db: &Connection, server_user_id: &str, account_key: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE users SET account_key = ? WHERE server_user_id = ?", params![account_key, server_user_id]).map(drop)
}

/// A predicate rather than a sweeper, so a ban never outlives its expiry.
pub fn is_banned(db: &Connection, gryt_user_id: &str, now_ms: i64) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT 1 FROM bans WHERE gryt_user_id = ? AND (expires_at IS NULL OR expires_at > ?)",
        params![gryt_user_id, iso(now_ms)],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

/// Oldest first, which isn't display order. That's by rank.
pub fn member_roles(db: &Connection, server_user_id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = db.prepare("SELECT role FROM roles WHERE server_user_id = ? ORDER BY created_at ASC, role ASC")?;
    stmt.query_map([server_user_id], |r| r.get::<_, Option<String>>(0))?
        .map(|r| r.map(|role| normalize_role_id(role.as_deref())))
        .collect()
}

/// Replaces the set in one transaction, so a permission check never sees it empty.
pub fn set_member_roles(db: &Connection, server_user_id: &str, roles: &[&str], now_ms: i64) -> rusqlite::Result<()> {
    let now = iso(now_ms);
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM roles WHERE server_user_id = ?", [server_user_id])?;
    let mut seen = Vec::new();
    for role in roles.iter().filter(|r| !r.is_empty()) {
        if !seen.contains(role) {
            seen.push(role);
            tx.execute("INSERT INTO roles (server_user_id, role, created_at, updated_at) VALUES (?, ?, ?, ?)", params![server_user_id, role, now, now])?;
        }
    }
    tx.commit()
}

pub fn add_member_role(db: &Connection, server_user_id: &str, role: &str, now_ms: i64) -> rusqlite::Result<()> {
    let now = iso(now_ms);
    db.execute(
        "INSERT INTO roles (server_user_id, role, created_at, updated_at) VALUES (?, ?, ?, ?) ON CONFLICT(server_user_id, role) DO NOTHING",
        params![server_user_id, role, now, now],
    )
    .map(drop)
}

#[derive(Debug, Clone, PartialEq)]
pub struct RefreshToken {
    pub token_id: String,
    pub gryt_user_id: String,
    pub server_user_id: String,
    pub expires_at: String,
    pub revoked: bool,
}

pub fn create_refresh_token(db: &Connection, gryt_user_id: &str, server_user_id: &str, ttl_days: i64, now_ms: i64) -> rusqlite::Result<String> {
    let id = random_uuid();
    db.execute(
        "INSERT INTO refresh_tokens (token_id, gryt_user_id, server_user_id, created_at, expires_at, revoked) VALUES (?, ?, ?, ?, ?, 0)",
        params![id, gryt_user_id, server_user_id, iso(now_ms), iso(now_ms + ttl_days * 86_400_000)],
    )?;
    Ok(id)
}

pub fn refresh_token(db: &Connection, token_id: &str) -> rusqlite::Result<Option<RefreshToken>> {
    db.query_row("SELECT * FROM refresh_tokens WHERE token_id = ?", [token_id], |r| {
        Ok(RefreshToken {
            token_id: r.get("token_id")?,
            gryt_user_id: r.get("gryt_user_id")?,
            server_user_id: r.get("server_user_id")?,
            expires_at: r.get("expires_at")?,
            revoked: r.get::<_, i64>("revoked")? == 1,
        })
    })
    .optional()
}

/// `checkSessionAllowed`: not banned, and still an active member. The error is the
/// code and message the client is sent.
pub fn check_session(db: &Connection, gryt_user_id: &str, server_user_id: &str, now_ms: i64) -> rusqlite::Result<Result<User, (&'static str, &'static str)>> {
    if is_banned(db, gryt_user_id, now_ms)? {
        return Ok(Err(("banned", "You are banned from this server.")));
    }
    Ok(match user_by_server_id(db, server_user_id)? {
        Some(u) if u.is_active => Ok(u),
        _ => Err(("membership_required", "You are no longer a member of this server. Please rejoin.")),
    })
}
