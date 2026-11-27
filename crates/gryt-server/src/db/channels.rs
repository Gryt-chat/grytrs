//! Channels, sidebar rows and permission scopes, read the way
//! `db/sqlite/{channels,channelScopes}.ts` read them.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Row};
use serde_json::{Value, json};

use crate::js;
use crate::permissions::CHANNEL_PERMISSIONS;

#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    pub channel_id: String,
    pub name: String,
    pub kind: &'static str,
    pub position: i64,
    pub description: Option<String>,
    pub require_push_to_talk: bool,
    pub disable_rnnoise: bool,
    pub max_bitrate: Option<i64>,
    pub esports_mode: bool,
    pub text_in_voice: bool,
    pub layout: &'static str,
    pub automated: bool,
    pub default_notification: Option<&'static str>,
    pub forum_tags: Vec<Value>,
    pub poster: Option<Value>,
    pub color: Option<String>,
    pub permission_scope_id: Option<String>,
    pub follows_folder: bool,
}

impl Channel {
    /// `channelNotificationLevel`: what a member who set nothing gets.
    pub fn notification_level(&self) -> &'static str {
        self.default_notification.unwrap_or(if self.automated { "none" } else { "all" })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarItem {
    pub item_id: String,
    pub kind: &'static str,
    pub position: i64,
    pub channel_id: Option<String>,
    pub spacer_height: Option<i64>,
    pub label: Option<String>,
    pub parent_item_id: Option<String>,
    pub permission_scope_id: Option<String>,
}

fn lower(r: &Row, k: &str) -> rusqlite::Result<String> {
    Ok(r.get::<_, Option<String>>(k)?.unwrap_or_default().to_lowercase())
}

/// `intToBool`: exactly 1.
fn flag(r: &Row, k: &str) -> rusqlite::Result<bool> {
    Ok(r.get::<_, Option<i64>>(k)? == Some(1))
}

/// `parseForumTags`: at most 40, each with an id and a name.
pub fn forum_tags(raw: Option<&str>) -> Vec<Value> {
    let Some(Value::Array(a)) = raw.filter(|s| !s.is_empty()).and_then(|s| serde_json::from_str(s).ok()) else { return Vec::new() };
    let cut = |v: Option<&Value>, n| v.map(|v| js::slice(&js::string(v), n).to_string()).unwrap_or_default();
    let field = |v: Option<&Value>, n| match v {
        None | Some(Value::Null) => Value::Null,
        v => cut(v, n).into(),
    };
    a.iter()
        .filter_map(Value::as_object)
        .map(|t| {
            let or_empty = |k: &str| t.get(k).filter(|v| !v.is_null());
            json!({ "id": cut(or_empty("id"), 64), "name": cut(or_empty("name"), 40), "emoji": field(t.get("emoji"), 16), "color": field(t.get("color"), 16) })
        })
        .filter(|t| t["id"] != "" && t["name"] != "")
        .take(40)
        .collect()
}

fn row_to_channel(r: &Row) -> rusqlite::Result<Channel> {
    let notification = match r.get::<_, Option<String>>("default_notification")?.as_deref() {
        Some("all") => Some("all"),
        Some("mentions") => Some("mentions"),
        Some("none") => Some("none"),
        _ => None,
    };
    Ok(Channel {
        channel_id: r.get("channel_id")?,
        name: r.get("name")?,
        kind: if lower(r, "type")? == "voice" { "voice" } else { "text" },
        position: r.get::<_, Option<i64>>("position")?.unwrap_or(0),
        description: r.get("description")?,
        require_push_to_talk: flag(r, "require_push_to_talk")?,
        disable_rnnoise: flag(r, "disable_rnnoise")?,
        // A fractional bitrate is stored REAL, as TS binds it.
        max_bitrate: r.get::<_, Option<f64>>("max_bitrate")?.map(|b| b as i64),
        esports_mode: flag(r, "esports_mode")?,
        text_in_voice: flag(r, "text_in_voice")?,
        layout: if lower(r, "layout")? == "forum" { "forum" } else { "chat" },
        automated: flag(r, "automated")?,
        default_notification: notification,
        forum_tags: forum_tags(r.get::<_, Option<String>>("forum_tags")?.as_deref()),
        poster: crate::card::stored_poster(r.get::<_, Option<String>>("poster")?.as_deref()),
        color: crate::card::hex(r.get::<_, Option<String>>("color")?.map(Value::from).as_ref()),
        permission_scope_id: r.get("permission_scope_id")?,
        follows_folder: flag(r, "follows_folder")?,
    })
}

fn row_to_sidebar_item(r: &Row) -> rusqlite::Result<SidebarItem> {
    Ok(SidebarItem {
        item_id: r.get("item_id")?,
        kind: match lower(r, "kind")?.as_str() {
            "separator" => "separator",
            "spacer" => "spacer",
            "folder" => "folder",
            _ => "channel",
        },
        position: r.get::<_, Option<i64>>("position")?.unwrap_or(0),
        channel_id: r.get("channel_id")?,
        spacer_height: r.get("spacer_height")?,
        label: r.get("label")?,
        parent_item_id: r.get("parent_item_id")?,
        permission_scope_id: r.get("permission_scope_id")?,
    })
}

pub fn list_channels(db: &Connection) -> rusqlite::Result<Vec<Channel>> {
    let mut stmt = db.prepare("SELECT * FROM channels ORDER BY position ASC, name ASC")?;
    stmt.query_map([], row_to_channel)?.collect()
}

pub fn list_sidebar_items(db: &Connection) -> rusqlite::Result<Vec<SidebarItem>> {
    let mut stmt = db.prepare("SELECT * FROM sidebar_items ORDER BY position ASC, item_id ASC")?;
    stmt.query_map([], row_to_sidebar_item)?.collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedScope {
    /// None is every role's server-wide answer.
    pub scope_id: Option<String>,
    pub folder_id: Option<String>,
    pub follows_folder: bool,
}

/// `resolveChannelScopes`: the folder's scope while a channel follows one, else its own.
/// In channel order, as TS iterates its Map. `Some("")` is kept, and reads as no scope.
pub fn resolve_scopes(channels: &[Channel], items: &[SidebarItem]) -> Vec<(String, ResolvedScope)> {
    let folder_scopes: HashMap<&str, Option<&str>> =
        items.iter().filter(|i| i.kind == "folder").map(|i| (i.item_id.as_str(), i.permission_scope_id.as_deref())).collect();
    let mut folder_of: HashMap<&str, Option<&str>> = HashMap::new();
    for it in items {
        let Some(ch) = it.channel_id.as_deref().filter(|c| it.kind == "channel" && !c.is_empty()) else { continue };
        folder_of.entry(ch).or_insert_with(|| it.parent_item_id.as_deref().filter(|p| !p.is_empty() && folder_scopes.contains_key(p)));
    }
    let mut out = Vec::new();
    for c in channels {
        let folder_id = folder_of.get(c.channel_id.as_str()).copied().flatten();
        let own = c.permission_scope_id.as_deref().filter(|s| !s.is_empty());
        let follows_folder = folder_id.is_some() && own.is_none() && c.follows_folder;
        let scope_id = if follows_folder { folder_scopes[folder_id.unwrap()] } else { c.permission_scope_id.as_deref() };
        out.push((c.channel_id.clone(), ResolvedScope { scope_id: scope_id.map(String::from), folder_id: folder_id.map(String::from), follows_folder }));
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub role_id: String,
    pub permission: String,
    pub allow: bool,
}

/// `listAllPermissionRules`, by scope, dropping rules for anything not channel-scoped.
pub fn all_permission_rules(db: &Connection) -> rusqlite::Result<HashMap<String, Vec<Rule>>> {
    let mut stmt = db.prepare("SELECT scope_id, role_id, permission, effect FROM channel_permission_rules")?;
    let mut by_scope: HashMap<String, Vec<Rule>> = HashMap::new();
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, Rule { role_id: r.get(1)?, permission: r.get(2)?, allow: r.get::<_, Option<String>>(3)?.as_deref() == Some("allow") }))
    })?;
    for row in rows {
        let (scope, rule) = row?;
        if CHANNEL_PERMISSIONS.contains(&rule.permission.as_str()) {
            by_scope.entry(scope).or_default().push(rule);
        }
    }
    Ok(by_scope)
}

