use rusqlite::Connection;
use serde_json::{Value, json};

use crate::http::{Client, State};
use crate::sfu::{CAP_SHARE_SCREEN, CAP_SHARE_VIDEO, CAP_SPEAK, CAP_VIDEO_CHECKED};
use crate::socket::Conn;

const MAX_SCREEN_SHARES: usize = 8;
const MAX_ID_LENGTH: usize = 128;

fn room_name(state: &State, channel_id: &str) -> String {
    format!("voice:{}:{channel_id}", state.cfg.server_id)
}

pub(crate) fn sfu_room_id(state: &State, channel_id: &str) -> String {
    format!("{}_{channel_id}", state.cfg.server_id)
}

fn is_conversation_id(id: &str) -> bool {
    id.starts_with("dm_")
}

fn client(state: &State, conn: &Conn) -> Option<Client> {
    state.clients.lock().unwrap().get(&conn.id).cloned()
}

fn update(state: &State, conn: &Conn, f: impl FnOnce(&mut Client)) {
    if let Some(c) = state.clients.lock().unwrap().get_mut(&conn.id) {
        f(c);
    }
}

fn identified(c: Option<&Client>) -> Option<String> {
    c.and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"))
}

fn may_in_room(db: &Connection, c: Option<&Client>, permission: &'static str, room: &str) -> bool {
    // room_request only lets the shared browser into the channel that opened it.
    if c.is_some_and(|c| c.browser) {
        return true;
    }
    crate::permissions::may_in_channel(db, room, c.and_then(|c| c.server_user_id.as_deref()), permission, c.and_then(|c| c.gryt_user_id.as_deref()))
}

#[track_caller]
fn room_error(conn: &Conn, v: Value) {
    conn.emit("voice:room:error", v);
}

fn refused_as_unidentified(conn: &Conn, c: Option<&Client>) -> bool {
    if identified(c).is_some() {
        return false;
    }
    room_error(conn, json!({ "error": "unidentified", "message": "Still working out who you are — try again in a moment.", "retryAfterMs": 2000 }));
    true
}

fn to_room(state: &State, conn: &Conn, room: &str, event: &str, payload: Value) {
    let rooms = state.rooms.lock().unwrap();
    let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| c.id != conn.id && rooms.get(&c.id).is_some_and(|r| r.contains(room))).cloned().collect();
    drop(rooms);
    s.sort_by_key(|c| c.seq);
    for c in s {
        c.emit(event, payload.clone());
    }
}

fn join_room(state: &State, conn: &Conn, room: &str) {
    state.rooms.lock().unwrap().entry(conn.id.clone()).or_default().insert(room.into());
}

fn leave_room(state: &State, conn: &Conn, room: &str) {
    if let Some(r) = state.rooms.lock().unwrap().get_mut(&conn.id) {
        r.remove(room);
    }
}

fn in_room(state: &State, conn: &Conn, room: &str) -> bool {
    state.rooms.lock().unwrap().get(&conn.id).is_some_and(|r| r.contains(room))
}

pub(crate) fn capabilities(db: &Connection, state: &State, channel_id: &str, sid: Option<&str>, gryt: Option<&str>) -> Vec<String> {
    let browser = gryt.is_some_and(|g| state.cfg.is_browser(g));
    let may = |p: &'static str| browser || crate::permissions::may_in_channel(db, channel_id, sid, p, gryt);
    let mut caps: Vec<String> = Vec::new();
    let server_muted = sid.and_then(|s| crate::db::members::user_by_server_id(db, s).ok().flatten()).is_some_and(|u| u.moderation(crate::time::now_ms()).0);
    if !server_muted && may("speak") {
        caps.push(CAP_SPEAK.into());
    }
    caps.push(CAP_VIDEO_CHECKED.into());
    if may("share_video") {
        caps.push(CAP_SHARE_VIDEO.into());
    }
    if may("share_screen") {
        caps.push(CAP_SHARE_SCREEN.into());
    }
    let stored = crate::db::members::server_config(db).ok().flatten().and_then(|c| c.plan_video_max);
    let ceiling = crate::details::video_ceiling(stored.as_deref()).or_else(|| crate::details::video_ceiling(state.cfg.plan_video_max.as_deref()));
    if let Some(k) = ceiling.and_then(|c| c["maxKbps"].as_i64()) {
        caps.push(format!("video_max_kbps:{k}"));
    }
    caps
}

fn clear_media(v: &mut crate::http::Voice) {
    v.camera_enabled = false;
    v.camera_stream_id.clear();
    v.screen_share_enabled = false;
    v.screen_share_video_stream_id.clear();
    v.screen_share_audio_stream_id.clear();
    v.screen_shares.clear();
}

pub(crate) fn camera(state: &State, conn: &Conn, p: &Value) {
    let c = client(state, conn);
    let enabled = match p {
        Value::Bool(b) => *b,
        _ => crate::js::truthy(p.get("enabled")),
    };
    let stream = stream_id_or_empty(p.get("streamId"));
    if enabled && refused_as_unidentified(conn, c.as_ref()) {
        return;
    }
    if enabled {
        let Some(db) = &state.db else { return };
        let room = c.as_ref().map(|c| c.voice.voice_channel_id.clone()).unwrap_or_default();
        if !may_in_room(&db.lock().unwrap(), c.as_ref(), "share_video", &room) {
            return room_error(conn, json!({ "error": "forbidden", "message": "You do not have permission to share video here.", "permission": "share_video" }));
        }
    }
    update(state, conn, |c| {
        c.voice.camera_enabled = enabled;
        c.voice.camera_stream_id = if enabled { stream } else { String::new() };
    });
    crate::members::sync_all_clients(state);
}

fn short_id(s: &str) -> bool {
    crate::js::len(s) <= MAX_ID_LENGTH
}

// A stream id from a client, or "" when it isn't a string or is over the cap, as TS's streamIdOrEmpty.
fn stream_id_or_empty(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).filter(|s| short_id(s)).map(String::from).unwrap_or_default()
}

fn screen_shares(p: &Value) -> Vec<Value> {
    let Some(o) = p.as_object() else { return Vec::new() };
    let single = [json!({ "videoStreamId": o.get("videoStreamId"), "audioStreamId": o.get("audioStreamId") })];
    let raw: &[Value] = o.get("shares").and_then(Value::as_array).map_or(&single, |a| a.as_slice());
    let id = |v: Option<&Value>| v.and_then(Value::as_str).filter(|s| !s.is_empty() && short_id(s)).map(String::from);
    raw.iter()
        .take(MAX_SCREEN_SHARES)
        .filter_map(Value::as_object)
        .filter_map(|e| {
            let video = id(e.get("videoStreamId"))?;
            let mut share = json!({ "videoStreamID": video, "audioStreamID": id(e.get("audioStreamId")).unwrap_or_default() });
            if let Some(name) = crate::presence::normalise_activity(e.get("name")) {
                share["name"] = name.into();
            }
            Some(share)
        })
        .collect()
}

pub(crate) fn screen(state: &State, conn: &Conn, p: &Value) {
    let c = client(state, conn);
    let enabled = if p.is_object() { crate::js::truthy(p.get("enabled")) } else { crate::js::truthy(Some(p)) };
    let field = |k: &str| stream_id_or_empty(p.get(k));
    let (video, audio) = (field("videoStreamId"), field("audioStreamId"));
    if enabled && refused_as_unidentified(conn, c.as_ref()) {
        return;
    }
    if enabled {
        let Some(db) = &state.db else { return };
        let room = c.as_ref().map(|c| c.voice.voice_channel_id.clone()).unwrap_or_default();
        if !may_in_room(&db.lock().unwrap(), c.as_ref(), "share_screen", &room) {
            return room_error(conn, json!({ "error": "forbidden", "message": "You do not have permission to share your screen here.", "permission": "share_screen" }));
        }
    }
    let shares = if enabled { screen_shares(p) } else { Vec::new() };
    update(state, conn, |c| {
        c.voice.screen_share_enabled = enabled;
        c.voice.screen_share_video_stream_id = if enabled { shares.first().and_then(|s| s["videoStreamID"].as_str()).map_or(video, String::from) } else { String::new() };
        c.voice.screen_share_audio_stream_id = if enabled { shares.first().and_then(|s| s["audioStreamID"].as_str()).map_or(audio, String::from) } else { String::new() };
        c.voice.screen_shares = shares;
    });
    crate::members::sync_all_clients(state);
}

