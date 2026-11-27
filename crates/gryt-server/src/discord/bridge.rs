//! `discord/bridge.ts`: the bot's login, the one Discord server it keeps, and its status.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use super::cache::{Cache, Guild};
use super::gateway::{self, Event, Gateway};
use super::rest::Rest;
use crate::http::State;

/// Read, write with each member's name and picture, mirror pins, reactions and threads, and
/// voice both ways. Not Administrator.
pub(crate) const PERMISSIONS: u64 = 2_252_109_591_473_216;

pub(crate) fn invite_url(application_id: &str) -> String {
    format!("https://discord.com/oauth2/authorize?client_id={application_id}&scope=bot+applications.commands&permissions={PERMISSIONS}")
}

struct Running {
    _gateway: Option<Gateway>,
    rest: Rest,
    cache: Arc<Mutex<Cache>>,
    task: tokio::task::JoinHandle<()>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
/// Member list requests waiting for their last chunk, by nonce.
static WAITING: Mutex<Vec<(String, tokio::sync::oneshot::Sender<()>)>> = Mutex::new(Vec::new());

/// `guild.members.fetch({ withPresences: true })`: every member, through the gateway. False
/// when the bot isn't connected or Discord didn't finish within two minutes.
pub(crate) async fn fetch_members(guild_id: &str) -> bool {
    let nonce = crate::db::members::random_uuid().replace('-', "")[..16].to_string();
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let running = RUNNING.lock().unwrap();
        let Some(gw) = running.as_ref().and_then(|r| r._gateway.as_ref()) else { return false };
        WAITING.lock().unwrap().push((nonce.clone(), tx));
        gw.send(serde_json::json!({ "op": 8, "d": { "guild_id": guild_id, "query": "", "limit": 0, "presences": true, "nonce": nonce } }));
    }
    let done = matches!(tokio::time::timeout(Duration::from_secs(120), rx).await, Ok(Ok(())));
    WAITING.lock().unwrap().retain(|(n, _)| *n != nonce);
    done
}

/// An op on the main gateway, such as joining a voice channel; dropped while it isn't connected.
pub(crate) fn send_gateway(op: Value) {
    if let Some(gw) = RUNNING.lock().unwrap().as_ref().and_then(|r| r._gateway.as_ref()) {
        gw.send(op);
    }
}

/// `bridgeClient()`: the running bot's REST client and cache.
pub(crate) fn client() -> Option<(Rest, Arc<Mutex<Cache>>)> {
    RUNNING.lock().unwrap().as_ref().map(|r| (r.rest.clone(), r.cache.clone()))
}

/// A guild the running bot is in, from its cache.
pub(crate) fn cached_guild(id: &str) -> Option<Guild> {
    RUNNING.lock().unwrap().as_ref()?.cache.lock().unwrap().guild(id).cloned()
}

fn set_status(state: &State, status: &str, guild: Option<Option<&Guild>>) {
    let Some(db) = &state.db else { return };
    let mut patch = vec![("status", super::db::text(Some(status)))];
    if let Some(g) = guild {
        patch.push(("guild_id", super::db::text(g.map(Guild::id))));
        patch.push(("guild_name", super::db::text(g.and_then(Guild::name))));
    }
    if let Err(e) = super::db::update(&db.lock().unwrap(), &patch) {
        eprintln!("[DiscordBridge] status write failed {e}");
    }
}

/// The application id a token belongs to, or none when Discord refuses it.
pub(crate) async fn application_for(token: &str) -> Option<String> {
    Rest::new(token).get("/applications/@me").await.ok()?["id"].as_str().map(String::from)
}

/// The Gryt server an app's description says it belongs to: ` (gryt:<uuid>)`.
fn claim_in(description: &str) -> Option<(usize, usize, &str)> {
    let at = description.find("(gryt:")?;
    let id = description.get(at + 6..at + 42)?;
    let ok = id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase() || b == b'-') && description[at + 42..].starts_with(')');
    if !ok {
        return claim_in(&description[at + 1..]).map(|(s, e, id)| (s + at + 1, e + at + 1, id));
    }
    let start = description[..at].trim_end_matches(crate::js::is_space).len();
    Some((start, at + 43, id))
}

/// One app per Gryt server, claimed in its description, the one place every server using the
/// token can read.
pub(crate) async fn claim(token: &str, claim_id: &str) -> Result<bool, super::rest::RestError> {
    let rest = Rest::new(token);
    let app = rest.get("/applications/@me").await?;
    let description = app["description"].as_str().unwrap_or_default();
    match claim_in(description).map(|c| c.2) {
        Some(current) if current != claim_id => return Ok(false),
        Some(_) => return Ok(true),
        None => {}
    }
    let next = crate::js::trim(&format!("{} (gryt:{claim_id})", crate::js::slice(description, 340))).to_string();
    if let Err(e) = rest.call("PATCH", "/applications/@me", Some(&serde_json::json!({ "description": next }))).await {
        eprintln!("[DiscordBridge] couldn't write the claim {e}");
    }
    Ok(true)
}