const DEFAULTS_SEEDED: &str = "default_channels_seeded";

fn mark_seeded(db: &Connection) -> rusqlite::Result<()> {
    db.execute("INSERT OR IGNORE INTO schema_meta (key, value) VALUES (?, '1')", [DEFAULTS_SEEDED]).map(drop)
}

/// `upsertServerChannel` with only what seeding sets; the rest go to their defaults.
fn upsert_seed_channel(db: &Connection, id: &str, name: &str, voice: bool, position: f64, description: Option<&str>, now: &str) -> rusqlite::Result<()> {
    let id = js::slice(js::trim(id), 64);
    let name = js::slice(js::trim(name), 80);
    let kind = if voice { "voice" } else { "text" };
    let position = position.floor().clamp(0.0, 10_000.0) as i64;
    let description = description.map(|d| js::slice(js::trim(d), 200));
    db.execute(
        "INSERT INTO channels (channel_id, name, type, position, description, require_push_to_talk, disable_rnnoise, max_bitrate, esports_mode, text_in_voice, layout, automated, forum_tags, default_notification, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, NULL, 0, 0, 'chat', 0, NULL, NULL, ?6, ?6)
         ON CONFLICT(channel_id) DO UPDATE SET name=?2, type=?3, position=?4, description=?5, require_push_to_talk=0, disable_rnnoise=0, max_bitrate=NULL, esports_mode=0, text_in_voice=0, layout='chat', automated=0, forum_tags=NULL, default_notification=NULL, updated_at=?6",
        rusqlite::params![id, name, kind, position, description, now],
    )
    .map(drop)
}