pub(crate) fn state_update(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn) else { return };
    let mut muted = crate::js::truthy(p.get("isMuted"));
    if !muted && identified(Some(&c)).is_some() {
        let Some(db) = &state.db else { return };
        if !may_in_room(&db.lock().unwrap(), Some(&c), "speak", &c.voice.voice_channel_id) {
            muted = true;
            room_error(conn, json!({ "error": "forbidden", "message": "You can listen here, but not speak.", "permission": "speak" }));
        }
    }
    let mut now = None;
    let was_afk = c.voice.is_afk;
    update(state, conn, |c| {
        c.voice.is_muted = muted;
        c.voice.is_deafened = crate::js::truthy(p.get("isDeafened"));
        c.voice.is_afk = crate::js::truthy(p.get("isAFK"));
        now = Some(c.clone());
    });
    crate::members::sync_all_clients(state);
    // The member list says AFK too.
    if was_afk != crate::js::truthy(p.get("isAFK")) {
        crate::members::broadcast_member_list(state);
    }
    if let (Some(sfu), Some(c)) = (state.sfu.get(), now.filter(|c| c.voice.has_joined_channel)) {
        let v = &c.voice;
        sfu.audio_state(&sfu_room_id(state, &v.voice_channel_id), c.server_user_id.as_deref().unwrap_or(""), v.is_muted || c.is_server_muted, v.is_deafened || c.is_server_deafened);
    }
}

pub(crate) fn framing(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn).filter(|c| c.voice.has_joined_channel && !c.voice.voice_channel_id.is_empty()) else { return };
    let clamp = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(0.5, |n| n.clamp(0.0, 1.0));
    to_room(state, conn, &room_name(state, &c.voice.voice_channel_id), "voice:framing", json!({ "clientId": conn.id, "x": clamp(p.get("x")), "y": clamp(p.get("y")) }));
}

pub(crate) fn stream_set(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn) else { return };
    let Some(stream) = p.as_str().filter(|s| short_id(s)) else { return };
    let joining = !stream.is_empty();
    let sid = c.server_user_id.clone().unwrap_or_default();
    let sfu = state.sfu.get();
    if joining && !sid.is_empty() {
        // A seat needs a granted room, or a stash from a socket that dropped mid-call: the phone re-sends its stream before asking again.
        if c.voice.voice_channel_id.is_empty() && !state.stash.lock().unwrap().contains_key(&sid) {
            return;
        }
        let other = {
            let clients = state.clients.lock().unwrap();
            let mut others: Vec<(&String, &Client)> = clients.iter().filter(|(id, o)| **id != conn.id && o.server_user_id.as_deref() == Some(sid.as_str()) && o.voice.has_joined_channel).collect();
            others.sort_by_key(|(_, o)| o.seq);
            others.first().map(|(id, o)| ((*id).clone(), o.voice.voice_channel_id.clone()))
        };
        if let Some((other_id, prev)) = other {
            let existing = state.sockets.lock().unwrap().get(&other_id).cloned();
            if let Some(s) = existing {
                if !prev.is_empty() {
                    leave_room(state, &s, &room_name(state, &prev));
                }
                s.emit("voice:device:disconnect", json!({ "type": "device_switch", "message": "Disconnected: you connected from another device." }));
                s.emit("voice:channel:joined", false.into());
                s.emit("voice:stream:set", "".into());
                s.emit_args("voice:room:leave", Vec::new());
                if let Some(o) = state.clients.lock().unwrap().get_mut(&other_id) {
                    o.voice.has_joined_channel = false;
                    o.voice.voice_channel_id.clear();
                    o.voice.stream_id.clear();
                    clear_media(&mut o.voice);
                }
                if let Some(sfu) = sfu {
                    sfu.untrack(&sid);
                }
            }
        }
        // The SFU's peer_joined can land first; replacing its room with the placeholder leaves channel_joined unable to admit.
        let seated = sfu.is_some_and(|s| s.tracked(&sid).is_some_and(|t| t.room_id == sfu_room_id(state, &c.voice.voice_channel_id)));
        if let Some(sfu) = sfu.filter(|_| !seated) {
            sfu.untrack(&sid);
            if !sfu.track(&format!("{sid}:{stream}"), &sid) {
                return conn.emit("voice:error", json!({ "type": "duplicate_connection", "message": "Already connected to a voice channel.", "source": "sfu" }));
            }
        }
    }
    if c.voice.stream_id == stream {
        return;
    }
    update(state, conn, |c| {
        c.voice.stream_id = stream.into();
        if !joining {
            clear_media(&mut c.voice);
        }
    });
    if !joining && !sid.is_empty() {
        forget_stash(state, &sid);
        if let Some(sfu) = sfu {
            sfu.untrack(&sid);
        }
    }
    crate::members::announce(state);
}

// SFU_WS_HOST may name the SFU's port for servers, where nobody can join a call. 9092 and 5005 are its defaults.
fn browser_urls(inside: &str, public: &[String]) -> Vec<String> {
    let first = match inside.trim_end_matches('/').strip_suffix(":9092") {
        Some(host) => format!("{host}:5005"),
        None => inside.to_string(),
    };
    let mut all = vec![first];
    all.extend(public.iter().filter(|p| **p != all[0] && *p != inside).cloned().collect::<Vec<_>>());
    all
}

fn public_urls(state: &State) -> (Value, Value) {
    (state.cfg.sfu_hosts.first().cloned().into(), json!(state.cfg.sfu_hosts))
}

pub(crate) fn doctor(state: &State, conn: &Conn) {
    let c = client(state, conn);
    let refuse = |v: Value| conn.emit("voice:doctor:error", v);
    let Some(db) = &state.db else { return };
    let may = identified(c.as_ref()).is_some_and(|sid| crate::permissions::effective_standing(&db.lock().unwrap(), &sid, c.as_ref().and_then(|c| c.gryt_user_id.as_deref())).has("join_voice"));
    if !may {
        return refuse(json!({ "error": "forbidden", "message": "You do not have permission to join voice on this server.", "permission": "join_voice" }));
    }
    let Some(sfu) = state.sfu.get().filter(|s| s.connected()) else {
        return refuse(json!({ "error": "sfu_unavailable", "message": "The server cannot reach its own voice service, so there is nothing to test against." }));
    };
    let sid = identified(c.as_ref()).unwrap();
    let room = sfu_room_id(state, &format!("doctor:{sid}"));
    if let Err(e) = sfu.register_room(&room) {
        return refuse(json!({ "error": "failed", "message": e }));
    }
    let (url, urls) = public_urls(state);
    conn.emit("voice:doctor:granted", json!({ "room_id": room, "join_token": sfu.join_token(&room, &sid, &[CAP_SPEAK]), "sfu_url": url, "sfu_urls": urls, "timestamp": crate::time::now_ms() }));
}

// The configured voice channel counts as voice even when it isn't in the channels table, as fallback_channels shows it.
fn is_voice_channel(db: &Connection, configured: Option<&str>, id: &str) -> rusqlite::Result<bool> {
    if id == configured.unwrap_or("voice") {
        return Ok(true);
    }
    Ok(crate::db::channels::list_channels(db)?.iter().any(|c| c.channel_id == id && c.kind == "voice"))
}

