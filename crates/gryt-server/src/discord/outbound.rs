//! `discord/outbound.ts` and `avatarLink.ts`'s link: Gryt's messages, edits, deletes, pins and
//! reactions into the linked Discord server, each fire-and-forget.

use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use super::cache::Cache;
use super::rest::{Rest, RestError};
use crate::db::messages::Message;
use crate::http::State;

const MAX_CONTENT: usize = 2000;
const MAX_FILES: usize = 10;
const MAX_FILE_BYTES: i64 = 10 * 1024 * 1024;
const PREFIX: &str = "discord:";

struct Bot {
    state: Arc<State>,
    rest: Rest,
    cache: Arc<Mutex<Cache>>,
}

fn bot(state: &State) -> Option<Bot> {
    let (rest, cache) = super::bridge::client()?;
    Some(Bot { state: state.this.get()?.upgrade()?, rest, cache })
}

impl Bot {
    fn db<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let db = self.state.db.as_ref().ok_or("no database")?;
        f(&db.lock().unwrap()).map_err(|e| e.to_string())
    }
}

fn sending(db: &Connection) -> bool {
    super::db::get(db).ok().flatten().is_some_and(|b| b.status == "linked" && matches!(b.direction.as_deref(), Some("both" | "to_discord")))
}

fn from_gryt(db: &Connection, sender: &str) -> bool {
    !sender.starts_with(PREFIX) && !super::db::excluded(db, "gryt", sender)
}

struct Link {
    conversation_id: String,
    channel_id: String,
    message_id: String,
    from_gryt: bool,
}

fn link_for(db: &Connection, gryt_message_id: &str) -> rusqlite::Result<Option<Link>> {
    db.query_row("SELECT gryt_conversation_id, discord_channel_id, discord_message_id, from_gryt FROM discord_bridge_messages WHERE gryt_message_id = ?", [gryt_message_id], |r| {
        Ok(Link { conversation_id: r.get(0)?, channel_id: r.get(1)?, message_id: r.get(2)?, from_gryt: r.get::<_, i64>(3)? == 1 })
    })
    .optional()
}

