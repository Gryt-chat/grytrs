//! `discord/copy.ts` and `runCopy` in `bridge.ts`: the Discord server's channels, history and public
//! threads copied in. Safe to rerun: rows carry ids derived from Discord's, and each channel
//! resumes where it stopped.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use tokio::runtime::Handle;

use super::cache::Guild;
use super::rest::Rest;
use crate::discord_import::cdn::{self, Cdn};
use crate::discord_import::content::{clip, emoji_name};
use crate::discord_import::imported_id;
use crate::discord_import::rows::{Assets, RowBuilder};
use crate::discord_import::run::{Channel, Import, create_channels};
use crate::discord_import::store::{Media, Progress};
use crate::http::State;

/// Discord's most per request.
const PAGE: usize = 100;
const TEXT_BASED: [i64; 4] = [0, 5, 2, 13];

static COPYING: AtomicBool = AtomicBool::new(false);

/// discord.js's `position`: the index among same-parent channels of the same sort group, not Discord's own.
fn position(all: &[Value], c: &Value) -> usize {
    let group = |t: i64| match t {
        0 | 5 | 15 | 16 => 0,
        2 | 13 => 1,
        4 => 2,
        t => 3 + t,
    };
    let (t, raw, id) = (c["type"].as_i64().unwrap_or(-1), c["position"].as_i64().unwrap_or(0), c["id"].as_str().and_then(|i| i.parse::<u64>().ok()).unwrap_or(0));
    all.iter()
        .filter(|o| group(o["type"].as_i64().unwrap_or(-1)) == group(t) && (t == 4 || o["parent_id"] == c["parent_id"]))
        .filter(|o| {
            let r = o["position"].as_i64().unwrap_or(0);
            r < raw || (r == raw && o["id"].as_str().and_then(|i| i.parse::<u64>().ok()).unwrap_or(0) < id)
        })
        .count()
}

/// Ordered by discord.js's `position`, which mixes categories: GRYT-2356. The thread listing iterates in this order too.
fn plan(channels: &mut Vec<Value>) -> Vec<Channel> {
    let categories: HashMap<String, Value> = channels.iter().filter(|c| c["type"] == 4).filter_map(|c| Some((c["id"].as_str()?.to_string(), c["name"].clone()))).collect();
    let mut keyed: Vec<(usize, Value)> = channels.iter().map(|c| (position(channels, c), c.clone())).collect();
    keyed.sort_by_key(|k| k.0);
    *channels = keyed.into_iter().map(|k| k.1).collect();
    let mut plans = Vec::new();
    for c in channels.iter() {
        let kind = match c["type"].as_i64() {
            Some(0 | 5) => "text",
            Some(2 | 13) => "voice",
            Some(15) => "forum",
            _ => continue,
        };
        let id = c["id"].as_str().unwrap_or_default().to_string();
        let category_id = c["parent_id"].as_str().filter(|p| categories.contains_key(*p)).map(String::from);
        let category_name = category_id.as_ref().and_then(|p| clip(categories.get(p), 80));
        let topic = if c["type"] == 2 { None } else { clip(Some(&c["topic"]), 200) };
        plans.push(Channel::planned(id.clone(), None, clip(Some(&c["name"]), 80).unwrap_or_else(|| format!("channel-{id}")), kind, topic, category_id, category_name));
    }
    plans
}

/// discord.js resolves a message's member, and each mentioned one, from its member cache.
fn dce(guild: &Guild, m: &Value) -> Value {
    let mut m = m.clone();
    if let Some(member) = m["author"]["id"].as_str().and_then(|id| guild.members.get(id)) {
        m["member"] = member.clone();
    }
    for u in m["mentions"].as_array_mut().into_iter().flatten() {
        if let Some(member) = u["id"].as_str().and_then(|id| guild.members.get(id)) {
            u["member"] = member.clone();
        }
    }
    super::adapter::to_dce(&m)
}