pub(crate) fn room_request(state: &State, conn: &Conn, p: &Value) {
    let Some(room) = p.as_str().filter(|r| !r.is_empty()) else { return room_error(conn, "Invalid room ID".into()) };
    let c = client(state, conn);
    if refused_as_unidentified(conn, c.as_ref()) {
        return;
    }
    let sid = identified(c.as_ref()).unwrap();
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<Option<Value>> {
        let db = db.lock().unwrap();
        let browser = c.as_ref().is_some_and(|c| c.browser);
        if browser && !state.browser.is_in(room, c.as_ref().and_then(|c| c.gryt_user_id.as_deref())) {
            return Ok(Some(json!({ "error": "forbidden", "message": "Nobody opened the browser there." })));
        }
        let access = if browser { Ok("channel") } else { crate::chat::conversation_access(&db, room, &sid)? };
        let kind = match access {
            Err(refusal) => {
                let mut r = json!({ "error": refusal["error"], "message": refusal["message"] });
                if refusal["error"] == "unavailable" {
                    r["retryAfterMs"] = 3000.into();
                }
                return Ok(Some(r));
            }
            Ok(k) => k,
        };
        if kind == "channel" && !is_voice_channel(&db, state.cfg.voice_channel_id.as_deref(), room)? {
            return Ok(Some(json!({ "error": "not_voice", "message": "That channel doesn't have voice." })));
        }
        let group = crate::db::messages::conversation_kind(&db, room)?.as_deref() == Some("group");
        if kind == "dm" && !group {
            let members = crate::dm::member_ids(&db, room)?;
            let mut blocked = crate::db::messages::blockers_of_sender(&db, &sid)?;
            blocked.extend(crate::db::messages::blocked_server_ids_for(&db, &sid)?);
            if members.iter().any(|m| *m != sid && blocked.contains(m)) {
                return Ok(Some(json!({ "error": "not_found", "message": "No such conversation" })));
            }
            if let Some(peer) = members.iter().find(|m| **m != sid) {
                let waiting = state.rings.lock().unwrap().get(room).is_some_and(|r| r.from == *peer)
                    || state.clients.lock().unwrap().values().any(|o| o.server_user_id.as_deref() == Some(peer.as_str()) && o.voice.has_joined_channel && o.voice.voice_channel_id == room);
                if !waiting && !crate::dm::may_call(&db, &sid, peer)? {
                    return Ok(Some(json!({ "error": "contact_refused", "message": "They're not taking calls from you on this server." })));
                }
            }
        }
        if !browser && let Some(refusal) = crate::readme::refusal(&db, &crate::permissions::effective_standing(&db, &sid, c.as_ref().and_then(|c| c.gryt_user_id.as_deref()))) {
            return Ok(Some(refusal));
        }
        if !may_in_room(&db, c.as_ref(), "join_voice", room) {
            let message = if kind == "channel" { "You do not have permission to join this voice channel." } else { "You do not have permission to join voice on this server." };
            return Ok(Some(json!({ "error": "forbidden", "message": message, "permission": "join_voice" })));
        }
        let Some(sfu) = state.sfu.get() else { return Ok(Some("Voice service unavailable".into())) };
        if !sfu.connected() {
            return Ok(Some("Voice service temporarily unavailable".into()));
        }
        if !browser && let Some(limit) = state.cfg.voice_seat_limit {
            let mut active = sfu.active_users();
            active.remove(&sid);
            for host in crate::browser::hosts(state) {
                active.remove(&host);
            }
            let used = active.len() as i64;
            if used >= limit {
                return Ok(Some(json!({ "error": "server_full", "message": format!("No seats left ({used}/{limit})."), "used": used, "max": limit })));
            }
        }
        // A switch: the SFU drops the old peer before it has the new one, which isn't leaving.
        if client(state, conn).is_some_and(|c| c.voice.has_joined_channel) {
            begin_grace(state, &sid, crate::time::now_ms(), VOICE_RECOVERY_GRACE_MS);
        }
        update(state, conn, |c| c.voice.voice_channel_id = room.into());
        let unique = sfu_room_id(state, room);
        if let Err(e) = sfu.register_room(&unique) {
            return Ok(Some(e.into()));
        }
        let gryt = c.as_ref().and_then(|c| c.gryt_user_id.as_deref());
        let caps = capabilities(&db, state, room, Some(&sid), gryt);
        let caps: Vec<&str> = caps.iter().map(String::as_str).collect();
        let token = sfu.join_token(&unique, &sid, &caps);
        drop(db);
        // Before the token goes out, so not a single picture gets through.
        match browser {
            true => crate::browser::settle(state),
            false if kind == "channel" => crate::browser::keep_from(state, room, &sid, gryt),
            false => {}
        }
        resume_held_voice(state, conn, room);
        let db = state.db.as_ref().unwrap().lock().unwrap();
        let carried = client(state, conn);
        let drop_camera = carried.as_ref().is_some_and(|c| c.voice.camera_enabled) && !may_in_room(&db, carried.as_ref(), "share_video", room);
        let drop_share = carried.as_ref().is_some_and(|c| c.voice.screen_share_enabled) && !may_in_room(&db, carried.as_ref(), "share_screen", room);
        update(state, conn, |c| {
            if drop_camera {
                c.voice.camera_enabled = false;
                c.voice.camera_stream_id.clear();
            }
            if drop_share {
                c.voice.screen_share_enabled = false;
                c.voice.screen_share_video_stream_id.clear();
                c.voice.screen_share_audio_stream_id.clear();
                c.voice.screen_shares.clear();
            }
        });
        let (mut url, mut urls) = public_urls(state);
        if browser && let Some(inside) = &state.cfg.sfu_ws_host {
            let all = browser_urls(inside, &state.cfg.sfu_hosts);
            (url, urls) = (json!(all[0]), json!(all));
        }
        conn.emit("voice:room:granted", json!({ "room_id": unique, "join_token": token, "sfu_url": url, "sfu_urls": urls, "timestamp": crate::time::now_ms() }));
        Ok(None)
    })();
    match result {
        Ok(Some(refusal)) => room_error(conn, refusal),
        Ok(None) => {}
        Err(e) => {
            eprintln!("[Voice:FAIL] Room access error for client={} room={room}: {e}", conn.id);
            room_error(conn, "Failed to grant room access".into());
        }
    }
}

pub(crate) fn sync_hidden_peers(state: &State, db: &Connection, sid: &str) -> rusqlite::Result<()> {
    let Some(sfu) = state.sfu.get() else { return Ok(()) };
    let call = state.clients.lock().unwrap().values().find(|c| c.server_user_id.as_deref() == Some(sid) && c.voice.has_joined_channel && is_conversation_id(&c.voice.voice_channel_id)).map(|c| c.voice.voice_channel_id.clone());
    if let Some(room) = call {
        let hidden: Vec<String> = crate::db::messages::blocked_server_ids_for(db, sid)?.into_iter().collect();
        sfu.hidden_peers(&sfu_room_id(state, &room), sid, &hidden);
    }
    Ok(())
}

pub(crate) fn channel_joined(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn) else { return };
    let was = c.voice.has_joined_channel;
    let joining = crate::js::truthy(Some(p));
    let channel = c.voice.voice_channel_id.clone();
    let room = if channel.is_empty() { String::new() } else { room_name(state, &channel) };
    let switched = joining && was && !room.is_empty() && !in_room(state, conn, &room);
    if was == joining && !switched {
        return;
    }
    if joining && refused_as_unidentified(conn, Some(&c)) {
        return;
    }
    let Some(db) = &state.db else { return };
    if joining && !may_in_room(&db.lock().unwrap(), Some(&c), "join_voice", &channel) {
        return room_error(conn, json!({ "error": "forbidden", "message": "You don't have permission to join voice here.", "permission": "join_voice" }));
    }
    let nickname = c.nickname.clone();
    if joining {
        let prefix = room_name(state, "");
        let stale: Vec<String> = state.rooms.lock().unwrap().get(&conn.id).map(|r| r.iter().filter(|x| **x != room && x.starts_with(&prefix)).cloned().collect()).unwrap_or_default();
        for s in stale {
            leave_room(state, conn, &s);
            to_room(state, conn, &s, "voice:peer:left", json!({ "clientId": conn.id, "nickname": nickname, "channelId": &s[prefix.len()..] }));
        }
        if !room.is_empty() {
            join_room(state, conn, &room);
        }
        if is_conversation_id(&channel)
            && let Some(sid) = &c.server_user_id
        {
            crate::calls::answered(state, &channel, sid);
        }
    } else if !room.is_empty() {
        leave_room(state, conn, &room);
    }
    if let Some(sid) = c.server_user_id.as_deref() {
        if joining {
            begin_grace(state, sid, crate::time::now_ms(), VOICE_RECOVERY_GRACE_MS);
        } else {
            forget_stash(state, sid);
        }
    }
    update(state, conn, |c| {
        c.voice.has_joined_channel = joining;
        if !joining {
            c.voice.is_connected_to_voice = false;
            c.voice.voice_channel_id.clear();
            clear_media(&mut c.voice);
        }
    });
    if joining
        && let Some(sid) = &c.server_user_id
        && let Some(sfu) = state.sfu.get()
        && sfu.tracked(sid).is_some_and(|t| t.room_id == sfu_room_id(state, &channel))
    {
        sfu.admit(&sfu_room_id(state, &channel), sid);
    }
    if joining
        && is_conversation_id(&channel)
        && let Some(sid) = &c.server_user_id
        && let Err(e) = sync_hidden_peers(state, &db.lock().unwrap(), sid)
    {
        eprintln!("[Voice] could not send the SFU who this user blocked {e}");
    }
    crate::members::broadcast_member_list(state);
    if joining && (!was || switched) {
        if !room.is_empty() {
            to_room(state, conn, &room, "voice:peer:joined", json!({ "clientId": conn.id, "nickname": nickname, "channelId": channel }));
        }
    } else if !joining && was && !room.is_empty() {
        to_room(state, conn, &room, "voice:peer:left", json!({ "clientId": conn.id, "nickname": nickname, "channelId": channel }));
    }
    crate::members::sync_all_clients(state);
}