/// Unlinking hands the app back, so another Gryt server can use it.
pub(crate) async fn release(token: &str, claim_id: Option<&str>) -> Result<(), super::rest::RestError> {
    let Some(claim_id) = claim_id else { return Ok(()) };
    let rest = Rest::new(token);
    let app = rest.get("/applications/@me").await?;
    let description = app["description"].as_str().unwrap_or_default();
    let Some((start, end, current)) = claim_in(description) else { return Ok(()) };
    if current != claim_id {
        return Ok(());
    }
    let next = crate::js::trim(&format!("{}{}", &description[..start], &description[end..])).to_string();
    rest.call("PATCH", "/applications/@me", Some(&serde_json::json!({ "description": next }))).await.map(drop)
}

/// `settleGuild`: the first guild the bot is in stays, any other is left.
async fn settle(state: &Arc<State>, rest: &Rest, cache: &Arc<Mutex<Cache>>) {
    let linked = state.db.as_ref().and_then(|d| super::db::get(&d.lock().unwrap()).ok().flatten()).and_then(|b| b.guild_id);
    let guilds: Vec<Guild> = cache.lock().unwrap().guilds().into_iter().cloned().collect();
    let keep = guilds.iter().find(|g| Some(g.id()) == linked.as_deref()).or(if linked.is_some() { None } else { guilds.first() });
    for g in &guilds {
        if Some(g.id()) != keep.map(Guild::id)
            && let Err(e) = rest.call("DELETE", &format!("/users/@me/guilds/{}", g.id()), None).await
        {
            eprintln!("[DiscordBridge] couldn't leave {} {e}", g.id());
        }
    }
    match keep {
        Some(g) => {
            set_status(state, "linked", Some(Some(g)));
            let app = state.db.as_ref().and_then(|d| super::db::get(&d.lock().unwrap()).ok().flatten()).map(|b| b.application_id).unwrap_or_default();
            super::commands::register(rest, &app, g.id()).await;
            super::copy::run(state);
        }
        None => set_status(state, if linked.is_some() { "removed" } else { "waiting_for_invite" }, None),
    }
}

/// How long discord.js waits for the guilds READY lists before it calls itself ready anyway.
const GUILD_WAIT: Duration = Duration::from_secs(15);