fn cursor(db: &Connection, discord_channel_id: &str) -> rusqlite::Result<Option<(String, Option<String>, bool)>> {
    db.query_row("SELECT gryt_channel_id, backfill_before, backfill_done FROM discord_bridge_channels WHERE discord_channel_id = ?", [discord_channel_id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? == 1))).optional()
}

/// `saveDiscordBridgeChannel`.
fn save_cursor(db: &Connection, discord_channel_id: &str, gryt_channel_id: &str, before: Option<&str>, done: bool) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO discord_bridge_channels (discord_channel_id, gryt_channel_id, backfill_before, backfill_done) VALUES (?, ?, ?, ?)
         ON CONFLICT(discord_channel_id) DO UPDATE SET gryt_channel_id = excluded.gryt_channel_id, backfill_before = excluded.backfill_before, backfill_done = excluded.backfill_done",
        rusqlite::params![discord_channel_id, gryt_channel_id, before, i64::from(done)],
    )
    .map(drop)
}

/// `rememberDiscordMessages`, with `linkOf` for each.
fn remember(db: &Connection, page: &[Value], conversation_id: &str) -> rusqlite::Result<()> {
    for m in page {
        let (id, channel) = (m["id"].as_str().unwrap_or_default(), m["channel_id"].as_str().unwrap_or_default());
        db.execute(
            "INSERT OR IGNORE INTO discord_bridge_messages (gryt_message_id, gryt_conversation_id, discord_channel_id, discord_message_id, from_gryt) VALUES (?, ?, ?, ?, 0)",
            [&imported_id("message", id), conversation_id, channel, id],
        )?;
    }
    Ok(())
}

fn oldest(page: &[Value]) -> Option<&str> {
    page.iter().filter_map(|m| m["id"].as_str()).min_by_key(|id| super::adapter::created_ms(id))
}

struct Run<'a> {
    state: &'a State,
    rt: Handle,
    rest: Rest,
    guild: Guild,
    import: Import<'a>,
    rows: RowBuilder<'a>,
    tmp: std::path::PathBuf,
    max: u64,
    notices: HashMap<String, String>,
}