// Clients report peers they see in their own call; only someone in that call may report them.
pub(crate) fn peer_connected(state: &State, reporter: &str, p: &Value, up: bool) {
    let Some(stream) = p.as_str().filter(|s| !s.is_empty()) else { return };
    let changed = {
        let mut clients = state.clients.lock().unwrap();
        let Some(room) = clients.get(reporter).filter(|c| c.voice.has_joined_channel && !c.voice.voice_channel_id.is_empty()).map(|c| c.voice.voice_channel_id.clone()) else { return };
        let mut ids: Vec<(u64, String)> = clients.iter().filter(|(_, c)| c.voice.stream_id == stream).map(|(id, c)| (c.seq, id.clone())).collect();
        ids.sort();
        ids.first()
            .and_then(|(_, id)| clients.get_mut(id))
            .filter(|c| c.voice.has_joined_channel && c.voice.voice_channel_id == room && c.voice.is_connected_to_voice != up)
            .map(|c| c.voice.is_connected_to_voice = up)
            .is_some()
    };
    if changed {
        crate::members::announce(state);
    }
}

const VOICE_RECOVERY_GRACE_MS: i64 = 45_000;
const SFU_RECONNECT_GRACE_MS: i64 = 10_000;
// Long enough for apps to ask for their rooms again after this server restarts.
const UNRECOGNISED_MS: i64 = 30_000;

#[derive(Clone)]
pub struct Stash {
    voice_channel_id: String,
    stream_id: String,
    nickname: Option<String>,
    screen_share_enabled: bool,
    screen_share_video_stream_id: String,
    screen_share_audio_stream_id: String,
    camera_enabled: bool,
    camera_stream_id: String,
    pub is_muted: bool,
    pub is_deafened: bool,
    held_at: i64,
}

impl Stash {
    pub fn voice_channel_id(&self) -> &str {
        &self.voice_channel_id
    }

    pub fn stream_id(&self) -> &str {
        &self.stream_id
    }
}

fn stash_of(c: &Client, now: i64) -> Stash {
    let v = &c.voice;
    Stash {
        voice_channel_id: v.voice_channel_id.clone(), stream_id: v.stream_id.clone(), nickname: c.nickname.clone(), screen_share_enabled: v.screen_share_enabled,
        screen_share_video_stream_id: v.screen_share_video_stream_id.clone(), screen_share_audio_stream_id: v.screen_share_audio_stream_id.clone(),
        camera_enabled: v.camera_enabled, camera_stream_id: v.camera_stream_id.clone(), is_muted: v.is_muted, is_deafened: v.is_deafened, held_at: now,
    }
}

fn begin_grace(state: &State, sid: &str, now: i64, duration: i64) {
    if sid.is_empty() {
        return;
    }
    let mut g = state.grace.lock().unwrap();
    let until = g.get(sid).copied().unwrap_or(0).max(now + duration);
    g.insert(sid.into(), until);
}

// A restarted SFU syncs back empty, which would take everyone out before their apps rejoin.
pub(crate) fn on_sfu_lost(state: &State) {
    let now = crate::time::now_ms();
    let joined: Vec<String> = state.clients.lock().unwrap().values().filter(|c| c.voice.has_joined_channel).filter_map(|c| c.server_user_id.clone()).collect();
    for sid in joined {
        begin_grace(state, &sid, now, VOICE_RECOVERY_GRACE_MS);
    }
}

fn clear_grace(state: &State, sid: &str) {
    state.grace.lock().unwrap().remove(sid);
}

fn grace_active(state: &State, sid: &str, now: i64) -> bool {
    let mut g = state.grace.lock().unwrap();
    match g.get(sid) {
        Some(until) if *until > now => true,
        Some(_) => {
            g.remove(sid);
            false
        }
        None => false,
    }
}

fn forget_stash(state: &State, sid: &str) {
    state.stash.lock().unwrap().remove(sid);
    clear_grace(state, sid);
}

fn recovering_socket(state: &State, sid: &str, held_at: i64) -> Option<Conn> {
    let clients = state.clients.lock().unwrap();
    let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    sockets.sort_by_key(|c| c.seq);
    sockets.into_iter().filter(|s| clients.get(&s.id).is_some_and(|c| c.server_user_id.as_deref() == Some(sid) && !c.voice.has_joined_channel) && s.connected_at >= held_at).last()
}

fn apply_stash(state: &State, conn: &Conn, s: &Stash, channel: &str) {
    update(state, conn, |c| {
        let v = &mut c.voice;
        v.has_joined_channel = true;
        v.voice_channel_id = channel.into();
        v.stream_id = s.stream_id.clone();
        v.is_connected_to_voice = true;
        v.screen_share_enabled = s.screen_share_enabled;
        v.screen_share_video_stream_id = s.screen_share_video_stream_id.clone();
        v.screen_share_audio_stream_id = s.screen_share_audio_stream_id.clone();
        v.camera_enabled = s.camera_enabled;
        v.camera_stream_id = s.camera_stream_id.clone();
        v.is_muted = s.is_muted;
        v.is_deafened = s.is_deafened;
    });
    if !channel.is_empty() {
        join_room(state, conn, &room_name(state, channel));
    }
    conn.emit("voice:state:restored", json!({ "channelId": channel, "streamID": s.stream_id }));
}

fn to_whole_room(state: &State, room: &str, event: &str, payload: Value) {
    let rooms = state.rooms.lock().unwrap();
    let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| rooms.get(&c.id).is_some_and(|r| r.contains(room))).cloned().collect();
    drop(rooms);
    s.sort_by_key(|c| c.seq);
    for c in s {
        c.emit(event, payload.clone());
    }
}

fn resume_held_voice(state: &State, conn: &Conn, channel: &str) {
    let Some(c) = client(state, conn) else { return };
    let Some(sid) = c.server_user_id.clone() else { return };
    let Some(held) = state.stash.lock().unwrap().remove(&sid) else { return };
    if held.voice_channel_id != channel {
        let room = room_name(state, &held.voice_channel_id);
        return to_whole_room(state, &room, "voice:peer:left", json!({ "clientId": "", "nickname": held.nickname, "channelId": held.voice_channel_id }));
    }
    if c.voice.has_joined_channel {
        return;
    }
    begin_grace(state, &sid, crate::time::now_ms(), VOICE_RECOVERY_GRACE_MS);
    apply_stash(state, conn, &held, channel);
    crate::members::announce(state);
}