/// `ensureDefaultChannels`: once per server, so deleting every channel sticks.
pub fn ensure_default_channels(db: &Connection, cfg: &crate::Config, now_ms: i64) -> rusqlite::Result<bool> {
    if !list_channels(db)?.is_empty() {
        mark_seeded(db)?;
        return Ok(false);
    }
    if db.query_row("SELECT 1 FROM schema_meta WHERE key = ?", [DEFAULTS_SEEDED], |_| Ok(())).optional()?.is_some() {
        return Ok(false);
    }
    mark_seeded(db)?;
    let now = crate::time::iso(now_ms);
    let or = |v: &Option<String>, d: &'static str, n| Some(js::slice(js::trim(v.as_deref().unwrap_or(d)), n).to_string()).filter(|s| !s.is_empty()).unwrap_or(d.into());
    upsert_seed_channel(db, "general", "General", false, 10.0, Some("General text chat"), &now)?;
    upsert_seed_channel(db, "random", "Random", false, 20.0, Some("Random discussions and off-topic chat"), &now)?;
    let (voice_id, voice_name) = (or(&cfg.voice_channel_id, "voice", 64), or(&cfg.voice_channel_name, "Voice Chat", 80));
    upsert_seed_channel(db, &voice_id, &voice_name, true, 30.0, Some("Voice communication channel"), &now)?;
    // TS ignores anything here that throws, a bad row or a failed write alike.
    if let Some(Value::Array(extra)) = cfg.additional_channels.as_deref().and_then(|s| serde_json::from_str(s).ok()) {
        let mut pos = 40.0;
        for ch in extra.iter().filter(|c| js::truthy(Some(c))) {
            let field = |k: &str| ch.get(k).filter(|v| js::truthy(Some(v)));
            let id = js::trim(&field("id").or(field("channel_id")).map(js::string).unwrap_or_default()).to_string();
            let name = js::trim(&field("name").map(js::string).unwrap_or_default()).to_string();
            let voice = field("type").map(js::string).unwrap_or("text".into()).to_lowercase() == "voice";
            if id.is_empty() || name.is_empty() {
                continue;
            }
            let position = ch.get("position").and_then(Value::as_f64).unwrap_or(pos);
            let description = ch.get("description").filter(|v| !v.is_null()).map(js::string);
            if upsert_seed_channel(db, &id, &name, voice, position, description.as_deref(), &now).is_err() {
                break;
            }
            pos += 10.0;
        }
    }
    Ok(true)
}

