use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use hmac::{Hmac, Mac};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value, json};

use crate::auth::identity::{BOT_SUB_PREFIX, tier_of};
use crate::db::{members, roles};
use crate::details::public_client_list;
use crate::http::{Client, State};
use crate::lock::Mutex;
use crate::permissions;
use crate::socket::Conn;

pub const COLORS: &[&str] = &[
    "yellow", "amber", "orange", "tomato", "red", "ruby", "red", "pink", "plum", "purple", "violet", "iris", "indigo",
    "blue", "cyan", "teal", "jade", "green", "grass", "lime", "mint", "sky",
];

pub fn random_color() -> &'static str {
    let mut b = [0u8; 4];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
    COLORS[u32::from_le_bytes(b) as usize % COLORS.len()]
}

fn fingerprint(secret: &str, gryt_user_id: &str) -> String {
    let mut m = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    m.update(gryt_user_id.as_bytes());
    crate::auth::jws::b64url(&m.finalize().into_bytes())
}

fn joined(c: &Client) -> bool {
    c.server_user_id.as_deref().is_some_and(|s| !s.is_empty() && !s.starts_with("temp_"))
}

fn roles_by_member(db: &Connection) -> rusqlite::Result<HashMap<String, Vec<String>>> {
    let rank: HashMap<String, i64> = roles::list_role_definitions(db)?.into_iter().map(|d| (d.role_id, d.rank)).collect();
    let mut by: HashMap<String, Vec<String>> = HashMap::new();
    for (sid, role) in members::all_member_roles(db)? {
        by.entry(sid).or_default().push(role);
    }
    for held in by.values_mut() {
        held.sort_by_key(|r| std::cmp::Reverse(rank.get(r).copied().unwrap_or(-1)));
    }
    Ok(by)
}

