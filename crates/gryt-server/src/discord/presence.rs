//! `discord/presence.ts`: the Discord server's members for the member list, and a nudge when
//! their status changes.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::cache::Guild;
use crate::http::State;

static FETCHED_FOR: Mutex<Option<String>> = Mutex::new(None);
static PENDING: AtomicBool = AtomicBool::new(false);

/// discord.js's `member.displayName`: the server nickname, the global name, the username.
pub(crate) fn display_name(member: &Value) -> String {
    let u = &member["user"];
    [&member["nick"], &u["global_name"], &u["username"]].into_iter().find_map(|v| v.as_str().filter(|s| !s.is_empty())).unwrap_or_default().to_string()
}

/// `member.displayAvatarURL({ extension: "png", size })`: the server picture, the account's, or
/// Discord's default for the account.
pub(crate) fn avatar_url(guild_id: &str, member: &Value, size: u32) -> String {
    let u = &member["user"];
    let uid = u["id"].as_str().unwrap_or_default();
    if let Some(h) = member["avatar"].as_str() {
        return format!("https://cdn.discordapp.com/guilds/{guild_id}/users/{uid}/avatars/{h}.png?size={size}");
    }
    if let Some(h) = u["avatar"].as_str() {
        return format!("https://cdn.discordapp.com/avatars/{uid}/{h}.png?size={size}");
    }
    let disc = u["discriminator"].as_str().unwrap_or("0");
    let index = if disc == "0" { (uid.parse::<u64>().unwrap_or(0) >> 22) % 6 } else { disc.parse::<u64>().unwrap_or(0) % 5 };
    format!("https://cdn.discordapp.com/embed/avatars/{index}.png")
}

/// Discord allows one full member list per 30 seconds; the members intent keeps the cache
/// current after it.
pub(crate) async fn ensure_members(guild_id: &str) {
    if FETCHED_FOR.lock().unwrap().as_deref() == Some(guild_id) {
        return;
    }
    if super::bridge::fetch_members(guild_id).await {
        *FETCHED_FOR.lock().unwrap() = Some(guild_id.to_string());
    } else {
        eprintln!("[DiscordBridge] couldn't list Discord members");
    }
}

/// People on the linked server who are synced and not linked to a member here.
pub(crate) fn people(db: &Connection, guild: &Guild) -> rusqlite::Result<Vec<Value>> {
    let linked: Vec<String> = db.prepare("SELECT discord_user_id FROM discord_member_links")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, m) in &guild.members {
        if m["user"]["bot"] == true || linked.contains(id) || super::db::excluded(db, "discord", id) {
            continue;
        }
        let status = guild.presences.get(id).and_then(|p| p["status"].as_str()).filter(|s| ["online", "idle", "dnd"].contains(s)).unwrap_or("offline");
        out.push(json!({ "discordUserId": id, "name": display_name(m), "avatar": avatar_url(guild.id(), m, 64), "status": status }));
    }
    Ok(out)
}

/// A nudge, not the list: clients ask again, so a burst of changes costs one fetch each.
pub(crate) fn nudge(state: &std::sync::Arc<State>) {
    if PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        PENDING.store(false, Ordering::SeqCst);
        for c in state.sockets.lock().unwrap().values() {
            c.emit("discord:people", Value::Null);
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn names_and_pictures_as_discord_js_gives_them() {
        let m = json!({ "nick": null, "user": { "id": "80351110224678912", "username": "nelly", "global_name": "Nelly", "discriminator": "0", "avatar": null } });
        assert_eq!(super::display_name(&m), "Nelly");
        assert_eq!(super::avatar_url("1", &m, 64), "https://cdn.discordapp.com/embed/avatars/5.png");
        let m = json!({ "avatar": "g1", "user": { "id": "5", "username": "x", "avatar": "u1" } });
        assert_eq!(super::avatar_url("9", &m, 64), "https://cdn.discordapp.com/guilds/9/users/5/avatars/g1.png?size=64");
    }
}