impl Run<'_> {
    fn db<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let db = self.state.db.as_ref().ok_or("no database")?;
        f(&db.lock().unwrap()).map_err(|e| e.to_string())
    }

    /// `copy_status` moved off running: pausing stops between pages.
    fn stopped(&self) -> bool {
        self.db(|db| super::db::get(db)).ok().flatten().is_none_or(|b| b.copy_status != "running")
    }

    fn report(&self) {
        let p = self.import.progress.json().to_string();
        let _ = self.db(|db| super::db::update(db, &[("copy_progress", p.into())]));
    }

    fn get(&self, route: &str) -> Result<Value, String> {
        self.rt.block_on(self.rest.get(route)).map_err(|e| e.message)
    }

    fn assets(&self, messages: &[Value]) -> Cdn {
        let dir = self.tmp.join(crate::db::members::random_uuid());
        self.rt.block_on(Cdn::fetch(dir, self.max, messages.iter().flat_map(cdn::refs)))
    }

    fn history(&mut self, discord_channel_id: &str, conversation_id: &str) -> Result<(), String> {
        let (gryt, mut before, done) = self.db(|db| cursor(db, discord_channel_id))?.unwrap_or_else(|| (conversation_id.to_string(), None, false));
        if done {
            return Ok(());
        }
        loop {
            if self.stopped() {
                return Ok(());
            }
            let route = format!("/channels/{discord_channel_id}/messages?limit={PAGE}{}", before.as_ref().map(|b| format!("&before={b}")).unwrap_or_default());
            let page: Vec<Value> = match self.get(&route) {
                Ok(v) => v.as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    eprintln!("[DiscordBridge] #{discord_channel_id}: {e}");
                    return Ok(());
                }
            };
            let dce: Vec<Value> = page.iter().map(|m| dce(&self.guild, m)).collect();
            let files = self.assets(&dce);
            let mut built = Vec::new();
            for (m, d) in page.iter().zip(&dce) {
                if m["type"] == 18 && let Some(thread) = m["message_reference"]["channel_id"].as_str() {
                    self.notices.insert(thread.to_string(), m["id"].as_str().unwrap_or_default().to_string());
                }
                if self.db(|db| Ok(super::db::excluded(db, "discord", m["author"]["id"].as_str().unwrap_or_default())))? {
                    continue;
                }
                if let Some(row) = self.import.build(&mut self.rows, d, &Assets::Cdn(&files), conversation_id, discord_channel_id, None) {
                    built.push(row);
                }
            }
            self.import.flush(&mut built)?;
            self.db(|db| remember(db, &page, conversation_id))?;
            before = oldest(&page).map(String::from).or(before);
            let done = page.len() < PAGE;
            self.db(|db| save_cursor(db, discord_channel_id, &gryt, before.as_deref(), done))?;
            self.report();
            if done {
                return Ok(());
            }
        }
    }

    /// Active and archived public threads under the copied channels. Private ones need more than the bot asks for.
    fn threads(&self, channels: &[Value]) -> Vec<Value> {
        let mut found: Vec<Value> = Vec::new();
        let mut put = |t: &Value| match found.iter_mut().find(|f| f["id"] == t["id"]) {
            Some(f) => *f = t.clone(),
            None => found.push(t.clone()),
        };
        match self.get(&format!("/guilds/{}/threads/active", self.guild.id())) {
            Ok(v) => v["threads"].as_array().into_iter().flatten().for_each(&mut put),
            Err(e) => eprintln!("[DiscordBridge] active threads: {e}"),
        }
        for c in channels.iter().filter(|c| matches!(c["type"].as_i64(), Some(0 | 5 | 15))) {
            let id = c["id"].as_str().unwrap_or_default();
            let mut before: Option<String> = None;
            loop {
                let route = format!("/channels/{id}/threads/archived/public?limit={PAGE}{}", before.as_ref().map(|b| format!("&before={}", b.replace(':', "%3A"))).unwrap_or_default());
                let page = match self.get(&route) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("[DiscordBridge] #{} archived threads: {e}", c["name"].as_str().unwrap_or_default());
                        break;
                    }
                };
                let mine: Vec<&Value> = page["threads"].as_array().into_iter().flatten().filter(|t| t["parent_id"].as_str() == Some(id)).collect();
                mine.iter().for_each(|t| put(t));
                let Some(last) = mine.last().filter(|_| page["has_more"] == true) else { break };
                // discord.js pages by the last thread's archive time, read from its cache by id.
                let snowflake = last["id"].as_str().is_some_and(|i| (17..=19).contains(&i.len()) && i.bytes().all(|b| b.is_ascii_digit()));
                let at = last["thread_metadata"]["archive_timestamp"].as_str().and_then(crate::time::parse_iso).map(crate::time::iso);
                // shortcut: TS asks for the same page forever without an archive time; Discord always sends one.
                let (true, Some(at)) = (snowflake, at) else { break };
                before = Some(at);
            }
        }
        found.into_iter().filter(|t| t["parent_id"].as_str().is_some_and(|p| !p.is_empty())).collect()
    }

    fn thread(&mut self, t: &Value, conversation_id: &str) -> Result<(), String> {
        let id = t["id"].as_str().unwrap_or_default().to_string();
        if self.db(|db| cursor(db, &id))?.is_some_and(|c| c.2) {
            return Ok(());
        }
        let mut all: Vec<Value> = Vec::new();
        let mut before: Option<String> = None;
        loop {
            let route = format!("/channels/{id}/messages?limit={PAGE}{}", before.as_ref().map(|b| format!("&before={b}")).unwrap_or_default());
            let page: Vec<Value> = match self.get(&route) {
                Ok(v) => v.as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    eprintln!("[DiscordBridge] thread \"{}\": {e}", t["name"].as_str().unwrap_or_default());
                    return Ok(());
                }
            };
            all.extend(page.iter().cloned());
            if page.len() < PAGE {
                break;
            }
            before = oldest(&page).map(String::from);
        }
        all.sort_by_key(|m| super::adapter::created_ms(m["id"].as_str().unwrap_or_default()));
        let mut kept = Vec::new();
        for m in &all {
            if !self.db(|db| Ok(super::db::excluded(db, "discord", m["author"]["id"].as_str().unwrap_or_default())))? {
                kept.push(dce(&self.guild, m));
            }
        }
        self.db(|db| remember(db, &all, conversation_id))?;
        let files = self.assets(&kept);
        let name = clip(Some(&t["name"]), 80).unwrap_or_else(|| format!("thread-{id}"));
        let notice = self.notices.get(&id).cloned();
        self.import.thread_messages(&mut self.rows, &Assets::Cdn(&files), &id, &name, conversation_id, &kept, notice)?;
        self.db(|db| save_cursor(db, &id, &imported_id("thread", &id), None, true))
    }

    /// The `try` of `copyGuild`: every channel's history, then the threads, names and pictures, and emoji.
    fn body(&mut self, plans: &[Channel], channels: &[Value], started_by: &str, media: &Media) -> Result<(), String> {
        for (i, p) in plans.iter().enumerate() {
            if self.stopped() {
                return Ok(());
            }
            self.import.progress.current_channel = Some(p.name.clone());
            self.report();
            let counted = |p: &Progress| p.messages_imported + p.messages_already_there;
            let before = counted(&self.import.progress);
            let target = p.gryt_channel_id.clone().unwrap_or_else(|| imported_id("channel", &p.id));
            if channels.iter().any(|c| c["id"].as_str() == Some(&p.id) && c["type"].as_i64().is_some_and(|t| TEXT_BASED.contains(&t))) {
                self.history(&p.id, &target)?;
            }
            if self.stopped() {
                return Ok(());
            }
            let n = counted(&self.import.progress) - before;
            if let Some(row) = self.import.progress.channels.as_mut().and_then(|c| c.get_mut(i)) {
                (row.1, row.2) = (n, true);
            }
            self.import.progress.channels_done += 1;
        }

        let mut threads = Vec::new();
        for t in self.threads(channels) {
            let parent = t["parent_id"].as_str().unwrap_or_default().to_string();
            if let Some(target) = self.db(|db| super::db::gryt_channel_for(db, &parent, &imported_id("channel", &parent)))? {
                threads.push((t, target));
            }
        }
        self.import.progress.channels_total += threads.len() as i64;
        for (t, parent) in &threads {
            if self.stopped() {
                return Ok(());
            }
            self.import.progress.current_channel = t["name"].as_str().map(String::from);
            self.report();
            self.thread(t, parent)?;
            self.import.progress.channels_done += 1;
        }

        let authors: Vec<String> = self.db(super::db::authors)?.into_iter().map(|a| a.0).collect();
        let gid = self.guild.id().to_string();
        self.rt.block_on(super::presence::ensure_members(&gid));
        if let Some(g) = super::bridge::cached_guild(&gid) {
            self.guild = g;
        }
        self.profiles(&authors);

        let emojis = self.get(&format!("/guilds/{gid}/emojis"))?;
        for e in emojis.as_array().into_iter().flatten() {
            let Some(name) = emoji_name(Some(&e["name"])) else { continue };
            let url = format!("https://cdn.discordapp.com/emojis/{}.png", e["id"].as_str().unwrap_or_default());
            let files = self.rt.block_on(Cdn::fetch(self.tmp.join(crate::db::members::random_uuid()), self.max, [url.clone()]));
            if let Some((path, _)) = files.resolve(&url)
                && media.queue_emoji(&name, &path, started_by)
            {
                self.import.progress.emojis_queued += 1;
            }
        }
        Ok(())
    }

    /// `refreshDiscordProfiles`: copied messages take the name and picture their author has on Discord now.
    fn profiles(&mut self, authors: &[String]) {
        let gid = self.guild.id().to_string();
        let members: Vec<Value> = self.guild.members.iter().filter(|(id, m)| authors.contains(id) && m["user"]["bot"] != true).map(|(_, m)| m.clone()).collect();
        for m in members {
            let id = m["user"]["id"].as_str().unwrap_or_default().to_string();
            let url = super::presence::avatar_url(&gid, &m, 128);
            let files = self.rt.block_on(Cdn::fetch(self.tmp.join(crate::db::members::random_uuid()), self.max, [url.clone()]));
            let avatar = self.rows.avatar(&mut self.import.progress, &url, &id, &Assets::Cdn(&files));
            let done = self.db(|db| db.execute("UPDATE messages SET sender_display_name = ?, sender_avatar_file_id = COALESCE(?, sender_avatar_file_id) WHERE sender_server_id = ?", rusqlite::params![super::presence::display_name(&m), avatar, format!("discord:{id}")]));
            if let Err(e) = done {
                eprintln!("[DiscordBridge] names and pictures: {e}");
            }
        }
    }
}

