//! `discord/roles.ts`: the Discord server's roles copied once each, with the nearest Gryt permissions.

use rusqlite::Connection;
use serde_json::Value;

use crate::permissions::{PERMISSIONS, Permission};

/// Discord's permission bit to the nearest Gryt ones. Nothing here reaches the escalation set.
const MAP: [(u32, &[Permission]); 20] = [
    (10, &["read_messages"]),
    (11, &["send_messages"]),
    (15, &["attach_files"]),
    (6, &["add_reactions"]),
    (17, &["mention_everyone"]),
    (20, &["join_voice"]),
    (21, &["speak"]),
    (9, &["share_screen", "share_video"]),
    (26, &["change_nickname"]),
    (0, &["create_invite"]),
    (13, &["manage_messages"]),
    (1, &["kick_members"]),
    (2, &["ban_members", "view_bans"]),
    (22, &["mute_members"]),
    (23, &["deafen_members"]),
    (24, &["disconnect_members"]),
    (4, &["manage_channels", "manage_sidebar"]),
    (30, &["manage_emojis"]),
    (29, &["manage_webhooks"]),
    (7, &["view_audit_log"]),
];
const ADMINISTRATOR: u64 = 1 << 3;
const ESCALATION: [&str; 4] = ["manage_roles", "manage_server", "replace_identity", "manage_bots"];

/// Between Member (40) and Moderator (60), in Discord's order, so an imported role never outranks Gryt's own.
const RANK_LOW: f64 = 41.0;
const RANK_HIGH: f64 = 59.0;

/// `grytPermissionsFor`, in the catalogue's order as the row stores it.
pub(crate) fn gryt_permissions_for(bits: u64) -> Vec<Permission> {
    if bits & ADMINISTRATOR != 0 {
        return PERMISSIONS.iter().copied().filter(|p| !ESCALATION.contains(p)).collect();
    }
    let held: Vec<Permission> = MAP.iter().filter(|(b, _)| bits & (1 << b) != 0).flat_map(|(_, p)| p.iter().copied()).collect();
    PERMISSIONS.iter().copied().filter(|p| held.contains(p)).collect()
}

/// discord.js's `role.position`: roles below it, where a tie goes to the higher id.
fn position(all: &[Value], r: &Value) -> usize {
    let key = |v: &Value| (v["position"].as_i64().unwrap_or(0), v["id"].as_str().and_then(|i| i.parse::<u64>().ok()).unwrap_or(0));
    let (raw, id) = key(r);
    all.iter().map(key).filter(|&(p, i)| if p == raw { id < i } else { raw > p }).count()
}

/// `importRoles`: each Discord role once; an existing one is left as the owner may have changed it.
pub(crate) fn import(db: &Connection, guild_id: &str, roles: &Value) -> usize {
    let all: &[Value] = roles.as_array().map_or(&[], Vec::as_slice);
    let mut roles: Vec<&Value> = all.iter().filter(|r| r["id"].as_str() != Some(guild_id) && r["managed"] != true).collect();
    roles.sort_by_key(|r| position(all, r));
    let (n, now) = (roles.len(), crate::time::iso_now());
    let mut made = 0;
    for (i, r) in roles.iter().enumerate() {
        let id = format!("dc-{}", r["id"].as_str().unwrap_or_default());
        if crate::db::roles::role_definition(db, &id).ok().flatten().is_some() {
            continue;
        }
        let rank = if n <= 1 { RANK_LOW } else { (RANK_LOW + (RANK_HIGH - RANK_LOW) * i as f64 / (n - 1) as f64 + 0.5).floor() };
        let name = crate::js::slice(r["name"].as_str().unwrap_or_default(), 64);
        let color = r["colors"]["primary_color"].as_u64().or(r["color"].as_u64()).filter(|c| *c != 0).map(|c| format!("#{c:06x}"));
        let bits = r["permissions"].as_str().and_then(|p| p.parse().ok()).unwrap_or(0);
        let perms = Value::from(gryt_permissions_for(bits)).to_string();
        let done = db.execute(
            "INSERT OR IGNORE INTO role_definitions (role_id, name, color, rank, permissions, is_system, auto_grant_after_days, auto_grant_after_messages, created_at, updated_at, grantable_by_invite, mentionable) VALUES (?, ?, ?, ?, ?, 0, NULL, NULL, ?, ?, 0, ?)",
            rusqlite::params![id, if name.is_empty() { "Discord role" } else { name }, color, rank as i64, perms, now, now, i64::from(r["mentionable"] == true)],
        );
        match done {
            Ok(1) => made += 1,
            Ok(_) => eprintln!("[DiscordBridge] role {} wasn't copied Role \"{id}\" already exists", r["name"].as_str().unwrap_or_default()),
            Err(e) => eprintln!("[DiscordBridge] role {} wasn't copied {e}", r["name"].as_str().unwrap_or_default()),
        }
    }
    made
}

#[cfg(test)]
mod tests {
    #[test]
    fn permissions_map_as_ts_does() {
        assert_eq!(super::gryt_permissions_for(8192 | 1024 | 512), ["read_messages", "share_video", "share_screen", "manage_messages"]);
        let admin = super::gryt_permissions_for(8);
        assert!(admin.contains(&"view_diagnostics") && !admin.contains(&"manage_roles") && admin.len() == crate::permissions::PERMISSIONS.len() - 4);
        assert!(super::gryt_permissions_for(0).is_empty());
        let all = serde_json::json!([{ "id": "1", "position": 0 }, { "id": "5", "position": 1 }, { "id": "9", "position": 1 }]);
        let all = all.as_array().unwrap();
        assert_eq!(all.iter().map(|r| super::position(all, r)).collect::<Vec<_>>(), [0, 2, 1]);
    }
}