pub(crate) fn remove_from_voice(state: &State, socket_id: &str) -> bool {
    let Some(c) = state.clients.lock().unwrap().get(socket_id).cloned() else { return false };
    if !c.voice.has_joined_channel || c.voice.voice_channel_id.is_empty() {
        return false;
    }
    let channel = c.voice.voice_channel_id.clone();
    let sid = c.server_user_id.clone().unwrap_or_default();
    if let Some(sfu) = state.sfu.get() {
        sfu.disconnect_user(&sfu_room_id(state, &channel), &sid);
        sfu.untrack(&sid);
    }
    forget_stash(state, &sid);
    let room = room_name(state, &channel);
    let left = json!({ "clientId": socket_id, "nickname": c.nickname, "channelId": channel });
    let socket = state.sockets.lock().unwrap().get(socket_id).cloned();
    match socket {
        Some(s) => {
            leave_room(state, &s, &room);
            to_room(state, &s, &room, "voice:peer:left", left);
            s.emit("voice:channel:joined", false.into());
            s.emit("voice:stream:set", "".into());
            s.emit_args("voice:room:leave", Vec::new());
        }
        None => to_whole_room(state, &room, "voice:peer:left", left),
    }
    if let Some(c) = state.clients.lock().unwrap().get_mut(socket_id) {
        let v = &mut c.voice;
        v.has_joined_channel = false;
        v.voice_channel_id.clear();
        v.stream_id.clear();
        v.is_connected_to_voice = false;
        v.camera_enabled = false;
        v.camera_stream_id.clear();
        v.screen_share_enabled = false;
        v.screen_share_video_stream_id.clear();
        v.screen_share_audio_stream_id.clear();
    }
    true
}

pub(crate) fn remove_member_from_voice(state: &State, matches: impl Fn(&Client) -> bool) {
    let mut ids: Vec<(u64, String)> = state.clients.lock().unwrap().iter().filter(|(_, c)| matches(c)).map(|(id, c)| (c.seq, id.clone())).collect();
    ids.sort();
    for (_, id) in ids {
        remove_from_voice(state, &id);
    }
}

pub(crate) fn end_one_to_one_call(state: &State, a: &str, b: &str) {
    let pair = crate::dm::direct_conversation_id(a, b);
    crate::calls::withdrawn(state, &pair);
    remove_member_from_voice(state, |c| matches!(c.server_user_id.as_deref(), Some(s) if s == a || s == b) && c.voice.has_joined_channel && c.voice.voice_channel_id == pair);
}

pub(crate) fn disconnect_member(state: &State, conn: &Conn, p: &Value) {
    let Some(target) = p.get("targetServerUserId").and_then(Value::as_str) else {
        return conn.emit("server:error", json!({ "error": "invalid_payload", "message": "targetServerUserId required." }));
    };
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some(auth) = crate::send::require_auth(&db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let st = crate::permissions::effective_standing(&db, &auth.server_user_id, Some(&auth.gryt_user_id));
        if !st.has("disconnect_members") {
            conn.emit("server:error", json!({ "error": "forbidden", "message": "You do not have permission to do that (disconnect_members).", "permission": "disconnect_members" }));
            return Ok(());
        }
        let target = crate::js::trim(target);
        let refuse = |m: String| conn.emit("server:error", json!({ "error": "forbidden", "message": m }));
        if target == auth.server_user_id {
            refuse("Cannot disconnect yourself.".into());
            return Ok(());
        }
        if st.rank <= crate::permissions::rank_of(&db, target) {
            refuse("Cannot disconnect a user with an equal or higher role.".into());
            return Ok(());
        }
        let found = {
            let clients = state.clients.lock().unwrap();
            let mut all: Vec<(&String, &Client)> = clients.iter().filter(|(_, c)| c.server_user_id.as_deref() == Some(target) && c.voice.has_joined_channel).collect();
            all.sort_by_key(|(_, c)| c.seq);
            all.first().map(|(id, c)| ((*id).clone(), (*c).clone()))
        };
        let Some((socket_id, tc)) = found else {
            if !drop_held(state, target) {
                conn.emit("server:error", json!({ "error": "not_found", "message": "User is not in a voice channel." }));
                return Ok(());
            }
            crate::moderation::audit(&db, Some(&auth.server_user_id), "voice_disconnect", Some(target), None);
            drop(db);
            conn.emit("voice:disconnect:success", json!({ "targetServerUserId": target }));
            crate::members::announce(state);
            return Ok(());
        };
        forget_stash(state, target);
        if let Some(sfu) = state.sfu.get().filter(|_| !tc.voice.stream_id.is_empty()) {
            sfu.disconnect_user(&sfu_room_id(state, &tc.voice.voice_channel_id), target);
        }
        let socket = state.sockets.lock().unwrap().get(&socket_id).cloned();
        if let Some(s) = socket {
            s.emit("voice:kicked", json!({ "reason": "Disconnected from voice by an admin." }));
            s.emit("voice:channel:joined", false.into());
            s.emit("voice:stream:set", "".into());
            s.emit_args("voice:room:leave", Vec::new());
            let channel = tc.voice.voice_channel_id.clone();
            if !channel.is_empty() {
                let room = room_name(state, &channel);
                leave_room(state, &s, &room);
                to_room(state, &s, &room, "voice:peer:left", json!({ "clientId": socket_id, "nickname": tc.nickname, "channelId": channel }));
            }
        }
        if let Some(c) = state.clients.lock().unwrap().get_mut(&socket_id) {
            c.voice.has_joined_channel = false;
            c.voice.voice_channel_id.clear();
            c.voice.stream_id.clear();
            c.voice.is_connected_to_voice = false;
            clear_media(&mut c.voice);
        }
        if let Some(sfu) = state.sfu.get() {
            sfu.untrack(target);
        }
        crate::moderation::audit(&db, Some(&auth.server_user_id), "voice_disconnect", Some(target), None);
        drop(db);
        conn.emit("voice:disconnect:success", json!({ "targetServerUserId": target }));
        crate::members::announce(state);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("voice:disconnect:user failed {e}");
        conn.emit("server:error", json!({ "error": "disconnect_failed", "message": "Failed to disconnect user." }));
    }
}

pub(crate) fn socket_gone(state: &State, conn: &Conn, c: &Client) -> bool {
    let Some(sid) = c.server_user_id.clone().filter(|s| !s.is_empty() && !s.starts_with("temp_")) else { return false };
    let sfu = state.sfu.get();
    if c.voice.has_joined_channel {
        state.stash.lock().unwrap().insert(sid.clone(), stash_of(c, crate::time::now_ms()));
        begin_grace(state, &sid, crate::time::now_ms(), VOICE_RECOVERY_GRACE_MS);
        crate::members::announce(state);
        if let Some(sfu) = sfu.filter(|s| s.connected()) {
            sfu.request_sync();
        }
        return true;
    }
    if let Some(sfu) = sfu {
        sfu.untrack(&sid);
    }
    let _ = conn;
    false
}

pub(crate) fn left_on_disconnect(state: &State, conn: &Conn, c: &Client) {
    let room = room_name(state, &c.voice.voice_channel_id);
    to_room(state, conn, &room, "voice:peer:left", json!({ "clientId": conn.id, "nickname": c.nickname, "channelId": c.voice.voice_channel_id }));
}

pub(crate) fn push_capabilities(state: &State, room: &str, user: &str, always: bool) {
    let prefix = format!("{}_", state.cfg.server_id);
    let Some(channel) = room.strip_prefix(&prefix) else { return };
    if channel.starts_with("doctor:") {
        return;
    }
    let (Some(db), Some(sfu)) = (&state.db, state.sfu.get()) else { return };
    let gryt = state.clients.lock().unwrap().values().find(|c| c.server_user_id.as_deref() == Some(user)).and_then(|c| c.gryt_user_id.clone());
    let caps = capabilities(&db.lock().unwrap(), state, channel, Some(user), gryt.as_deref());
    let key = format!("{room}|{user}");
    let joined = caps.join(",");
    {
        let mut sent = state.caps_sent.lock().unwrap();
        if !always && sent.get(&key) == Some(&joined) {
            return;
        }
        sent.insert(key, joined);
    }
    let refs: Vec<&str> = caps.iter().map(String::as_str).collect();
    sfu.capabilities(room, user, &refs);
    let mut changed = false;
    for c in state.clients.lock().unwrap().values_mut() {
        if c.server_user_id.as_deref() != Some(user) || !c.voice.has_joined_channel || c.voice.voice_channel_id != channel {
            continue;
        }
        if !refs.contains(&CAP_SHARE_VIDEO) && c.voice.camera_enabled {
            c.voice.camera_enabled = false;
            c.voice.camera_stream_id.clear();
            changed = true;
        }
        if !refs.contains(&CAP_SHARE_SCREEN) && c.voice.screen_share_enabled {
            c.voice.screen_share_enabled = false;
            c.voice.screen_share_video_stream_id.clear();
            c.voice.screen_share_audio_stream_id.clear();
            changed = true;
        }
        if !refs.contains(&CAP_SPEAK) && !c.voice.is_muted && !c.is_server_muted {
            c.voice.is_muted = true;
            changed = true;
        }
    }
    if changed {
        crate::members::sync_all_clients(state);
    }
}