/// `takeDiscordIdentity`: the Discord server's name, and its icon sized like an uploaded one.
fn take_identity(state: &State, rt: &Handle, guild: &Guild, tmp: &std::path::Path, max: u64) -> rusqlite::Result<()> {
    let Some(db) = &state.db else { return Ok(()) };
    let previous = crate::db::members::server_config(&db.lock().unwrap())?.and_then(|c| c.icon_url);
    // discord.js's `iconURL({ extension: "png" })` still gives a GIF for an animated icon.
    let icon = guild.info.get("icon").and_then(Value::as_str).map(|h| format!("https://cdn.discordapp.com/icons/{}/{h}.{}?size=256", guild.id(), if h.starts_with("a_") { "gif" } else { "png" }));
    let mut key = None;
    if let Some(url) = icon {
        let files = rt.block_on(Cdn::fetch(tmp.join(crate::db::members::random_uuid()), max, [url.clone()]));
        if let Some((path, _)) = files.resolve(&url) {
            let k = format!("server-icons/discord-bridge/{}.avif", crate::db::members::random_uuid());
            let stored = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| crate::picture::server_icon(&b, false)).and_then(|body| crate::upload_post::put_bytes(&state.cfg.data_dir, &k, &body, "image/avif").map_err(|e| e.to_string()));
            match stored {
                Ok(()) => key = Some(k),
                Err(e) => eprintln!("[DiscordBridge] couldn't store the Discord icon {e}"),
            }
        }
    }
    let db = db.lock().unwrap();
    crate::db::members::create_server_config_if_not_exists(&db, crate::time::now_ms())?;
    let name = guild.info.get("name").and_then(Value::as_str).unwrap_or_default();
    db.execute(
        "UPDATE server_config SET updated_at = ?, display_name = ?, icon_url = COALESCE(?, icon_url), is_configured = 1 WHERE id = ?",
        rusqlite::params![crate::time::iso_now(), crate::js::slice(name, 100), key, crate::db::members::SERVER_CONFIG_ID],
    )?;
    if let (Some(k), Some(prev)) = (&key, previous.filter(|p| !p.is_empty()))
        && prev != *k
    {
        drop(crate::storage::remove(&state.cfg.data_dir, &prev));
    }
    Ok(())
}