pub(crate) fn build_member_list(db: &Connection, clients: &HashMap<String, Client>, stash: &HashMap<String, crate::voice::Stash>, cfg: &crate::config::Config) -> rusqlite::Result<Vec<Value>> {
    let secret = cfg.member_secret.as_str();
    let users = members::all_users(db)?;
    let roles = roles_by_member(db)?;
    let mut files: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for id in users.iter().flat_map(|u| [u.avatar_file_id.as_ref(), u.banner_file_id.as_ref()]).flatten() {
        let row = db.query_row("SELECT mime, dominant_color FROM files WHERE file_id = ?", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some(r) = row {
            files.insert(id.clone(), r);
        }
    }
    let is_video = |id: Option<&String>| id.and_then(|i| files.get(i)).and_then(|f| f.0.as_deref()).is_some_and(|m| m.starts_with("video/"));
    let banner_shown: HashSet<&str> = users
        .iter()
        .filter(|u| u.banner_file_id.is_some() && u.is_active)
        .filter(|u| permissions::effective_standing(db, &u.server_user_id, Some(&u.gryt_user_id)).has("upload_banner_image"))
        .map(|u| u.server_user_id.as_str())
        .collect();

    let rank = |c: &Client| if c.voice.has_joined_channel { 2 } else if c.voice.is_afk { 0 } else { 1 };
    let mut ordered: Vec<&Client> = clients.values().filter(|c| joined(c)).collect();
    ordered.sort_by_key(|c| c.seq);
    let mut online: HashMap<&str, &Client> = HashMap::new();
    for c in ordered {
        let sid = c.server_user_id.as_deref().unwrap();
        if online.get(sid).is_none_or(|e| rank(c) > rank(e)) {
            online.insert(sid, c);
        }
    }

    Ok(users
        .iter()
        .filter(|u| u.is_active && !cfg.is_browser(&u.gryt_user_id))
        .map(|u| {
            let on = online.get(u.server_user_id.as_str()).copied();
            let stashed = if on.is_some() { None } else { stash.get(&u.server_user_id) };
            let status = match on {
                Some(c) if c.voice.is_afk => "afk",
                Some(c) if c.voice.has_joined_channel => "in_voice",
                Some(_) => "online",
                None if stashed.is_some() => "in_voice",
                None => "offline",
            };
            let shown = banner_shown.contains(u.server_user_id.as_str());
            let held = roles.get(&u.server_user_id).cloned().unwrap_or_default();
            let mut m = Map::new();
            let mut put = |k: &str, v: Value| {
                m.insert(k.into(), v);
            };
            put("serverUserId", u.server_user_id.clone().into());
            put("nickname", u.nickname.clone().into());
            put("identityTier", tier_of(&u.gryt_user_id).as_str().into());
            put("identityFingerprint", fingerprint(secret, &u.gryt_user_id).into());
            put("dmKeyBinding", u.dm_key_binding.clone().into());
            put("personKeyBinding", u.person_key_binding.clone().into());
            put("avatarFileId", u.avatar_file_id.clone().into());
            put("avatarColor", u.avatar_file_id.as_ref().and_then(|i| files.get(i)).and_then(|f| f.1.clone()).into());
            put("bannerFileId", if shown { u.banner_file_id.clone().into() } else { Value::Null });
            put("avatarVideo", is_video(u.avatar_file_id.as_ref()).into());
            put("bannerVideo", (shown && is_video(u.banner_file_id.as_ref())).into());
            put("avatarWorn", u.avatar_worn.clone().into());
            for (k, v) in crate::card::fields(u.card_style.as_deref(), u.bio.as_deref(), u.pronouns.as_deref(), u.status_line.as_deref()).as_object().unwrap() {
                put(k, v.clone());
            }
            put("role", held.first().cloned().unwrap_or("member".into()).into());
            put("roles", json!(held));
            put("isBot", u.gryt_user_id.starts_with(BOT_SUB_PREFIX).into());
            put("status", status.into());
            put("lastSeen", u.last_seen.clone().into());
            put("createdAt", u.created_at.clone().into());
            put("nicknameChangeCount", u.nickname_change_count.into());
            put("nicknameChangedAt", u.nickname_changed_at.clone().into());
            if let Some(a) = on.and_then(|c| c.activity.clone()) {
                put("activity", a.into());
            }
            if let Some(r) = on.and_then(|c| c.rich_activity.clone()) {
                put("richActivity", r);
            }
            let mut v = on.map(|c| c.voice.clone()).unwrap_or_default();
            if let Some(h) = stashed {
                v.is_muted = h.is_muted;
                v.is_deafened = h.is_deafened;
                v.voice_channel_id = h.voice_channel_id().into();
                v.stream_id = h.stream_id().into();
            }
            put("isMuted", v.is_muted.into());
            put("isDeafened", v.is_deafened.into());
            put("isServerMuted", on.is_some_and(|c| c.is_server_muted).into());
            put("isServerDeafened", on.is_some_and(|c| c.is_server_deafened).into());
            put("color", on.map_or("#666666", |c| c.color).into());
            put("isConnectedToVoice", (v.is_connected_to_voice || stashed.is_some()).into());
            put("hasJoinedChannel", (v.has_joined_channel || stashed.is_some()).into());
            put("voiceChannelId", if v.voice_channel_id.starts_with("dm_") { "" } else { v.voice_channel_id.as_str() }.into());
            put("streamID", v.stream_id.clone().into());
            Value::Object(m)
        })
        .collect())
}

// What each member looks like to the others, to tell who has changed.
fn shown(members: &[Value]) -> HashMap<String, String> {
    const KEYS: &[&str] = &[
        "serverUserId", "nickname", "identityFingerprint", "dmKeyBinding", "personKeyBinding", "nicknameChangedAt", "avatarFileId",
        "avatarColor", "bannerFileId", "avatarVideo", "bannerVideo", "avatarWorn", "cardStyle", "bio", "pronouns", "statusLine", "role",
        "isBot", "status", "activity", "richActivity", "isConnectedToVoice", "streamID", "hasJoinedChannel", "voiceChannelId", "isMuted",
        "isDeafened", "isServerMuted", "isServerDeafened",
    ];
    let look = |m: &Value| Value::from(KEYS.iter().filter_map(|k| m.get(*k).map(|v| (k.to_string(), v.clone()))).collect::<Map<_, _>>()).to_string();
    members.iter().map(|m| (m["serverUserId"].as_str().unwrap_or("").to_string(), look(m))).collect()
}

fn scoped_in_use(db: &Connection, rooms: impl Iterator<Item = String>) -> bool {
    let scoped = permissions::scoped_channel_ids(db);
    scoped.is_none() || rooms.into_iter().any(|r| scoped.as_ref().is_some_and(|s| s.contains(&r)))
}

fn sockets(state: &State) -> Vec<Conn> {
    state.sockets.lock().unwrap().values().cloned().collect()
}

pub(crate) fn call_participants(state: &State) {
    let (mut clients, starts) = {
        let all = state.clients.lock().unwrap();
        (all.values().cloned().collect::<Vec<Client>>(), crate::voice_sessions::starts(state, &all))
    };
    let now = crate::time::now_ms();
    clients.sort_by_key(|c| c.seq);
    let mut by_room: Vec<(String, std::collections::BTreeSet<String>)> = Vec::new();
    for c in &clients {
        let room = &c.voice.voice_channel_id;
        let Some(sid) = c.server_user_id.as_ref().filter(|s| !s.is_empty() && !s.starts_with("temp_")) else { continue };
        if !room.starts_with("dm_") || !c.voice.has_joined_channel {
            continue;
        }
        match by_room.iter_mut().find(|(r, _)| r == room) {
            Some((_, m)) => {
                m.insert(sid.clone());
            }
            None => by_room.push((room.clone(), [sid.clone()].into())),
        }
    }
    let mut tell = Vec::new();
    {
        let mut seen = state.last_call_members.lock().unwrap();
        for (room, members) in &by_room {
            let ids: Vec<&String> = members.iter().collect();
            let key = ids.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",");
            if seen.get(room) == Some(&key) {
                continue;
            }
            seen.insert(room.clone(), key);
            let payload = json!({ "conversation_id": room, "server_user_ids": ids, "session_ms": crate::voice_sessions::elapsed(&starts, room, now) });
            let name = format!("voice:{}:{room}", state.cfg.server_id);
            let rooms = state.rooms.lock().unwrap();
            let mut in_room: Vec<Conn> = sockets(state).into_iter().filter(|c| rooms.get(&c.id).is_some_and(|r| r.contains(&name))).collect();
            drop(rooms);
            in_room.sort_by_key(|c| c.seq);
            for c in in_room {
                c.emit("voice:call:members", payload.clone());
            }
            tell.push((room.clone(), members.iter().cloned().collect::<Vec<_>>()));
        }
        let ended: Vec<String> = seen.keys().filter(|r| !by_room.iter().any(|(b, _)| b == *r)).cloned().collect();
        for room in ended {
            seen.remove(&room);
            tell.push((room, Vec::new()));
        }
    }
    let Some(db) = &state.db else { return };
    for (room, in_call) in tell {
        let Ok(members) = crate::dm::member_ids(&db.lock().unwrap(), &room) else { continue };
        let payload = json!({ "conversation_id": room, "server_user_ids": in_call, "session_ms": crate::voice_sessions::elapsed(&starts, &room, now) });
        let mut targets: Vec<Conn> = {
            let clients = state.clients.lock().unwrap();
            sockets(state)
                .into_iter()
                .filter(|c| clients.get(&c.id).and_then(|c| c.server_user_id.as_ref()).is_some_and(|s| !in_call.contains(s) && members.contains(s)))
                .collect()
        };
        targets.sort_by_key(|c| c.seq);
        for c in targets {
            c.emit("voice:call:members", payload.clone());
        }
    }
}

