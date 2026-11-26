//! `discord/commands.ts` and `roles.ts`'s grant: `/link` and `/forget-me` on the bot, the code a
//! member redeems in Gryt, and the copied roles a linked member gets.

use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::Connection;
use serde_json::{Value, json};

use super::rest::Rest;
use crate::http::State;

/// A code is good for this long, once.
const CODE_TTL_MS: i64 = 10 * 60 * 1000;
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Code → (Discord user, their name, when it lapses).
static CODES: Mutex<Option<HashMap<String, (String, String, i64)>>> = Mutex::new(None);

fn new_code() -> String {
    let mut b = [0u8; 8];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    // 256 is a multiple of 32, so each letter is as likely as the next.
    b.iter().map(|x| char::from(ALPHABET[usize::from(*x) % ALPHABET.len()])).collect()
}

/// The Discord person a code was handed to. Using it spends it.
pub(crate) fn redeem(code: &str) -> Option<(String, String)> {
    let key: String = crate::js::trim(code).to_uppercase().chars().filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect();
    let (id, name, expires) = CODES.lock().unwrap().get_or_insert_default().remove(&key)?;
    (expires >= crate::time::now_ms()).then_some((id, name))
}

fn issue(discord_user_id: &str, name: &str) -> String {
    let now = crate::time::now_ms();
    let mut codes = CODES.lock().unwrap();
    let codes = codes.get_or_insert_default();
    codes.retain(|_, (id, _, exp)| id != discord_user_id && *exp >= now);
    let code = new_code();
    codes.insert(code.clone(), (discord_user_id.into(), name.into(), now + CODE_TTL_MS));
    code
}

/// As discord.js sends `guild.commands.set(COMMANDS)`.
fn commands() -> Value {
    json!([
        { "name": "link", "description": "Get a code to show your Discord messages under your Gryt account" },
        { "name": "forget-me", "description": "Remove everything you wrote here from the linked Gryt server", "options": [{ "type": 5, "name": "confirm", "description": "Yes, delete my messages from Gryt", "required": true }] },
    ])
}

pub(crate) async fn register(rest: &Rest, application_id: &str, guild_id: &str) {
    if let Err(e) = rest.call("PUT", &format!("/applications/{application_id}/guilds/{guild_id}/commands"), Some(&commands())).await {
        eprintln!("[DiscordBridge] couldn't register commands {e}");
    }
}

