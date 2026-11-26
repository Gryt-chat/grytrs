//! Channels, sidebar rows and permission scopes, read the way
//! `db/sqlite/{channels,channelScopes}.ts` read them.

use std::collections::HashMap;

use rusqlite::{Connection, Row};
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
fn forum_tags(raw: Option<&str>) -> Vec<Value> {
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
        max_bitrate: r.get("max_bitrate")?,
        esports_mode: flag(r, "esports_mode")?,
        text_in_voice: flag(r, "text_in_voice")?,
        layout: if lower(r, "layout")? == "forum" { "forum" } else { "chat" },
        automated: flag(r, "automated")?,
        default_notification: notification,
        forum_tags: forum_tags(r.get::<_, Option<String>>("forum_tags")?.as_deref()),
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