#[derive(Default)]
pub(crate) struct Paced {
    last: Option<Instant>,
    waiting: bool,
}

// The first change goes out at once, and what follows within `every` goes out together.
fn paced(state: &State, of: fn(&State) -> &Mutex<Paced>, every: Duration, send: fn(&State)) {
    let mut p = of(state).lock().unwrap();
    if p.waiting {
        return;
    }
    let left = p.last.map_or(Duration::ZERO, |at| every.saturating_sub(at.elapsed()));
    let later = state.this.get().cloned().zip(tokio::runtime::Handle::try_current().ok());
    let Some((weak, rt)) = later.filter(|_| !left.is_zero()) else {
        p.last = Some(Instant::now());
        drop(p);
        return send(state);
    };
    p.waiting = true;
    drop(p);
    rt.spawn(async move {
        tokio::time::sleep(left).await;
        let Some(state) = weak.upgrade() else { return };
        *of(&state).lock().unwrap() = Paced { last: Some(Instant::now()), waiting: false };
        send(&state);
    });
}

pub(crate) fn broadcast_member_list(state: &State) {
    call_participants(state);
    paced(state, |s| &s.members_paced, Duration::from_millis(200), send_member_list);
}

fn send_member_list(state: &State) {
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let clients = state.clients.lock().unwrap();
    let list = match build_member_list(&db, &clients, &state.stash.lock().unwrap(), &state.cfg) {
        Ok(l) => l,
        Err(e) => return eprintln!("Failed to broadcast member list: {e}"),
    };
    let now = shown(&list);
    let last = std::mem::replace(&mut *state.last_members.lock().unwrap(), now.clone());
    if last == now {
        return;
    }
    // Nothing remembered means what people may see has changed, so everybody gets the whole list.
    let whole = last.is_empty();
    let id = |m: &Value| m["serverUserId"].as_str().unwrap_or("").to_string();
    let changed: Vec<Value> = list.iter().filter(|m| last.get(&id(m)) != now.get(&id(m))).cloned().collect();
    let gone: Vec<&String> = last.keys().filter(|k| !now.contains_key(*k)).collect();
    let per_socket = scoped_in_use(&db, list.iter().map(|m| m["voiceChannelId"].as_str().unwrap_or("").to_string()));
    for conn in sockets(state) {
        let Some(c) = clients.get(&conn.id).filter(|c| c.permissions.as_ref().is_some_and(|p| p.contains(&"view_members"))) else { continue };
        let rows = if whole || !c.only_changes { &list } else { &changed };
        let rows = Value::Array(if per_socket { seen_by(&db, c, rows) } else { rows.clone() });
        if whole || !c.only_changes {
            conn.emit("members:list", rows);
        } else {
            conn.emit("members:changed", json!({ "members": rows, "gone": gone }));
        }
    }
}