/// `ensureDefaultSidebarItems`: true when it seeded something, so permission answers moved.
pub fn ensure_default_sidebar_items(db: &Connection, cfg: &crate::Config, now_ms: i64) -> rusqlite::Result<bool> {
    if !list_sidebar_items(db)?.is_empty() {
        mark_seeded(db)?;
        return Ok(false);
    }
    ensure_default_channels(db, cfg, now_ms)?;
    let chans = list_channels(db)?;
    let now = crate::time::iso(now_ms);
    for (i, ch) in chans.iter().enumerate() {
        let item_id = js::slice(js::trim(&format!("sb_ch_{}", js::slice(&ch.channel_id, 54))), 64).to_string();
        db.execute(
            "INSERT INTO sidebar_items (item_id, kind, position, channel_id, spacer_height, label, parent_item_id, created_at, updated_at) VALUES (?1, 'channel', ?2, ?3, NULL, NULL, NULL, ?4, ?4)
             ON CONFLICT(item_id) DO UPDATE SET kind='channel', position=?2, channel_id=?3, spacer_height=NULL, label=NULL, parent_item_id=NULL, updated_at=?4",
            rusqlite::params![item_id, (i as i64 + 1) * 10, js::slice(js::trim(&ch.channel_id), 64), now],
        )?;
    }
    Ok(!chans.is_empty())
}


/// What `upsertServerChannel` takes, before it normalises it.
pub struct ChannelWrite<'a> {
    pub channel_id: &'a str,
    pub name: &'a str,
    pub voice: bool,
    pub position: Option<f64>,
    pub description: Option<String>,
    pub push_to_talk: bool,
    pub disable_rnnoise: bool,
    pub max_bitrate: Option<f64>,
    pub esports_mode: bool,
    pub text_in_voice: bool,
    pub forum: bool,
    pub automated: bool,
    pub forum_tags: Option<&'a [Value]>,
    pub notification: Option<&'a str>,
}

/// `upsertServerChannel`: every column but the scope, which only the scope handlers write.
pub fn upsert_channel(db: &Connection, c: &ChannelWrite, now: &str) -> rusqlite::Result<()> {
    use rusqlite::types::Value as Sql;
    let id = js::slice(js::trim(c.channel_id), 64);
    let name = js::slice(js::trim(c.name), 80);
    let position = c.position.map_or(0, |p| p.floor().clamp(0.0, 10_000.0) as i64);
    let description = c.description.as_deref().map(|d| js::slice(js::trim(d), 200).to_string());
    // A JS number binds as INTEGER when whole and REAL otherwise.
    let max_bitrate = c.max_bitrate.map(|b| b.clamp(0.0, 510_000.0)).map_or(Sql::Null, |b| if b.fract() == 0.0 { Sql::Integer(b as i64) } else { Sql::Real(b) });
    let (layout, automated) = if c.voice { ("chat", false) } else { (if c.forum { "forum" } else { "chat" }, c.automated) };
    let tags = c.forum_tags.map(|t| Value::from(forum_tags(Some(&Value::from(t.to_vec()).to_string()))).to_string());
    let notification = c.notification.filter(|n| ["all", "mentions", "none"].contains(n));
    let b = |v: bool| i64::from(v);
    db.execute(
        "INSERT INTO channels (channel_id, name, type, position, description, require_push_to_talk, disable_rnnoise, max_bitrate, esports_mode, text_in_voice, layout, automated, forum_tags, default_notification, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)
         ON CONFLICT(channel_id) DO UPDATE SET name=?2, type=?3, position=?4, description=?5, require_push_to_talk=?6, disable_rnnoise=?7, max_bitrate=?8, esports_mode=?9, text_in_voice=?10, layout=?11, automated=?12, forum_tags=?13, default_notification=?14, updated_at=?15",
        rusqlite::params![id, name, if c.voice { "voice" } else { "text" }, position, description, b(c.push_to_talk), b(c.disable_rnnoise), max_bitrate, b(c.esports_mode), b(c.text_in_voice), layout, b(automated), tags, notification, now],
    )
    .map(drop)
}