fn recognised(state: &State, room: &str, user: &str, joining: bool) -> bool {
    let Some(channel) = room.strip_prefix(&format!("{}_", state.cfg.server_id)).filter(|c| !c.is_empty()) else { return false };
    if channel.strip_prefix("doctor:") == Some(user) {
        return true;
    }
    let granted = state.clients.lock().unwrap().values().any(|c| c.server_user_id.as_deref() == Some(user) && c.voice.voice_channel_id == channel && (joining || c.voice.has_joined_channel));
    granted || state.stash.lock().unwrap().get(user).is_some_and(|s| s.voice_channel_id == channel)
}

pub(crate) fn forget_member_voice(state: &State, sid: &str) {
    forget_stash(state, sid);
    if let Some(sfu) = state.sfu.get()
        && let Some(t) = sfu.tracked(sid)
    {
        sfu.disconnect_user(&t.room_id, sid);
        sfu.untrack(sid);
    }
}

// Somebody whose app has gone but whose sound the SFU still carries has no client to act on, only this.
pub(crate) fn held_channel(state: &State, sid: &str) -> Option<String> {
    state.stash.lock().unwrap().get(sid).map(|s| s.voice_channel_id.clone()).filter(|c| !c.is_empty())
}

pub(crate) fn drop_held(state: &State, sid: &str) -> bool {
    let Some(held) = state.stash.lock().unwrap().get(sid).cloned() else { return false };
    forget_member_voice(state, sid);
    to_whole_room(state, &room_name(state, &held.voice_channel_id), "voice:peer:left", json!({ "clientId": "", "nickname": held.nickname, "channelId": held.voice_channel_id }));
    true
}

pub(crate) fn leave_call(state: &State, sid: &str, conversation_id: &str) -> bool {
    let here = |c: &Client| c.server_user_id.as_deref() == Some(sid) && c.voice.has_joined_channel && c.voice.voice_channel_id == conversation_id;
    let live = state.clients.lock().unwrap().values().any(here);
    remove_member_from_voice(state, here);
    let held = held_channel(state, sid).is_some_and(|c| c == conversation_id) && drop_held(state, sid);
    live || held
}

pub(crate) fn push_held_audio(state: &State, db: &Connection, sid: &str) {
    let (Some(sfu), Some(held)) = (state.sfu.get(), state.stash.lock().unwrap().get(sid).cloned()) else { return };
    let Ok(Some(user)) = crate::db::members::user_by_server_id(db, sid) else { return };
    let (muted, deafened) = user.moderation(crate::time::now_ms());
    sfu.audio_state(&sfu_room_id(state, &held.voice_channel_id), sid, held.is_muted || muted, held.is_deafened || deafened);
}

pub(crate) fn on_peer_joined(state: &State, room: &str, user: &str) {
    if !recognised(state, room, user, true) {
        eprintln!("[Voice] {user} joined {room} on the SFU without asking this server; disconnecting");
        if let Some(sfu) = state.sfu.get() {
            sfu.disconnect_user(room, user);
        }
        return;
    }
    clear_grace(state, user);
    if let Some(sfu) = state.sfu.get() {
        sfu.untrack(user);
        sfu.track(room, user);
        if recognised(state, room, user, false) {
            sfu.admit(room, user);
        }
    }
    push_capabilities(state, room, user, true);
    // A state update sent before the peer existed was lost at the SFU, and a server deafen must hold from the start.
    let joined: Vec<_> = state.clients.lock().unwrap().values().filter(|c| c.server_user_id.as_deref() == Some(user) && c.voice.has_joined_channel).cloned().collect();
    for c in joined.iter().filter(|c| sfu_room_id(state, &c.voice.voice_channel_id) == room) {
        crate::moderation::push_audio(state, c);
    }
}

pub(crate) fn on_peer_left(state: &State, user: &str) {
    state.caps_sent.lock().unwrap().retain(|k, _| !k.ends_with(&format!("|{user}")));
    let in_call = state.clients.lock().unwrap().values().any(|c| c.server_user_id.as_deref() == Some(user) && c.voice.has_joined_channel);
    if in_call {
        return begin_grace(state, user, crate::time::now_ms(), SFU_RECONNECT_GRACE_MS);
    }
    let held = state.stash.lock().unwrap().get(user).map(|s| s.held_at);
    let sfu = state.sfu.get();
    if held.is_none_or(|h| recovering_socket(state, user, h).is_none())
        && let Some(sfu) = sfu
    {
        sfu.untrack(user);
    }
    if held.is_some()
        && let Some(sfu) = sfu
    {
        sfu.request_sync();
    }
}

pub(crate) fn on_sync(state: &State, rooms: &[Value]) {
    let Some(sfu) = state.sfu.get() else { return };
    let prefix = format!("{}_", state.cfg.server_id);
    let mut users: Vec<String> = Vec::new();
    let mut channel_of: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let now = crate::time::now_ms();
    let mut strangers = std::collections::HashSet::new();
    for r in rooms {
        let room_id = r["room_id"].as_str().unwrap_or("");
        let channel = room_id.strip_prefix(&prefix).unwrap_or(room_id).to_string();
        for uid in r["user_ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !recognised(state, room_id, uid, false) {
                let key = format!("{room_id}|{uid}");
                let since = *state.unrecognised.lock().unwrap().entry(key.clone()).or_insert(now);
                strangers.insert(key);
                if now - since >= UNRECOGNISED_MS {
                    eprintln!("[Voice] {uid} is in {room_id} on the SFU but not in that channel here; disconnecting");
                    sfu.disconnect_user(room_id, uid);
                }
                continue;
            }
            if r["held_user_ids"].as_array().is_some_and(|h| h.iter().any(|h| h == uid)) {
                sfu.admit(room_id, uid);
            }
            if !users.iter().any(|u| u == uid) {
                users.push(uid.into());
            }
            channel_of.insert(uid.into(), channel.clone());
            clear_grace(state, uid);
            let tracked = sfu.tracked(uid);
            if tracked.as_ref().is_none_or(|t| t.room_id != room_id) {
                if tracked.is_some() {
                    sfu.untrack(uid);
                }
                sfu.track(room_id, uid);
            }
        }
    }
    state.unrecognised.lock().unwrap().retain(|k, _| strangers.contains(k));
    let has = |u: &str| users.iter().any(|x| x == u);
    let mut changed = false;
    for c in state.clients.lock().unwrap().values_mut() {
        let Some(sid) = c.server_user_id.clone() else { continue };
        if c.voice.has_joined_channel && has(&sid)
            && let Some(ch) = channel_of.get(&sid)
            && c.voice.voice_channel_id != *ch
        {
            c.voice.voice_channel_id = ch.clone();
            changed = true;
        }
    }
    for uid in &users {
        let live = state.clients.lock().unwrap().values().any(|c| c.server_user_id.as_deref() == Some(uid.as_str()) && c.voice.has_joined_channel);
        if live {
            continue;
        }
        let Some(held) = state.stash.lock().unwrap().get(uid).cloned() else { continue };
        let Some(sock) = recovering_socket(state, uid, held.held_at) else { continue };
        let channel = channel_of.get(uid).cloned().unwrap_or(held.voice_channel_id.clone());
        state.stash.lock().unwrap().remove(uid);
        apply_stash(state, &sock, &held, &channel);
        changed = true;
    }
    let held: Vec<(String, Stash)> = state.stash.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    for (uid, s) in held {
        if has(&uid) || (grace_active(state, &uid, now) && recovering_socket(state, &uid, s.held_at).is_some()) {
            continue;
        }
        state.stash.lock().unwrap().remove(&uid);
        changed = true;
        sfu.untrack(&uid);
        if !s.voice_channel_id.is_empty() {
            to_whole_room(state, &room_name(state, &s.voice_channel_id), "voice:peer:left", json!({ "clientId": "", "nickname": s.nickname, "channelId": s.voice_channel_id }));
        }
    }
    let mut stale: Vec<(u64, String)> = state.clients.lock().unwrap().iter().filter(|(_, c)| c.voice.has_joined_channel && !has(c.server_user_id.as_deref().unwrap_or(""))).map(|(id, c)| (c.seq, id.clone())).collect();
    stale.sort();
    for (_, id) in stale {
        let Some(c) = state.clients.lock().unwrap().get(&id).cloned() else { continue };
        let sid = c.server_user_id.clone().unwrap_or_default();
        if grace_active(state, &sid, now) {
            continue;
        }
        changed = true;
        let channel = c.voice.voice_channel_id.clone();
        if let Some(c) = state.clients.lock().unwrap().get_mut(&id) {
            c.voice.has_joined_channel = false;
            c.voice.voice_channel_id.clear();
            c.voice.stream_id.clear();
            c.voice.is_connected_to_voice = false;
            clear_media(&mut c.voice);
        }
        sfu.untrack(&sid);
        let socket = state.sockets.lock().unwrap().get(&id).cloned();
        if let Some(s) = socket {
            if !channel.is_empty() {
                let room = room_name(state, &channel);
                leave_room(state, &s, &room);
                to_room(state, &s, &room, "voice:peer:left", json!({ "clientId": id, "nickname": c.nickname, "channelId": channel }));
            }
            s.emit("voice:channel:joined", false.into());
            s.emit("voice:stream:set", "".into());
            s.emit_args("voice:room:leave", Vec::new());
        }
    }
    if changed {
        crate::members::announce(state);
    }
}