/// `copyGuild`, on a blocking thread: REST calls wait on the runtime.
fn copy_guild(state: &State, rest: Rest, guild: Guild, started_by: &str, media: &Media, identity: bool) -> Result<Progress, String> {
    let rt = Handle::current();
    let db = state.db.as_ref().ok_or("no database")?;
    let max = super::live::upload_max(&db.lock().unwrap());
    let gid = guild.id().to_string();
    let tmp = state.cfg.data_dir.join("tmp").join("discord-bridge");
    if identity && let Err(e) = take_identity(state, &rt, &guild, &tmp, max) {
        eprintln!("[DiscordBridge] name and icon: {e}");
    }
    match rt.block_on(rest.get(&format!("/guilds/{gid}/roles"))) {
        Ok(roles) => drop(super::roles::import(&db.lock().unwrap(), &gid, &roles)),
        Err(e) => eprintln!("[DiscordBridge] roles: {}", e.message),
    }
    let mut channels: Vec<Value> = rt.block_on(rest.get(&format!("/guilds/{gid}/channels"))).map_err(|e| e.message)?.as_array().cloned().unwrap_or_default();
    let mut plans = Vec::new();
    for mut p in plan(&mut channels) {
        let target = super::db::gryt_channel_for(&db.lock().unwrap(), &p.id, &imported_id("channel", &p.id)).map_err(|e| e.to_string())?;
        if let Some(t) = target {
            p.gryt_channel_id = Some(t);
            plans.push(p);
        }
    }
    let mut report = |_: &Progress, _: &[String]| {};
    let mut import = Import::live(state, &mut report);
    import.names = plans.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    import.progress.channels_total = plans.len() as i64;
    import.progress.channels = Some(plans.iter().map(|p| (p.name.clone(), 0, false)).collect());
    create_channels(&db.lock().unwrap(), &plans).map_err(|e| e.to_string())?;
    crate::details::broadcast_ui_update(state);
    let mut run = Run { state, rt, rest, guild, import, rows: RowBuilder::new(media), tmp, max, notices: HashMap::new() };
    let result = run.body(&plans, &channels, started_by, media);
    run.import.progress.current_channel = None;
    run.report();
    let _ = std::fs::remove_dir_all(&run.tmp);
    crate::details::broadcast_ui_update(state);
    result.map(|()| run.import.progress.clone())
}

