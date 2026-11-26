//! `role_definitions` and the bot registry, read the way `db/sqlite/{roleDefinitions,bots}.ts` do.

use rusqlite::{Connection, OptionalExtension, Row};

use crate::permissions::{Permission, parse_permissions};

#[derive(Debug, Clone, PartialEq)]
pub struct RoleDefinition {
    pub role_id: String,
    pub name: String,
    pub color: Option<String>,
    pub rank: i64,
    pub grantable_by_invite: bool,
    pub mentionable: bool,
    pub permissions: Vec<Permission>,
    pub is_system: bool,
}

fn row_to_definition(r: &Row) -> rusqlite::Result<RoleDefinition> {
    let role_id: String = r.get("role_id")?;
    let flag = |k: &str| r.get::<_, Option<i64>>(k).map(|v| v == Some(1));
    Ok(RoleDefinition {
        name: r.get::<_, Option<String>>("name")?.filter(|n| !n.is_empty()).unwrap_or_else(|| role_id.clone()),
        role_id,
        color: r.get("color")?,
        rank: r.get::<_, Option<i64>>("rank")?.unwrap_or(0),
        grantable_by_invite: flag("grantable_by_invite")?,
        mentionable: flag("mentionable")?,
        permissions: parse_permissions(r.get::<_, Option<String>>("permissions")?.as_deref()),
        is_system: flag("is_system")?,
    })
}

/// Highest rank first, so a list reads top-down like the hierarchy.
pub fn list_role_definitions(db: &Connection) -> rusqlite::Result<Vec<RoleDefinition>> {
    let mut stmt = db.prepare("SELECT * FROM role_definitions ORDER BY rank DESC, role_id ASC")?;
    stmt.query_map([], row_to_definition)?.collect()
}

pub fn role_definition(db: &Connection, role_id: &str) -> rusqlite::Result<Option<RoleDefinition>> {
    db.query_row("SELECT * FROM role_definitions WHERE role_id = ?", [role_id], row_to_definition).optional()
}

/// What a bot's standing reads: only an approved one gets any.
pub struct BotGrant {
    pub approved: bool,
    pub rank: i64,
    pub granted: Vec<Permission>,
}

pub fn bot_grant(db: &Connection, bot_id: &str) -> rusqlite::Result<Option<BotGrant>> {
    db.query_row("SELECT status, rank, granted_permissions FROM bots WHERE bot_id = ?", [bot_id], |r| {
        Ok(BotGrant {
            approved: r.get::<_, Option<String>>(0)?.is_some_and(|s| s.eq_ignore_ascii_case("approved")),
            rank: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
            granted: parse_permissions(r.get::<_, Option<String>>(2)?.as_deref()),
        })
    })
    .optional()
}

/// `positiveOrNull`: zero and below read as no threshold.
fn positive(v: Option<f64>) -> Option<i64> {
    v.filter(|n| n.is_finite() && *n > 0.0).map(|n| n.floor() as i64)
}

/// The whole `RoleDefinitionRecord`, as TS sends it in `server:roles:definition:updated`.
pub fn definition_record(db: &Connection, role_id: &str) -> rusqlite::Result<Option<serde_json::Value>> {
    db.query_row("SELECT * FROM role_definitions WHERE role_id = ?", [role_id], record).optional()
}

pub fn definition_records(db: &Connection) -> rusqlite::Result<Vec<serde_json::Value>> {
    db.prepare("SELECT * FROM role_definitions ORDER BY rank DESC, role_id ASC")?.query_map([], record)?.collect()
}

fn record(r: &Row) -> rusqlite::Result<serde_json::Value> {
    let d = row_to_definition(r)?;
    let at = |k: &str| r.get::<_, Option<String>>(k).map(|t| t.map(|t| crate::time::reiso(&t)));
    Ok(serde_json::json!({
        "role_id": d.role_id, "name": d.name, "color": d.color, "rank": d.rank, "grantable_by_invite": d.grantable_by_invite,
        "mentionable": d.mentionable, "permissions": d.permissions, "is_system": d.is_system,
        "auto_grant_after_days": positive(r.get("auto_grant_after_days")?), "auto_grant_after_messages": positive(r.get("auto_grant_after_messages")?),
        "created_at": at("created_at")?, "updated_at": at("updated_at")?,
    }))
}