pub(crate) fn push_all_capabilities(state: &State) {
    crate::browser::settle(state);
    let Some(sfu) = state.sfu.get() else { return };
    for (user, t) in sfu.active_users() {
        push_capabilities(state, &t.room_id, &user, false);
    }
}

pub(crate) fn leave_channel(state: &State, socket_id: &str, forget: bool) {
    let Some(c) = state.clients.lock().unwrap().get(socket_id).cloned() else { return };
    let room = room_name(state, &c.voice.voice_channel_id);
    let socket = state.sockets.lock().unwrap().get(socket_id).cloned();
    if let Some(s) = socket {
        leave_room(state, &s, &room);
        s.emit("voice:channel:joined", false.into());
        s.emit("voice:stream:set", "".into());
        s.emit_args("voice:room:leave", Vec::new());
    }
    if let Some(c) = state.clients.lock().unwrap().get_mut(socket_id) {
        let v = &mut c.voice;
        v.has_joined_channel = false;
        v.voice_channel_id.clear();
        v.stream_id.clear();
        v.is_connected_to_voice = false;
    }
    if let (Some(sfu), Some(sid)) = (state.sfu.get(), c.server_user_id.as_deref()) {
        if c.voice.has_joined_channel && !c.voice.voice_channel_id.is_empty() {
            sfu.disconnect_user(&sfu_room_id(state, &c.voice.voice_channel_id), sid);
        }
        sfu.untrack(sid);
    }
    if forget && let Some(sid) = c.server_user_id.as_deref() {
        forget_stash(state, sid);
    }
}

#[cfg(test)]
mod room_kind_tests {
    #[test]
    fn the_browser_joins_calls_where_the_sfu_takes_people() {
        let public = ["wss://sfu.example".to_string()];
        assert_eq!(super::browser_urls("ws://sfu:9092", &public), ["ws://sfu:5005", "wss://sfu.example"]);
        assert_eq!(super::browser_urls("ws://sfu:5005", &public), ["ws://sfu:5005", "wss://sfu.example"]);
        assert_eq!(super::browser_urls("ws://sfu:9092", &["ws://sfu:9092".into()]), ["ws://sfu:5005"]);
    }

    #[test]
    fn only_voice_channels_and_the_configured_one_take_a_call() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("db/schema.sql")).unwrap();
        db.execute_batch("INSERT INTO channels (channel_id, name, type, position, created_at, updated_at) VALUES ('general', 'g', 'text', 0, '', ''), ('lounge', 'l', 'voice', 1, '', '');").unwrap();
        let voice = |configured, id| super::is_voice_channel(&db, configured, id).unwrap();
        assert!(voice(None, "lounge"));
        assert!(!voice(None, "general"));
        assert!(!voice(None, "missing"));
        assert!(voice(None, "voice"), "the default legacy id, not in the table");
        assert!(voice(Some("hangout"), "hangout"), "a configured legacy id, not in the table");
        assert!(!voice(Some("hangout"), "voice"));
    }
}

#[cfg(test)]
mod peer_tests {
    use crate::http::{Client, State};
    use serde_json::json;

    fn member(state: &State, id: &str, seq: u64, room: &str, stream: &str) {
        let mut c = Client { seq, ..Default::default() };
        (c.voice.has_joined_channel, c.voice.voice_channel_id, c.voice.stream_id) = (!room.is_empty(), room.into(), stream.into());
        state.clients.lock().unwrap().insert(id.into(), c);
    }

    fn connected(state: &State, id: &str) -> bool {
        state.clients.lock().unwrap()[id].voice.is_connected_to_voice
    }

    #[test]
    fn a_stream_id_is_a_string_under_the_cap_or_nothing() {
        let id = |v: serde_json::Value| super::stream_id_or_empty(Some(&v));
        assert_eq!(id(json!("x".repeat(128))), "x".repeat(128));
        assert_eq!([id(json!("x".repeat(129))), id(json!(42)), id(json!(true)), super::stream_id_or_empty(None)], ["", "", "", ""], "a number used to come through as text");
    }

    #[test]
    fn the_sfu_keeps_only_peers_this_server_put_in_that_channel() {
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        let (sfu, mut rx) = crate::sfu::attached(&state.cfg.server_id);
        let _ = state.sfu.set(sfu.clone());
        let room = |channel: &str| format!("{}_{channel}", state.cfg.server_id);
        let mut kicked = || {
            let mut out = vec![];
            while let Ok(m) = rx.try_recv() {
                let v: serde_json::Value = serde_json::from_str(m.to_text().unwrap()).unwrap();
                let d: serde_json::Value = serde_json::from_str(v["data"].as_str().unwrap()).unwrap();
                if v["event"] == "disconnect_user" {
                    out.push(format!("{}|{}", d["room_id"].as_str().unwrap(), d["user_id"].as_str().unwrap()));
                }
            }
            out
        };
        let mut c = Client { seq: 1, server_user_id: Some("ua".into()), ..Default::default() };
        c.voice.voice_channel_id = "lounge".into();
        state.clients.lock().unwrap().insert("a".into(), c);

        super::on_peer_joined(&state, &room("lounge"), "ua");
        super::on_peer_joined(&state, &room("doctor:ua"), "ua");
        assert!(kicked().is_empty() && sfu.tracked("ua").is_some(), "a granted join or its own doctor room was refused");
        super::on_peer_joined(&state, &room("lounge"), "stranger");
        super::on_peer_joined(&state, &room("games"), "ua");
        super::on_peer_joined(&state, &room("doctor:ub"), "ua");
        super::on_peer_joined(&state, "other_lounge", "ua");
        assert_eq!(kicked(), [room("lounge|stranger"), room("games|ua"), room("doctor:ub|ua"), "other_lounge|ua".into()]);

        let sync = |users: &[&str]| super::on_sync(&state, &[json!({ "room_id": room("lounge"), "user_ids": users })]);
        sync(&["ua"]);
        assert!(kicked().is_empty(), "a join still on its way was cut short");
        for since in state.unrecognised.lock().unwrap().values_mut() {
            *since -= super::UNRECOGNISED_MS;
        }
        sync(&["ua"]);
        assert_eq!(kicked(), [room("lounge|ua")], "a peer that never said channel_joined stayed in");
        state.clients.lock().unwrap().get_mut("a").unwrap().voice.has_joined_channel = true;
        sync(&["ua"]);
        assert!(kicked().is_empty() && state.unrecognised.lock().unwrap().is_empty());
        state.clients.lock().unwrap().get_mut("a").unwrap().voice = Default::default();
        super::on_peer_joined(&state, &room("lounge"), "ua");
        assert_eq!(kicked(), [room("lounge|ua")], "a peer kicked from voice got back in");
    }