/// Every copied message from one Discord person, deleted the way a moderator's delete does it.
pub(crate) fn remove_person_messages(state: &State, db: &Connection, discord_user_id: &str) -> rusqlite::Result<i64> {
    let ids: Vec<(String, String)> = db
        .prepare("SELECT conversation_id, message_id FROM messages WHERE sender_server_id = ?")?
        .query_map([format!("discord:{discord_user_id}")], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut removed = 0;
    for (c, m) in ids {
        let Some(message) = crate::db::messages::message_by_id(db, &c, &m)? else { continue };
        if crate::edits::delete_everywhere(state, db, &c, &m, &message, false)? {
            removed += 1;
        }
    }
    Ok(removed)
}

pub(crate) fn link(db: &Connection, discord_user_id: &str, server_user_id: &str, linked_by: &str, proof: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO discord_member_links (discord_user_id, server_user_id, linked_by, proof, created_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(discord_user_id) DO UPDATE SET server_user_id = excluded.server_user_id, linked_by = excluded.linked_by, proof = excluded.proof, created_at = excluded.created_at",
        [discord_user_id, server_user_id, linked_by, proof, &crate::time::iso_now()],
    )
    .map(drop)
}

/// `grantDiscordRoles`: the roles they hold on Discord that were copied, given in the background.
pub(crate) async fn give_roles(state: &State, discord_user_id: &str, server_user_id: &str) {
    let Some(bridge) = state.db.as_ref().and_then(|d| super::db::get(&d.lock().unwrap()).ok().flatten()) else { return };
    let Some(guild) = bridge.guild_id.as_deref().and_then(super::bridge::cached_guild) else { return };
    let member = match guild.members.get(discord_user_id) {
        Some(m) => m.clone(),
        None => match Rest::new(&bridge.bot_token).get(&format!("/guilds/{}/members/{discord_user_id}", guild.id())).await {
            Ok(m) => m,
            Err(_) => return,
        },
    };
    let Some(db) = &state.db else { return };
    let granted = {
        let db = db.lock().unwrap();
        let mut n = 0;
        for role in member["roles"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let managed = guild.roles.get(role).is_some_and(|r| r["managed"] == true);
            let id = format!("dc-{role}");
            if role == guild.id() || managed || !crate::db::roles::role_definition(&db, &id).ok().flatten().is_some() {
                continue;
            }
            if crate::db::members::add_member_role(&db, server_user_id, &id, crate::time::now_ms()).is_ok() {
                n += 1;
            }
        }
        n
    };
    if granted > 0 {
        crate::details::broadcast_ui_update(state);
    }
}

/// One `INTERACTION_CREATE` from the gateway: a slash command run in the linked guild.
pub(crate) async fn interaction(state: &State, rest: &Rest, d: &Value) {
    let bridge = state.db.as_ref().and_then(|db| super::db::get(&db.lock().unwrap()).ok().flatten());
    let Some(bridge) = bridge else { return };
    if d["type"] != 2 || d["data"]["type"].as_i64().unwrap_or(1) != 1 || d["guild_id"].as_str() != bridge.guild_id.as_deref() {
        return;
    }
    let user = if d["member"]["user"].is_object() { &d["member"]["user"] } else { &d["user"] };
    let (Some(user_id), Some(id), Some(token)) = (user["id"].as_str(), d["id"].as_str(), d["token"].as_str()) else { return };
    let callback = format!("/interactions/{id}/{token}/callback");
    let reply = |content: String| json!({ "type": 4, "data": { "content": content, "tts": false, "enforce_nonce": false, "flags": 64 } });
    let name = d["data"]["name"].as_str().unwrap_or_default();
    let done = match name {
        "link" => {
            let shown = user["global_name"].as_str().or(user["username"].as_str()).unwrap_or_default();
            let code = issue(user_id, shown);
            rest.call("POST", &callback, Some(&reply(format!("Your code is **{code}**. In Gryt, open your profile on this server and choose Link Discord, then enter it. It works once, for 10 minutes. Nobody else can see this message.")))).await.map(drop)
        }
        "forget-me" => {
            let confirm = d["data"]["options"].as_array().into_iter().flatten().find(|o| o["name"] == "confirm").map(|o| o["value"] == true);
            if confirm != Some(true) {
                rest.call("POST", &callback, Some(&reply("Nothing was deleted.".into()))).await.map(drop)
            } else {
                match rest.call("POST", &callback, Some(&json!({ "type": 5, "data": { "flags": 64 } }))).await {
                    Err(e) => Err(e),
                    Ok(_) => {
                        let removed = state.db.as_ref().map_or(0, |db| {
                            let db = db.lock().unwrap();
                            let n = remove_person_messages(state, &db, user_id).unwrap_or(0);
                            let _ = db.execute("DELETE FROM discord_member_links WHERE discord_user_id = ?", [user_id]);
                            n
                        });
                        let text = format!("Done. {removed} of your messages were removed from Gryt. New ones you post here will still be copied while the bridge runs.");
                        rest.call("PATCH", &format!("/webhooks/{}/{token}/messages/%40original", bridge.application_id), Some(&json!({ "content": text, "tts": false, "enforce_nonce": false }))).await.map(drop)
                    }
                }
            }
        }
        _ => Ok(()),
    };
    if let Err(e) = done {
        eprintln!("[DiscordBridge] /{name} failed {e}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_code_works_once() {
        let code = super::issue("42", "kari");
        assert!(code.len() == 8 && code.bytes().all(|b| super::ALPHABET.contains(&b)));
        let typed = format!(" {}-{} ", code[..4].to_lowercase(), &code[4..]);
        assert_eq!(super::redeem(&typed), Some(("42".into(), "kari".into())));
        assert_eq!(super::redeem(&code), None);
    }
}