/// `runCopy`: once at a time; a copy cut off by a restart is picked up when the bot is back in its server.
pub(crate) fn run(state: &Arc<State>) {
    let Some(db) = &state.db else { return };
    let Some(b) = super::db::get(&db.lock().unwrap()).ok().flatten() else { return };
    let guild = b.guild_id.as_deref().and_then(super::bridge::cached_guild);
    let (Some(guild), Some(started_by), true) = (guild, b.copy_started_by.clone(), b.copy_status == "running") else { return };
    if COPYING.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = state.clone();
    let rest = Rest::new(&b.bot_token);
    tokio::task::spawn_blocking(move || {
        let media = if state.cfg.uploads_disabled { Media::Off } else { Media::Uploads(state.clone()) };
        let result = copy_guild(&state, rest, guild, &started_by, &media, b.copy_identity);
        if let Some(db) = &state.db {
            let db = db.lock().unwrap();
            let patch: Vec<(&str, rusqlite::types::Value)> = match result {
                Ok(p) if super::db::get(&db).ok().flatten().is_some_and(|b| b.copy_status == "running") => vec![("copy_status", "done".to_string().into()), ("copy_progress", p.json().to_string().into()), ("copy_identity", 0.into())],
                Ok(_) => Vec::new(),
                Err(e) => {
                    eprintln!("[DiscordBridge] copy failed {e}");
                    vec![("copy_status", "failed".to_string().into())]
                }
            };
            if let Err(e) = super::db::update(&db, &patch) {
                eprintln!("[DiscordBridge] {e}");
            }
        }
        COPYING.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn plans_in_position_order_with_categories() {
        let mut c = vec![
            json!({ "id": "3", "type": 2, "name": "Voice", "position": 2, "topic": "x" }),
            json!({ "id": "1", "type": 4, "name": "Cat", "position": 0 }),
            json!({ "id": "2", "type": 0, "name": "  ", "position": 1, "parent_id": "1", "topic": " t " }),
            json!({ "id": "4", "type": 15, "name": "forum", "position": 1, "parent_id": "9" }),
        ];
        let p = super::plan(&mut c);
        let got: Vec<_> = p.iter().map(|p| (p.id.as_str(), p.name.as_str(), p.kind, p.topic.as_deref(), p.category_name.as_deref())).collect();
        // Each is first among its own siblings, so the fetched order stands.
        assert_eq!(got, [("3", "Voice", "voice", None, None), ("2", "channel-2", "text", Some("t"), Some("Cat")), ("4", "forum", "forum", None, None)]);
        assert_eq!(c[1]["id"], "1");
    }
}