fn seen_by(db: &Connection, viewer: &Client, list: &[Value]) -> Vec<Value> {
    let visible = permissions::visible_channel_ids(db, viewer.server_user_id.as_deref(), viewer.gryt_user_id.as_deref());
    let rows = list.iter().cloned().map(|mut m| {
        if !visible.contains(m["voiceChannelId"].as_str().unwrap_or("")) {
            m["voiceChannelId"] = "".into();
        }
        m
    });
    rows.collect()
}

pub(crate) fn sync_all_clients(state: &State) {
    paced(state, |s| &s.clients_paced, Duration::from_millis(100), send_clients);
}

fn send_clients(state: &State) {
    send_client_list(state);
    crate::browser::settle(state);
}

fn send_client_list(state: &State) {
    let db = state.db.as_ref().map(|d| d.lock().unwrap());
    let clients = state.clients.lock().unwrap();
    let starts = crate::voice_sessions::starts(state, &clients);
    let mut everyone = public_client_list(&clients, None);
    let now: HashMap<String, String> = everyone.iter().map(|(id, c)| (id.clone(), c.to_string())).collect();
    let last = std::mem::replace(&mut *state.last_clients.lock().unwrap(), now.clone());
    if last == now {
        return;
    }
    let whole = last.is_empty();
    let moved: HashSet<&String> = now.iter().filter(|(id, c)| last.get(*id) != Some(c)).map(|(id, _)| id).collect();
    let left: Vec<&String> = last.keys().filter(|id| !now.contains_key(*id)).collect();
    // Somebody who went where the viewer can't see is gone to them.
    let tell = |conn: &Conn, only: bool, mut list: Map<String, Value>| {
        if whole || !only {
            return conn.emit("server:clients", Value::Object(list));
        }
        let gone: Vec<&String> = left.iter().copied().chain(moved.iter().copied().filter(|id| !list.contains_key(*id))).collect();
        list.retain(|id, _| moved.contains(id));
        conn.emit("server:clients:changed", json!({ "clients": list, "gone": gone }));
    };
    crate::voice_sessions::stamp(&mut everyone, &starts);
    let rooms = everyone.values().map(|c| c["voiceChannelId"].as_str().unwrap_or("").to_string());
    let per_socket = db.as_ref().is_some_and(|db| scoped_in_use(db, rooms.filter(|r| !r.is_empty())));
    for conn in sockets(state) {
        let Some(c) = clients.get(&conn.id).filter(|c| c.permissions.is_some()) else { continue };
        if !per_socket {
            tell(&conn, c.only_changes, everyone.clone());
            continue;
        }
        let visible = permissions::visible_channel_ids(db.as_ref().unwrap(), c.server_user_id.as_deref(), c.gryt_user_id.as_deref());
        let mut list = public_client_list(&clients, Some(&visible.iter().map(String::as_str).collect()));
        crate::voice_sessions::stamp(&mut list, &starts);
        tell(&conn, c.only_changes, list);
    }
}