/// `setChannelLook`: false when there's no such channel.
pub fn set_look(db: &Connection, channel_id: &str, poster: Option<&Value>, color: Option<&str>, now: &str) -> rusqlite::Result<bool> {
    db.execute("UPDATE channels SET poster = ?, color = ?, updated_at = ? WHERE channel_id = ?", rusqlite::params![poster.map(Value::to_string), color, now, channel_id])
        .map(|n| n > 0)
}

/// `deleteServerChannel`: its messages, threads, read markers and webhooks go with it.
pub fn delete_channel(db: &Connection, channel_id: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    for table in ["messages", "threads", "read_markers"] {
        tx.execute(&format!("DELETE FROM {table} WHERE conversation_id = ?"), [channel_id])?;
    }
    tx.execute("DELETE FROM webhooks WHERE channel_id = ?", [channel_id])?;
    tx.execute("DELETE FROM channels WHERE channel_id = ?", [channel_id])?;
    tx.commit()
}

/// Every channel's resolved scope as it reads right now.
pub fn scopes_now(db: &Connection) -> rusqlite::Result<HashMap<String, ResolvedScope>> {
    Ok(resolve_scopes(&list_channels(db)?, &list_sidebar_items(db)?).into_iter().collect())
}

/// `keepScopesOfChannelsLeavingFolders`: leaving a folder never opens a channel. A folder's
/// private scope is copied, since it dies with the folder.
fn keep_scopes(db: &Connection, before: &HashMap<String, ResolvedScope>, now: &str) -> rusqlite::Result<()> {
    let after = scopes_now(db)?;
    for (channel, was) in before {
        let Some(scope) = was.scope_id.as_deref().filter(|s| was.follows_folder && !s.is_empty()) else { continue };
        if after.get(channel).is_none_or(|is| is.folder_id.is_some()) {
            continue;
        }
        let Some(template) = db.query_row("SELECT is_template FROM channel_permission_scopes WHERE scope_id = ?", [scope], |r| r.get::<_, Option<i64>>(0)).optional()? else { continue };
        let mut own = scope.to_string();
        if template != Some(1) {
            own = format!("scope_{}", &crate::db::members::random_uuid()[..12]);
            db.execute("INSERT INTO channel_permission_scopes (scope_id, name, is_template, is_system, created_at, updated_at) VALUES (?1, NULL, 0, 0, ?2, ?2)", rusqlite::params![own, now])?;
            db.execute(
                "INSERT INTO channel_permission_rules (scope_id, role_id, permission, effect, created_at) SELECT ?1, role_id, permission, effect, ?2 FROM channel_permission_rules WHERE scope_id = ?3",
                rusqlite::params![own, now, scope],
            )?;
        }
        db.execute("UPDATE channels SET permission_scope_id = ?, follows_folder = 0, updated_at = ? WHERE channel_id = ?", rusqlite::params![own, now, channel])?;
    }
    Ok(())
}