    #[test]
    fn the_sfu_is_told_to_admit_only_members_who_joined_here() {
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        let (sfu, mut rx) = crate::sfu::attached(&state.cfg.server_id);
        let _ = state.sfu.set(sfu.clone());
        let lounge = super::sfu_room_id(&state, "lounge");
        let mut admitted = || {
            let mut out = vec![];
            while let Ok(m) = rx.try_recv() {
                let v: serde_json::Value = serde_json::from_str(m.to_text().unwrap()).unwrap();
                let d: serde_json::Value = serde_json::from_str(v["data"].as_str().unwrap()).unwrap();
                if v["event"] == "user_admit" {
                    out.push(d["user_id"].as_str().unwrap().to_string());
                }
            }
            out
        };
        let mut c = Client { seq: 1, server_user_id: Some("ua".into()), ..Default::default() };
        c.voice.voice_channel_id = "lounge".into();
        state.clients.lock().unwrap().insert("a".into(), c);

        super::on_peer_joined(&state, &lounge, "ua");
        assert!(admitted().is_empty(), "a token alone let the SFU pass sound");
        super::on_sync(&state, &[json!({ "room_id": lounge, "user_ids": ["ua"], "held_user_ids": ["ua"] })]);
        assert!(admitted().is_empty());
        state.clients.lock().unwrap().get_mut("a").unwrap().voice.has_joined_channel = true;
        super::on_sync(&state, &[json!({ "room_id": lounge, "user_ids": ["ua"], "held_user_ids": ["ua"] })]);
        super::on_sync(&state, &[json!({ "room_id": lounge, "user_ids": ["ua"] })]);
        assert_eq!(admitted(), ["ua"], "a lost admit wasn't sent again, or one was sent for nobody held");
        super::on_peer_joined(&state, &lounge, "ua");
        assert_eq!(admitted(), ["ua"], "a member back on the SFU stayed held");

        state.clients.lock().unwrap().get_mut("a").unwrap().voice.has_joined_channel = false;
        super::on_peer_joined(&state, &lounge, "ua");
        assert!(admitted().is_empty());
    }

    #[test]
    fn a_held_call_is_muted_and_ended_like_a_live_one() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let db = crate::db::open(&dir).unwrap();
        let sid = crate::db::members::upsert_user(&db, "acct-ada", "Ada", None, 0).unwrap().server_user_id;
        db.execute("UPDATE users SET is_server_muted = 1 WHERE server_user_id = ?", [&sid]).unwrap();
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        let (sfu, mut rx) = crate::sfu::attached(&state.cfg.server_id);
        let _ = state.sfu.set(sfu.clone());
        let mut c = Client::default();
        (c.voice.has_joined_channel, c.voice.voice_channel_id) = (true, "lounge".into());
        state.stash.lock().unwrap().insert(sid.clone(), super::stash_of(&c, 0));
        let room = super::sfu_room_id(&state, "lounge");
        sfu.track(&room, &sid);

        super::push_held_audio(&state, &db, &sid);
        assert_eq!(super::held_channel(&state, &sid).as_deref(), Some("lounge"));
        assert!(super::drop_held(&state, &sid) && !super::drop_held(&state, &sid));
        assert!(super::held_channel(&state, &sid).is_none() && sfu.tracked(&sid).is_none());
        let mut sent = vec![];
        while let Ok(m) = rx.try_recv() {
            let v: serde_json::Value = serde_json::from_str(m.to_text().unwrap()).unwrap();
            let d: serde_json::Value = serde_json::from_str(v["data"].as_str().unwrap()).unwrap();
            sent.push((v["event"].as_str().unwrap().to_string(), d["is_muted"].clone(), d["room_id"].clone()));
        }
        assert_eq!(sent, [("user_audio_control".into(), json!(true), json!(room)), ("disconnect_user".into(), json!(null), json!(room))]);
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stream_takes_a_seat_only_with_a_grant_or_a_held_call() {
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        let (sfu, _rx) = crate::sfu::attached(&state.cfg.server_id);
        let _ = state.sfu.set(sfu.clone());
        let user = |id: &str, room: &str| {
            let mut c = Client { server_user_id: Some("ua".into()), ..Default::default() };
            c.voice.voice_channel_id = room.into();
            state.clients.lock().unwrap().insert(id.into(), c);
            crate::socket::Conn::test(id)
        };
        let a = user("a", "");
        super::stream_set(&state, &a, &json!("s1"));
        assert!(sfu.tracked("ua").is_none() && state.clients.lock().unwrap()["a"].voice.stream_id.is_empty(), "a socket with no grant took a seat");

        state.clients.lock().unwrap().get_mut("a").unwrap().voice.voice_channel_id = "lounge".into();
        super::stream_set(&state, &a, &json!("s1"));
        assert_eq!(sfu.tracked("ua").map(|t| t.room_id), Some("ua:s1".into()));

        state.clients.lock().unwrap().get_mut("a").unwrap().voice.has_joined_channel = true;
        let gone = state.clients.lock().unwrap().remove("a").unwrap();
        assert!(super::socket_gone(&state, &a, &gone));
        sfu.untrack("ua");
        let b = user("b", "");
        super::stream_set(&state, &b, &json!("s1"));
        assert_eq!(sfu.tracked("ua").map(|t| t.room_id), Some("ua:s1".into()), "the reconnected socket lost its seat");
        assert_eq!(state.clients.lock().unwrap()["b"].voice.stream_id, "s1");
    }

    #[test]
    fn a_stream_set_after_the_sfu_saw_the_peer_keeps_its_room() {
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        let (sfu, _rx) = crate::sfu::attached(&state.cfg.server_id);
        let _ = state.sfu.set(sfu.clone());
        let lounge = super::sfu_room_id(&state, "lounge");
        let mut c = Client { server_user_id: Some("ua".into()), ..Default::default() };
        c.voice.voice_channel_id = "lounge".into();
        state.clients.lock().unwrap().insert("a".into(), c);
        super::on_peer_joined(&state, &lounge, "ua");
        super::stream_set(&state, &crate::socket::Conn::test("a"), &json!("s1"));
        assert_eq!(sfu.tracked("ua").map(|t| t.room_id), Some(lounge), "channel_joined can't admit until the next sync");

        sfu.untrack("ua");
        sfu.track(&super::sfu_room_id(&state, "den"), "ua");
        super::stream_set(&state, &crate::socket::Conn::test("a"), &json!("s2"));
        assert_eq!(sfu.tracked("ua").map(|t| t.room_id), Some("ua:s2".into()), "a peer still in another room kept it");
    }

    #[test]
    fn only_someone_in_the_same_call_reports_a_peer() {
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        member(&state, "a", 1, "lounge", "stream-a");
        member(&state, "b", 2, "lounge", "stream-b");
        member(&state, "c", 3, "games", "stream-c");
        member(&state, "d", 4, "", "");
        member(&state, "e", 5, "", "");
        super::peer_connected(&state, "a", &json!("stream-b"), true);
        assert!(connected(&state, "b"));
        super::peer_connected(&state, "c", &json!("stream-b"), false);
        super::peer_connected(&state, "d", &json!("stream-b"), false);
        assert!(connected(&state, "b"));
        super::peer_connected(&state, "a", &json!(""), true);
        super::peer_connected(&state, "a", &json!("stream-c"), true);
        assert!(!connected(&state, "e") && !connected(&state, "c"));
        super::peer_connected(&state, "a", &json!("stream-b"), false);
        assert!(!connected(&state, "b"));
    }
}