pub(crate) fn fetch(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return conn.emit("members:error", "Failed to fetch member list".into()) };
    let db = db.lock().unwrap();
    let mut clients = state.clients.lock().unwrap();
    if let Some(c) = clients.get_mut(&conn.id) {
        c.only_changes = p["changes"] == true;
    }
    let Some(c) = clients.get(&conn.id).filter(|c| c.gryt_user_id.as_deref().is_some_and(|g| !g.is_empty())) else { return };
    if !joined(c) || !permissions::effective_standing(&db, c.server_user_id.as_deref().unwrap(), c.gryt_user_id.as_deref()).has("view_members") {
        return;
    }
    match build_member_list(&db, &clients, &state.stash.lock().unwrap(), &state.cfg) {
        Ok(list) => conn.emit("members:list", Value::Array(seen_by(&db, c, &list))),
        Err(_) => conn.emit("members:error", "Failed to fetch member list".into()),
    }
}

pub(crate) fn announce(state: &State) {
    call_participants(state);
    sync_all_clients(state);
    broadcast_member_list(state);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[tokio::test]
    async fn changes_close_together_go_out_together() {
        static SENT: AtomicUsize = AtomicUsize::new(0);
        let state = std::sync::Arc::new(State::new(crate::Config::from_map(&HashMap::new()), None));
        let _ = state.this.set(std::sync::Arc::downgrade(&state));
        let change = || paced(&state, |s| &s.clients_paced, Duration::from_millis(60), |_| { SENT.fetch_add(1, Ordering::SeqCst); });
        change();
        assert_eq!(SENT.load(Ordering::SeqCst), 1);
        (0..20).for_each(|_| change());
        assert_eq!(SENT.load(Ordering::SeqCst), 1);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(SENT.load(Ordering::SeqCst), 2);
        change();
        assert_eq!(SENT.load(Ordering::SeqCst), 3);
    }
}