async fn run(state: Arc<State>, token: String, cache: Arc<Mutex<Cache>>) {
    let rest = Rest::new(&token);
    let url = match super::gateway_url(&rest).await {
        Ok(u) => u,
        Err(e) => {
            set_status(&state, if e.message.to_lowercase().contains("intent") { "intents_missing" } else { "token_invalid" }, None);
            return eprintln!("[DiscordBridge] login failed: {e}");
        }
    };
    let (gw, mut events) = gateway::connect(&token, super::INTENTS, url);
    if let Some(r) = RUNNING.lock().unwrap().as_mut() {
        r._gateway = Some(gw);
    }
    let (mut ready, mut pending) = (false, HashSet::new());
    let mut deadline = tokio::time::Instant::now() + GUILD_WAIT;
    // Gryt members joining or leaving voice don't reach the bot, so it looks every few seconds.
    let mut look = tokio::time::interval_at(tokio::time::Instant::now() + Duration::from_secs(3), Duration::from_secs(3));
    loop {
        let next = tokio::select! {
            e = events.recv() => e,
            _ = look.tick() => {
                super::voice::reconcile(&state);
                continue;
            }
            _ = tokio::time::sleep_until(deadline), if !ready => {
                ready = true;
                settle(&state, &rest, &cache).await;
                super::voice::reconcile(&state);
                continue;
            }
        };
        let Some(event) = next else { return };
        let (t, d) = match event {
            Event::Dispatch(t, d) => (t, d),
            Event::Fatal(code) => {
                set_status(&state, if code == 4013 || code == 4014 { "intents_missing" } else { "token_invalid" }, None);
                return eprintln!("[DiscordBridge] gateway closed with {code}");
            }
        };
        let before = cache.lock().unwrap().apply(&t, &d);
        if t == "VOICE_STATE_UPDATE" || t == "VOICE_SERVER_UPDATE" {
            let bot = cache.lock().unwrap().user.as_ref().and_then(|u| u["id"].as_str().map(String::from));
            super::voice::voice_update(&state, &t, &d, bot.as_deref());
            if t == "VOICE_STATE_UPDATE" {
                super::voice::reconcile(&state);
            }
        }
        match t.as_str() {
            "MESSAGE_CREATE" => {
                let (state, cache) = (state.clone(), cache.clone());
                tokio::spawn(async move { super::live::created(&state, &cache, &d).await });
            }
            "MESSAGE_UPDATE" => {
                let (state, rest, cache) = (state.clone(), rest.clone(), cache.clone());
                tokio::spawn(async move { super::live::updated(&state, &rest, &cache, before, &d).await });
            }
            "MESSAGE_DELETE" => {
                if let Err(e) = super::live::deleted(&state, &cache, before, &d) {
                    eprintln!("[DiscordBridge] delete failed {e}");
                }
            }
            "MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE" => {
                if let Err(e) = super::live::reacted(&state, &cache, &d, t == "MESSAGE_REACTION_ADD") {
                    eprintln!("[DiscordBridge] reaction failed {e}");
                }
            }
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "CHANNEL_DELETE" => {
                if let Err(e) = super::live::layout(&state, &cache, &t, &d, before.as_ref()) {
                    eprintln!("[DiscordBridge] channel change failed {e}");
                }
            }
            "READY" => {
                pending = d["guilds"].as_array().into_iter().flatten().filter_map(|g| g["id"].as_str().map(String::from)).collect();
                deadline = tokio::time::Instant::now() + GUILD_WAIT;
                if pending.is_empty() {
                    ready = true;
                    settle(&state, &rest, &cache).await;
                    super::voice::reconcile(&state);
                }
            }
            "GUILD_CREATE" if !ready => {
                pending.remove(d["id"].as_str().unwrap_or_default());
                if pending.is_empty() {
                    ready = true;
                    settle(&state, &rest, &cache).await;
                    super::voice::reconcile(&state);
                }
            }
            "GUILD_CREATE" => settle(&state, &rest, &cache).await,
            // As discord.js reads it: a chunk under 1000 members is the last one.
            "GUILD_MEMBERS_CHUNK" if d["members"].as_array().map_or(0, Vec::len) < 1000 || d["chunk_index"].as_i64().unwrap_or(0) + 1 >= d["chunk_count"].as_i64().unwrap_or(1) => {
                let nonce = d["nonce"].as_str().unwrap_or_default();
                let mut waiting = WAITING.lock().unwrap();
                if let Some(i) = waiting.iter().position(|(n, _)| n == nonce) {
                    let _ = waiting.remove(i).1.send(());
                }
            }
            // discord.js only reports a member update for a member it had, when something changed.
            "GUILD_MEMBER_UPDATE" if before.is_none() || before.as_ref() == cache.lock().unwrap().guild(d["guild_id"].as_str().unwrap_or_default()).and_then(|g| g.members.get(d["user"]["id"].as_str().unwrap_or_default())) => {}
            "PRESENCE_UPDATE" | "GUILD_MEMBER_ADD" | "GUILD_MEMBER_REMOVE" | "GUILD_MEMBER_UPDATE" => {
                let linked = state.db.as_ref().and_then(|db| super::db::get(&db.lock().unwrap()).ok().flatten()).and_then(|b| b.guild_id);
                if linked.is_some() && linked.as_deref() == d["guild_id"].as_str() {
                    super::presence::nudge(&state);
                }
                if t == "GUILD_MEMBER_UPDATE" {
                    let (state, d) = (state.clone(), d.clone());
                    tokio::spawn(async move { super::live::profile(&state, before, &d).await });
                }
            }
            "INTERACTION_CREATE" => {
                let (state, rest) = (state.clone(), rest.clone());
                tokio::spawn(async move { super::commands::interaction(&state, &rest, &d).await });
            }
            "GUILD_DELETE" if d["unavailable"] != Value::Bool(true) => {
                let linked = state.db.as_ref().and_then(|db| super::db::get(&db.lock().unwrap()).ok().flatten()).and_then(|b| b.guild_id);
                if linked.as_deref() == d["id"].as_str() {
                    set_status(&state, "removed", None);
                }
            }
            _ => {}
        }
    }
}

/// `startDiscordBridge`: whatever ran stops first; nothing starts without a saved app.
pub(crate) fn start(state: &Arc<State>) {
    stop(state);
    let Some(db) = &state.db else { return };
    let Some(config) = super::db::get(&db.lock().unwrap()).ok().flatten() else { return };
    set_status(state, "connecting", None);
    let cache = Arc::new(Mutex::new(Cache::default()));
    let rest = Rest::new(&config.bot_token);
    let task = tokio::spawn(run(state.clone(), config.bot_token, cache.clone()));
    *RUNNING.lock().unwrap() = Some(Running { _gateway: None, rest, cache, task });
}

pub(crate) fn stop(state: &State) {
    super::voice::stop(state);
    if let Some(r) = RUNNING.lock().unwrap().take() {
        r.task.abort();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn claims_read_as_the_ts_regex_does() {
        let id = "0f0e9a57-2c1b-4e8f-9a61-7d2b5e4c1f08";
        let d = format!("My bot  (gryt:{id}) more");
        let (s, e, got) = super::claim_in(&d).unwrap();
        assert_eq!((got, &d[..s], &d[e..]), (id, "My bot", " more"));
        assert!(super::claim_in("(gryt:0F0E9A57-2c1b-4e8f-9a61-7d2b5e4c1f08)").is_none());
        assert_eq!(super::claim_in(&format!("(gryt:x) (gryt:{id})")).map(|c| c.2), Some(id));
        assert!(super::invite_url("12").ends_with("client_id=12&scope=bot+applications.commands&permissions=2252109591473216"));
    }
}