/// `writeKeepingFolderScopes`: the write and the scopes it hands out commit together.
fn keeping_folder_scopes(db: &Connection, now: &str, write: impl FnOnce() -> rusqlite::Result<()>) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let before = scopes_now(db)?;
    write()?;
    keep_scopes(db, &before, now)?;
    tx.commit()
}

/// What `upsertServerSidebarItem` takes.
pub struct ItemWrite<'a> {
    pub item_id: &'a str,
    pub kind: &'a str,
    pub position: Option<f64>,
    pub channel_id: Option<String>,
    pub spacer_height: Option<f64>,
    pub label: Option<String>,
    pub parent_item_id: Option<String>,
}

/// `upsertServerSidebarItem`: one row per channel, the one written winning, and only into a folder.
pub fn upsert_sidebar_item(db: &Connection, it: &ItemWrite, now: &str) -> rusqlite::Result<()> {
    let id = js::slice(js::trim(it.item_id), 64).to_string();
    if id.is_empty() {
        return Err(rusqlite::Error::InvalidParameterName("itemId is required".into()));
    }
    let kind = match it.kind.to_lowercase().as_str() {
        "separator" => "separator",
        "spacer" => "spacer",
        "folder" => "folder",
        _ => "channel",
    };
    let position = it.position.map_or(0, |p| p.floor().clamp(0.0, 100_000.0) as i64);
    let channel_id = it.channel_id.as_deref().filter(|_| kind == "channel").map(|c| js::slice(js::trim(c), 64).to_string());
    let spacer = (kind == "spacer").then(|| it.spacer_height.map_or(16, |h| h.floor().clamp(0.0, 500.0) as i64));
    let label = it.label.as_deref().filter(|_| kind == "separator" || kind == "folder").map(|l| js::slice(js::trim(l), 80).to_string());
    let parent = it.parent_item_id.as_deref().filter(|_| kind == "channel").map(|p| js::slice(js::trim(p), 64).to_string()).filter(|p| !p.is_empty() && *p != id);
    let parent = match parent {
        Some(p) => db.query_row("SELECT kind FROM sidebar_items WHERE item_id = ?", [&p], |r| r.get::<_, Option<String>>(0)).optional()?.flatten().filter(|k| k.to_lowercase() == "folder").map(|_| p),
        None => None,
    };
    // Wrapped every time: a write that moves no channel out of a folder keeps nothing.
    keeping_folder_scopes(db, now, || {
        db.execute(
            "INSERT INTO sidebar_items (item_id, kind, position, channel_id, spacer_height, label, parent_item_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(item_id) DO UPDATE SET kind=?2, position=?3, channel_id=?4, spacer_height=?5, label=?6, parent_item_id=?7, updated_at=?8",
            rusqlite::params![id, kind, position, channel_id, spacer, label, parent, now],
        )?;
        if let Some(ch) = channel_id.as_deref().filter(|c| !c.is_empty()) {
            db.execute("DELETE FROM sidebar_items WHERE kind = 'channel' AND channel_id = ? AND item_id <> ?", [ch, &id])?;
        }
        Ok(())
    })
}

/// `addChannelRowIfMissing`: a new channel's first row, at the end.
pub fn add_channel_row(db: &Connection, channel_id: &str, parent: Option<String>, now: &str) -> rusqlite::Result<()> {
    if db.query_row("SELECT 1 FROM sidebar_items WHERE kind = 'channel' AND channel_id = ?", [channel_id], |_| Ok(())).optional()?.is_some() {
        return Ok(());
    }
    let end: f64 = db.query_row("SELECT COALESCE(MAX(position), 0) + 10 AS end FROM sidebar_items", [], |r| r.get(0))?;
    let item = format!("sb_ch_{}", js::slice(channel_id, 54));
    upsert_sidebar_item(db, &ItemWrite { item_id: &item, kind: "channel", position: Some(end), channel_id: Some(channel_id.into()), spacer_height: None, label: None, parent_item_id: parent }, now)
}