/// `discordChannelFor`: (Discord channel, webhook id, webhook token). A skipped match still answers, GRYT-2330.
fn channel_for(db: &Connection, gryt_channel_id: &str) -> rusqlite::Result<Option<(String, Option<String>, Option<String>)>> {
    db.query_row("SELECT discord_channel_id, webhook_id, webhook_token FROM discord_bridge_channels WHERE gryt_channel_id = ? LIMIT 1", [gryt_channel_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()
}

fn text(m: &Message, k: &str) -> Option<String> {
    m.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from)
}

/// Marks a high surrogate left alone by a cut, which `json` writes back as `\udXXX`.
const LONE: u32 = 0x10_FC00;

/// `s.slice(0, n)`: a pair cut in half keeps its high surrogate, as JS leaves it.
fn cut(s: &str, n: usize) -> String {
    let (mut units, mut out) = (0, String::new());
    for c in s.chars() {
        let w = c.len_utf16();
        if units + w > n {
            if w == 2 && units < n {
                out.push(char::from_u32(LONE + ((c as u32 - 0x10000) >> 10)).unwrap());
            }
            break;
        }
        units += w;
        out.push(c);
    }
    out
}

/// `JSON.stringify`, lone surrogates included. shortcut: a real U+10FC00..U+10FFFF in the text is written as one too.
fn json(v: &Value) -> String {
    v.to_string().chars().map(|c| if c as u32 >= LONE { format!("\\u{:04x}", c as u32 - LONE + 0xD800) } else { c.to_string() }).collect()
}

/// `channels.fetch`: the cache first, then Discord, cached after.
async fn channel(b: &Bot, id: &str) -> Result<Value, RestError> {
    if let Some(c) = b.cache.lock().unwrap().channel(id).cloned() {
        return Ok(c);
    }
    let c = b.rest.get(&format!("/channels/{id}")).await?;
    let kind = if [10, 11, 12].contains(&c["type"].as_i64().unwrap_or(-1)) { "THREAD_CREATE" } else { "CHANNEL_CREATE" };
    b.cache.lock().unwrap().apply(kind, &c);
    Ok(c)
}

/// `channel.messages.fetch(id)`: the cache first, then Discord, cached after.
async fn message(b: &Bot, channel_id: &str, id: &str) -> Result<Value, RestError> {
    if let Some(m) = b.cache.lock().unwrap().message(channel_id, id).cloned() {
        return Ok(m);
    }
    let m = b.rest.get(&format!("/channels/{channel_id}/messages/{id}")).await?;
    b.cache.lock().unwrap().apply("MESSAGE_CREATE", &m);
    Ok(m)
}

struct Hook {
    id: String,
    token: String,
    channel_id: String,
}

/// `webhookFor`: the channel's webhook, made the first time it's needed. None for a channel
/// that can't have one.
async fn webhook_for(b: &Bot, gryt_channel_id: &str) -> Result<Option<Hook>, String> {
    let Some((channel_id, id, token)) = b.db(|db| channel_for(db, gryt_channel_id))? else { return Ok(None) };
    if let (Some(id), Some(token)) = (id.filter(|s| !s.is_empty()), token.filter(|s| !s.is_empty())) {
        return Ok(Some(Hook { id, token, channel_id }));
    }
    let c = channel(b, &channel_id).await.map_err(|e| e.to_string())?;
    // Every guild channel discord.js knows has `createWebhook` but a category.
    if c["type"].as_i64() == Some(4) {
        return Ok(None);
    }
    let made = b.rest.call("POST", &format!("/channels/{}/webhooks", c["id"].as_str().unwrap_or(&channel_id)), Some(&json!({ "name": "Gryt", "avatar": null }))).await.map_err(|e| e.to_string())?;
    let (Some(id), Some(token)) = (made["id"].as_str(), made["token"].as_str().filter(|t| !t.is_empty())) else { return Ok(None) };
    b.db(|db| db.execute("UPDATE discord_bridge_channels SET webhook_id = ?, webhook_token = ? WHERE discord_channel_id = ?", [id, token, &channel_id]))?;
    Ok(Some(Hook { id: id.into(), token: token.into(), channel_id }))
}

fn reply_line(db: &Connection, m: &Message) -> rusqlite::Result<String> {
    let Some(target) = text(m, "reply_to_message_id") else { return Ok(String::new()) };
    if !super::db::syncs(db, "replies") {
        return Ok(String::new());
    }
    let Some(link) = link_for(db, &target)? else { return Ok(String::new()) };
    let guild = super::db::get(db)?.and_then(|b| b.guild_id).unwrap_or_else(|| "null".into());
    Ok(format!("> ↪ https://discord.com/channels/{guild}/{}/{}\n", link.channel_id, link.message_id))
}

/// `filesOf`: the files Discord can take, read from disk. A missing one is skipped.
fn files_of(b: &Bot, m: &Message) -> Result<Vec<(Vec<u8>, String)>, String> {
    let ids: Vec<String> = match m.get("attachments").and_then(Value::as_array) {
        Some(a) if b.db(|db| Ok(super::db::syncs(db, "files")))? => a.iter().take(MAX_FILES).map(crate::js::string).collect(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for id in ids {
        let row: Option<(String, Option<i64>, Option<String>)> = b.db(|db| db.query_row("SELECT s3_key, size, original_name FROM files WHERE file_id = ?", [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional())?;
        let Some((key, _, name)) = row.filter(|r| r.1.unwrap_or(0) <= MAX_FILE_BYTES) else { continue };
        match std::fs::read(crate::storage::path(&b.state.cfg.data_dir, &key)) {
            Ok(bytes) => out.push((bytes, name.unwrap_or_else(|| "file".into()))),
            Err(e) => eprintln!("[DiscordBridge] couldn't read {id} to send it {e}"),
        }
    }
    Ok(out)
}

/// Keyed by the bot token, so a link can't be made up and a new token retires the old ones.
pub(crate) fn sign(bot_token: &str, server_user_id: &str, file_id: &str) -> String {
    use hmac::Mac;
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(bot_token.as_bytes()).expect("any key length");
    mac.update(format!("discord-avatar:{server_user_id}:{file_id}").as_bytes());
    let sig = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, mac.finalize().into_bytes());
    sig[..32].to_string()
}

/// `discordAvatarLink`: a member's picture as Discord can load it, or none without a public https address.
pub(crate) fn avatar_link(state: &State, bot_token: &str, server_user_id: &str, file_id: Option<&str>) -> Option<String> {
    let raw = crate::js::trim(state.cfg.external_host.as_deref()?);
    let file_id = file_id.filter(|f| !f.is_empty() && !raw.is_empty() && !bot_token.is_empty())?;
    let has_scheme = raw.find("://").is_some_and(|i| i > 0 && raw[..i].bytes().all(|b| b.is_ascii_alphabetic()));
    let u = url::Url::parse(&if has_scheme { raw.to_string() } else { format!("https://{raw}") }).ok().filter(|u| u.scheme() == "https")?;
    let sig = sign(bot_token, server_user_id, file_id);
    let enc = crate::emoji_imports::encode_component;
    Some(format!("{}/api/discord/avatar/{}/{}/{}.png", u.origin().ascii_serialization(), enc(server_user_id), enc(file_id), sig))
}

fn spawn<F: std::future::Future<Output = Result<(), String>> + Send + 'static>(what: &'static str, f: F) {
    tokio::spawn(async move {
        if let Err(e) = f.await {
            eprintln!("[DiscordBridge] {what} to Discord failed {e}");
        }
    });
}

/// `messageCreated`, from `chat:send` once the message is out.
pub(crate) fn created(state: &State, db: &Connection, m: &Message, nickname: Option<&str>, avatar_file_id: Option<&str>) {
    let thread = text(m, "thread_id");
    let sender = text(m, "sender_server_id").unwrap_or_default();
    if !sending(db) || !from_gryt(db, &sender) || !super::db::syncs(db, "messages") || (thread.is_some() && !super::db::syncs(db, "threads")) {
        return;
    }
    let thread_channel = match &thread {
        Some(t) => match channel_for(db, t).ok().flatten() {
            Some(c) => Some(c.0),
            None => return,
        },
        None => None,
    };
    let Some(b) = bot(state) else { return };
    let token = super::db::get(db).ok().flatten().map(|b| b.bot_token).unwrap_or_default();
    let username = cut(nickname.unwrap_or("Gryt member"), 80);
    let avatar = avatar_link(state, &token, &sender, avatar_file_id);
    let m = m.clone();
    spawn("message", async move {
        let Some(hook) = webhook_for(&b, &text(&m, "conversation_id").unwrap_or_default()).await? else { return Ok(()) };
        let content = cut(&format!("{}{}", b.db(|db| reply_line(db, &m))?, text(&m, "text").unwrap_or_default()), MAX_CONTENT);
        let files = files_of(&b, &m)?;
        if crate::js::trim(&content).is_empty() && files.is_empty() {
            return Ok(());
        }
        // GRYT-2329: undici 8 in the TS server stalls discord.js's multipart upload, so a message with files never reaches Discord.
        if !files.is_empty() {
            return Ok(());
        }
        let mut body = json!({ "content": content, "tts": false, "enforce_nonce": false, "username": username });
        if let Some(a) = avatar {
            body["avatar_url"] = a.into();
        }
        body["allowed_mentions"] = json!({ "parse": [] });
        body["attachments"] = json!([]);
        let query = thread_channel.as_ref().map_or_else(|| "?wait=true".to_string(), |t| format!("?wait=true&thread_id={t}"));
        let sent = b.rest.call_text("POST", &format!("/webhooks/{}/{}{query}", hook.id, hook.token), Some(json(&body))).await.map_err(|e| e.to_string())?;
        let discord_channel = thread_channel.unwrap_or(hook.channel_id);
        b.db(|db| {
            db.execute(
                "INSERT OR IGNORE INTO discord_bridge_messages (gryt_message_id, gryt_conversation_id, discord_channel_id, discord_message_id, from_gryt) VALUES (?, ?, ?, ?, 1)",
                rusqlite::params![text(&m, "message_id"), text(&m, "conversation_id"), discord_channel, crate::js::string(&sent["id"])],
            )
        })?;
        Ok(())
    });
}

/// `messageEdited`, from `chat:edit`.
pub(crate) fn edited(state: &State, db: &Connection, m: &Message) {
    let link = link_for(db, &text(m, "message_id").unwrap_or_default()).ok().flatten();
    let Some(link) = link.filter(|l| sending(db) && l.from_gryt && super::db::syncs(db, "edits")) else { return };
    let Some(b) = bot(state) else { return };
    let m = m.clone();
    spawn("edit", async move {
        let Some(hook) = webhook_for(&b, &text(&m, "conversation_id").unwrap_or_default()).await? else { return Ok(()) };
        let thread = (link.channel_id != hook.channel_id).then(|| format!("?thread_id={}", link.channel_id)).unwrap_or_default();
        let content = cut(&format!("{}{}", b.db(|db| reply_line(db, &m))?, text(&m, "text").unwrap_or_default()), MAX_CONTENT);
        let body = json!({ "content": content, "tts": false, "enforce_nonce": false, "allowed_mentions": { "parse": [] } });
        b.rest.call_text("PATCH", &format!("/webhooks/{}/{}/messages/{}{thread}", hook.id, hook.token, link.message_id), Some(json(&body))).await.map(drop).map_err(|e| e.to_string())
    });
}

/// `messageDeleted`: ours through the webhook, a Discord person's by the bot.
pub(crate) fn deleted(state: &State, db: &Connection, gryt_message_id: &str) {
    let link = link_for(db, gryt_message_id).ok().flatten();
    let Some(b) = bot(state) else { return };
    let Some(link) = link.filter(|_| sending(db) && super::db::syncs(db, "deletes")) else { return };
    spawn("delete", async move {
        if link.from_gryt {
            let Some(hook) = webhook_for(&b, &link.conversation_id).await? else { return Ok(()) };
            let thread = (link.channel_id != hook.channel_id).then(|| format!("?thread_id={}", link.channel_id)).unwrap_or_default();
            return b.rest.call("DELETE", &format!("/webhooks/{}/{}/messages/{}{thread}", hook.id, hook.token, link.message_id), None).await.map(drop).map_err(|e| e.to_string());
        }
        let c = channel(&b, &link.channel_id).await.map_err(|e| e.to_string())?;
        b.rest.call("DELETE", &format!("/channels/{}/messages/{}", c["id"].as_str().unwrap_or_default(), link.message_id), None).await.map(drop).map_err(|e| e.to_string())
    });
}

/// `messagePinned`, from `chat:pin`.
pub(crate) fn pinned(state: &State, db: &Connection, gryt_message_id: &str, pinned: bool) {
    let link = link_for(db, gryt_message_id).ok().flatten();
    let Some(b) = bot(state) else { return };
    let Some(link) = link.filter(|_| sending(db) && super::db::syncs(db, "pins")) else { return };
    spawn("pin", async move {
        let c = channel(&b, &link.channel_id).await.map_err(|e| e.to_string())?;
        let channel_id = c["id"].as_str().unwrap_or_default().to_string();
        let msg = message(&b, &channel_id, &link.message_id).await.map_err(|e| e.to_string())?;
        if (msg["pinned"] == true) == pinned {
            return Ok(());
        }
        b.rest.call(if pinned { "PUT" } else { "DELETE" }, &format!("/channels/{channel_id}/messages/pins/{}", link.message_id), None).await.map(drop).map_err(|e| e.to_string())
    });
}

fn decode_component(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `resolvePartialEmoji` then the route's identifier, as `messages.react` builds it, with the
/// emoji discord.js caches. None where discord.js throws.
fn emoji_of(src: &str) -> Option<(String, Value)> {
    if !src.is_empty() && src.bytes().all(|b| b.is_ascii_digit()) {
        return Some((format!("undefined:{src}"), json!({ "id": src })));
    }
    let decoded = if src.contains('%') { decode_component(src)? } else { src.to_string() };
    if !decoded.contains(':') {
        return Some((crate::emoji_imports::encode_component(&decoded), json!({ "id": null, "name": decoded })));
    }
    let re = regex::Regex::new(r"<?(?:(a):)?(\w{2,32}):(\d{17,19})?>?").unwrap();
    let c = re.captures(&decoded)?;
    let (animated, name) = (c.get(1).is_some(), c[2].to_string());
    Some(match c.get(3) {
        Some(id) => (format!("{}{name}:{}", if animated { "a:" } else { "" }, id.as_str()), json!({ "id": id.as_str(), "name": name, "animated": animated })),
        None => (crate::emoji_imports::encode_component(&name), json!({ "id": null, "name": name, "animated": animated })),
    })
}

/// `reactionsChanged`: Discord counts one reaction per account, so the bot holds an emoji while any Gryt member does.
pub(crate) fn reactions(state: &State, db: &Connection, m: &Message) {
    let link = link_for(db, &text(m, "message_id").unwrap_or_default()).ok().flatten();
    let Some(b) = bot(state) else { return };
    let Some(link) = link.filter(|_| sending(db) && super::db::syncs(db, "reactions")) else { return };
    let mut wanted: Vec<String> = Vec::new();
    for r in m.get("reactions").and_then(Value::as_array).into_iter().flatten() {
        let users = r["users"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let src = crate::js::string(&r["src"]);
        if users.into_iter().any(|u| from_gryt(db, u)) && !src.starts_with(':') && !wanted.contains(&src) {
            wanted.push(src);
        }
    }
    spawn("reaction", async move {
        let c = channel(&b, &link.channel_id).await.map_err(|e| e.to_string())?;
        let channel_id = c["id"].as_str().unwrap_or_default().to_string();
        message(&b, &channel_id, &link.message_id).await.map_err(|e| e.to_string())?;
        let mine = b.cache.lock().unwrap().mine(&channel_id, &link.message_id);
        let route = |e: &str| format!("/channels/{channel_id}/messages/{}/reactions/{e}/@me", link.message_id);
        for e in wanted.iter().filter(|e| !mine.iter().any(|(n, _)| n == *e)) {
            let (id, emoji) = emoji_of(e).ok_or("not an emoji")?;
            b.rest.call("PUT", &route(&id), None).await.map_err(|e| e.to_string())?;
            b.cache.lock().unwrap().set_me(&channel_id, &link.message_id, &emoji, true);
        }
        let mut gone: Vec<&(String, Value)> = Vec::new();
        for m in mine.iter().filter(|(n, _)| !wanted.contains(n)) {
            if !gone.iter().any(|g| g.0 == m.0) {
                gone.push(m);
            }
        }
        for (_, e) in gone {
            // `emoji.identifier`, which names a custom emoji by id.
            let id = match e["id"].as_str() {
                Some(id) => format!("{}{}:{id}", if e["animated"] == true { "a:" } else { "" }, e["name"].as_str().unwrap_or_default()),
                None => crate::emoji_imports::encode_component(e["name"].as_str().unwrap_or_default()),
            };
            b.rest.call("DELETE", &route(&id), None).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn cuts_as_js_slices() {
        let s = format!("{}😀", "x".repeat(1999));
        assert_eq!(super::json(&json!(super::cut(&s, 2000))), format!("\"{}\\ud83d\"", "x".repeat(1999)));
        assert_eq!(super::cut("ab😀", 4), "ab😀");
        assert_eq!(super::cut("ab😀", 2), "ab");
    }

    #[test]
    fn emoji_routes_as_discord_js_builds_them() {
        assert_eq!(super::emoji_of("👍").unwrap().0, "%F0%9F%91%8D");
        assert_eq!(super::emoji_of("<a:wave:123456789012345678>").unwrap().0, "a:wave:123456789012345678");
        assert_eq!(super::emoji_of("123").unwrap().0, "undefined:123");
        assert!(super::emoji_of("%zz").is_none());
    }
}