/// `deleteServerSidebarItem`: a folder's channels stay, out of it, and an unused private scope goes after.
pub fn delete_sidebar_item(db: &Connection, item_id: &str, now: &str) -> rusqlite::Result<()> {
    let id = js::slice(js::trim(item_id), 64);
    if id.is_empty() {
        return Ok(());
    }
    let folder_scope: Option<String> = db
        .query_row("SELECT permission_scope_id FROM sidebar_items WHERE item_id = ? AND kind = 'folder'", [id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten();
    keeping_folder_scopes(db, now, || {
        db.execute("UPDATE sidebar_items SET parent_item_id = NULL WHERE parent_item_id = ?", [id])?;
        db.execute("DELETE FROM sidebar_items WHERE item_id = ?", [id]).map(drop)
    })?;
    if let Some(scope) = folder_scope.filter(|s| !s.is_empty()) {
        drop_scope_if_unused(db, &scope)?;
    }
    Ok(())
}

/// `dropPermissionScopeIfUnused`: templates stay, as does anything a channel or folder still points at.
pub fn drop_scope_if_unused(db: &Connection, scope: &str) -> rusqlite::Result<()> {
    let template: Option<Option<i64>> = db.query_row("SELECT is_template FROM channel_permission_scopes WHERE scope_id = ?", [scope], |r| r.get(0)).optional()?;
    if template.is_none_or(|t| t.unwrap_or(0) != 0) {
        return Ok(());
    }
    let used: i64 = db.query_row(
        "SELECT (SELECT COUNT(*) FROM channels WHERE permission_scope_id = ?1) + (SELECT COUNT(*) FROM sidebar_items WHERE permission_scope_id = ?1) AS n",
        [scope],
        |r| r.get(0),
    )?;
    if used == 0 {
        db.execute("DELETE FROM channel_permission_rules WHERE scope_id = ?", [scope])?;
        db.execute("DELETE FROM channel_permission_scopes WHERE scope_id = ?", [scope])?;
    }
    Ok(())
}

pub struct Scope {
    pub scope_id: String,
    pub name: Option<String>,
    pub is_template: bool,
    pub is_system: bool,
}

fn row_to_scope(r: &Row) -> rusqlite::Result<Scope> {
    Ok(Scope { scope_id: r.get("scope_id")?, name: r.get("name")?, is_template: flag(r, "is_template")?, is_system: flag(r, "is_system")? })
}

pub fn scope(db: &Connection, scope_id: &str) -> rusqlite::Result<Option<Scope>> {
    db.query_row("SELECT * FROM channel_permission_scopes WHERE scope_id = ?", [scope_id], row_to_scope).optional()
}

/// `listPermissionTemplates`: built-in first, then by name.
pub fn templates(db: &Connection) -> rusqlite::Result<Vec<Scope>> {
    db.prepare("SELECT * FROM channel_permission_scopes WHERE is_template = 1 ORDER BY is_system DESC, name ASC")?.query_map([], row_to_scope)?.collect()
}

/// `listPermissionRules`: channel permissions only.
pub fn rules_of(db: &Connection, scope_id: &str) -> rusqlite::Result<Vec<Rule>> {
    let rows: Vec<Rule> = db
        .prepare("SELECT role_id, permission, effect FROM channel_permission_rules WHERE scope_id = ?")?
        .query_map([scope_id], |r| Ok(Rule { role_id: r.get(0)?, permission: r.get(1)?, allow: r.get::<_, Option<String>>(2)?.as_deref() == Some("allow") }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows.into_iter().filter(|r| CHANNEL_PERMISSIONS.contains(&r.permission.as_str())).collect())
}

/// `createPermissionScope`: an existing id keeps whether it's a template and only takes the name.
pub fn create_scope(db: &Connection, scope_id: Option<&str>, name: Option<&str>, template: bool, now: &str) -> rusqlite::Result<String> {
    let id = scope_id.map(js::trim).filter(|s| !s.is_empty()).map_or_else(|| format!("scope_{}", &crate::db::members::random_uuid()[..12]), String::from);
    let id = js::slice(&id, 64).to_string();
    let name = name.map(|n| js::slice(js::trim(n), 60).to_string()).filter(|n| !n.is_empty());
    db.execute(
        "INSERT INTO channel_permission_scopes (scope_id, name, is_template, is_system, created_at, updated_at) VALUES (?1, ?2, ?3, 0, ?4, ?4)
         ON CONFLICT(scope_id) DO UPDATE SET name = ?2, updated_at = ?4",
        rusqlite::params![id, name, i64::from(template), now],
    )?;
    Ok(id)
}

/// `replacePermissionRules`: the whole matrix, since inherit is an absent cell.
pub fn replace_rules(db: &Connection, scope_id: &str, rules: &[(String, String, String)], now: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM channel_permission_rules WHERE scope_id = ?", [scope_id])?;
    for (role, permission, effect) in rules {
        let role = js::slice(js::trim(role), 64);
        if CHANNEL_PERMISSIONS.contains(&permission.as_str()) && (effect == "allow" || effect == "deny") && !role.is_empty() {
            tx.execute(
                "INSERT OR REPLACE INTO channel_permission_rules (scope_id, role_id, permission, effect, created_at) VALUES (?, ?, ?, ?, ?)",
                rusqlite::params![scope_id, role, permission, effect, now],
            )?;
        }
    }
    tx.execute("UPDATE channel_permission_scopes SET updated_at = ? WHERE scope_id = ?", [now, scope_id])?;
    tx.commit()
}

/// `setChannelPermissionScope`: the channel's own choice, Everyone included, unless it follows its folder.
pub fn set_channel_scope(db: &Connection, channel_id: &str, scope_id: Option<&str>, follow: bool, now: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let previous: Option<String> = tx.query_row("SELECT permission_scope_id FROM channels WHERE channel_id = ?", [channel_id], |r| r.get(0)).optional()?.flatten();
    tx.execute(
        "UPDATE channels SET permission_scope_id = ?, follows_folder = ?, updated_at = ? WHERE channel_id = ?",
        rusqlite::params![scope_id, i64::from(follow && scope_id.is_none_or(str::is_empty)), now, channel_id],
    )?;
    if let Some(old) = previous.filter(|o| !o.is_empty() && Some(o.as_str()) != scope_id) {
        drop_scope_if_unused(&tx, &old)?;
    }
    tx.commit()
}

pub fn set_folder_scope(db: &Connection, folder_id: &str, scope_id: Option<&str>, now: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    let previous: Option<String> = tx
        .query_row("SELECT permission_scope_id FROM sidebar_items WHERE item_id = ? AND kind = 'folder'", [folder_id], |r| r.get(0))
        .optional()?
        .flatten();
    tx.execute("UPDATE sidebar_items SET permission_scope_id = ?, updated_at = ? WHERE item_id = ? AND kind = 'folder'", rusqlite::params![scope_id, now, folder_id])?;
    if let Some(old) = previous.filter(|o| !o.is_empty() && Some(o.as_str()) != scope_id) {
        drop_scope_if_unused(&tx, &old)?;
    }
    tx.commit()
}

/// `deletePermissionTemplate`: what used it goes to Everyone, which only widens access.
pub fn delete_template(db: &Connection, scope_id: &str, now: &str) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute("UPDATE channels SET permission_scope_id = NULL, follows_folder = 0, updated_at = ? WHERE permission_scope_id = ?", [now, scope_id])?;
    tx.execute("UPDATE sidebar_items SET permission_scope_id = NULL, updated_at = ? WHERE permission_scope_id = ?", [now, scope_id])?;
    tx.execute("DELETE FROM channel_permission_rules WHERE scope_id = ?", [scope_id])?;
    tx.execute("DELETE FROM channel_permission_scopes WHERE scope_id = ? AND is_system = 0", [scope_id])?;
    tx.commit()
}
