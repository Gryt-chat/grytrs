//! Joining and leaving voice: `socket/handlers/voice.ts`, with `voiceCapabilities.ts`,
//! `voiceRooms.ts`, `screenShares.ts` and `blockedInVoice.ts`'s hidden peers.
//! shortcut: no reconnect stash or recovery grace, no rate limits, until slices 7c and 8.

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::http::{Client, State};
use crate::sfu::{CAP_SHARE_SCREEN, CAP_SHARE_VIDEO, CAP_SPEAK, CAP_VIDEO_CHECKED};
use crate::socket::Conn;

const MAX_SCREEN_SHARES: usize = 8;
const MAX_ID_LENGTH: usize = 128;

/// The socket.io room a voice channel's participants are joined to.
fn room_name(state: &State, channel_id: &str) -> String {
    format!("voice:{}:{channel_id}", state.cfg.server_id)
}

/// The room id the SFU knows the channel by.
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

/// `mayInChannel` against a room, the socket's own one by default.
fn may_in_room(db: &Connection, c: Option<&Client>, permission: &'static str, room: &str) -> bool {
    crate::permissions::may_in_channel(db, room, c.and_then(|c| c.server_user_id.as_deref()), permission, c.and_then(|c| c.gryt_user_id.as_deref()))
}

fn room_error(conn: &Conn, v: Value) {
    conn.emit("voice:room:error", v);
}

/// `session:restore` and the voice re-announce race, and `forbidden` is the one answer a
/// client won't retry. Its own code, which backs off.
fn refused_as_unidentified(conn: &Conn, c: Option<&Client>) -> bool {
    if identified(c).is_some() {
        return false;
    }
    room_error(conn, json!({ "error": "unidentified", "message": "Still working out who you are — try again in a moment.", "retryAfterMs": 2000 }));
    true
}

/// `socket.to(room).emit`: everybody in the room but this socket.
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

/// What a member's SFU token carries in one channel. The token and every later push come
/// from here, so the two can't disagree.
pub(crate) fn capabilities(db: &Connection, state: &State, channel_id: &str, sid: Option<&str>, gryt: Option<&str>) -> Vec<String> {
    let may = |p: &'static str| crate::permissions::may_in_channel(db, channel_id, sid, p, gryt);
    let mut caps: Vec<String> = Vec::new();
    if may("speak") {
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
    let stream = if p.is_object() { p.get("streamId").filter(|v| crate::js::truthy(Some(v))).map(crate::js::string).unwrap_or_default() } else { String::new() };
    // Turning a camera off is never refused, or a permission taken mid-call couldn't be undone.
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

/// `screenSharesFrom`: `shares` from an app that shares several windows, else the single pair.
fn screen_shares(p: &Value) -> Vec<Value> {
    let Some(o) = p.as_object() else { return Vec::new() };
    let single = [json!({ "videoStreamId": o.get("videoStreamId"), "audioStreamId": o.get("audioStreamId") })];
    let raw: &[Value] = o.get("shares").and_then(Value::as_array).map_or(&single, |a| a.as_slice());
    let id = |v: Option<&Value>| v.and_then(Value::as_str).filter(|s| crate::js::len(s) <= MAX_ID_LENGTH).map(String::from);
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
    let field = |k: &str| if p.is_object() { p.get(k).filter(|v| crate::js::truthy(Some(v))).map(crate::js::string).unwrap_or_default() } else { String::new() };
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

/// `join_voice` without `speak` records them as muted rather than refusing, so mute still works.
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
    update(state, conn, |c| {
        c.voice.is_muted = muted;
        c.voice.is_deafened = crate::js::truthy(p.get("isDeafened"));
        c.voice.is_afk = crate::js::truthy(p.get("isAFK"));
        now = Some(c.clone());
    });
    crate::members::sync_all_clients(state);
    if let (Some(sfu), Some(c)) = (state.sfu.get(), now.filter(|c| c.voice.has_joined_channel)) {
        let v = &c.voice;
        sfu.audio_state(&sfu_room_id(state, &v.voice_channel_id), c.server_user_id.as_deref().unwrap_or(""), v.is_muted || c.is_server_muted, v.is_deafened || c.is_server_deafened);
    }
}

/// Not part of `voice:state:update`, which rebuilds the member list: this arrives several
/// times a second per camera, and isn't stored.
pub(crate) fn framing(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn).filter(|c| c.voice.has_joined_channel && !c.voice.voice_channel_id.is_empty()) else { return };
    let clamp = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(0.5, |n| n.clamp(0.0, 1.0));
    to_room(state, conn, &room_name(state, &c.voice.voice_channel_id), "voice:framing", json!({ "clientId": conn.id, "x": clamp(p.get("x")), "y": clamp(p.get("y")) }));
}

/// The stream a joined client announces. A second device joining takes the seat from the first.
pub(crate) fn stream_set(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn) else { return };
    let Some(stream) = p.as_str() else { return };
    let joining = !stream.is_empty();
    let sid = c.server_user_id.clone().unwrap_or_default();
    let sfu = state.sfu.get();
    if joining && !sid.is_empty() {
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
        if let Some(sfu) = sfu {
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
    if !joining && !sid.is_empty()
        && let Some(sfu) = sfu
    {
        sfu.untrack(&sid);
    }
    crate::members::announce(state);
}

fn public_urls(state: &State) -> (Value, Value) {
    (state.cfg.sfu_hosts.first().cloned().into(), json!(state.cfg.sfu_hosts))
}

/// A room of one, because reaching the SFU over HTTP proves nothing.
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
    // Always allowed to speak: hearing your own microphone back is the point.
    conn.emit("voice:doctor:granted", json!({ "room_id": room, "join_token": sfu.join_token(&room, &sid, &[CAP_SPEAK]), "sfu_url": url, "sfu_urls": urls, "timestamp": crate::time::now_ms() }));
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
        // A DM's id is computable from a member list, so whether it's theirs comes first.
        let kind = match crate::chat::conversation_access(&db, room, &sid)? {
            Err(refusal) => {
                let mut r = json!({ "error": refusal["error"], "message": refusal["message"] });
                if refusal["error"] == "unavailable" {
                    r["retryAfterMs"] = 3000.into();
                }
                return Ok(Some(r));
            }
            Ok(k) => k,
        };
        let group = crate::db::messages::conversation_kind(&db, room)?.as_deref() == Some("group");
        if kind == "dm" && !group {
            let members = crate::dm::member_ids(&db, room)?;
            let mut blocked = crate::db::messages::blockers_of_sender(&db, &sid)?;
            blocked.extend(crate::db::messages::blocked_server_ids_for(&db, &sid)?);
            // The answer a stranger gets, so a block isn't given away.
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
        // The room's answer alone, so an allow opens a room to a role without join_voice elsewhere.
        if !may_in_room(&db, c.as_ref(), "join_voice", room) {
            let message = if kind == "channel" { "You do not have permission to join this voice channel." } else { "You do not have permission to join voice on this server." };
            return Ok(Some(json!({ "error": "forbidden", "message": message, "permission": "join_voice" })));
        }
        let Some(sfu) = state.sfu.get() else { return Ok(Some("Voice service unavailable".into())) };
        if !sfu.connected() {
            return Ok(Some("Voice service temporarily unavailable".into()));
        }
        if let Some(limit) = state.cfg.voice_seat_limit {
            // Their own seat isn't another one: a switch or a re-announce keeps it.
            let active = sfu.active_users();
            let used = active.len() as i64 - i64::from(active.contains_key(&sid));
            if used >= limit {
                return Ok(Some(json!({ "error": "server_full", "message": format!("No seats left ({used}/{limit})."), "used": used, "max": limit })));
            }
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
        // A camera or share carried in from the last room answers to this one, quietly.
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
        let (url, urls) = public_urls(state);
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

/// The SFU keeps who a member blocked per user and room, so every join into a call sends it.
fn sync_hidden_peers(state: &State, db: &Connection, sid: &str) -> rusqlite::Result<()> {
    let Some(sfu) = state.sfu.get() else { return Ok(()) };
    let call = state.clients.lock().unwrap().values().find(|c| c.server_user_id.as_deref() == Some(sid) && c.voice.has_joined_channel && is_conversation_id(&c.voice.voice_channel_id)).map(|c| c.voice.voice_channel_id.clone());
    if let Some(room) = call {
        let hidden: Vec<String> = crate::db::messages::blocked_server_ids_for(db, sid)?.into_iter().collect();
        sfu.hidden_peers(&sfu_room_id(state, &room), sid, &hidden);
    }
    Ok(())
}

/// What puts somebody in the member list's voice view. Joining is refused, leaving never is.
pub(crate) fn channel_joined(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = client(state, conn) else { return };
    let was = c.voice.has_joined_channel;
    let joining = crate::js::truthy(Some(p));
    let channel = c.voice.voice_channel_id.clone();
    let room = if channel.is_empty() { String::new() } else { room_name(state, &channel) };
    // A switch announces a join while already in one, so the flag doesn't move.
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
        // Answering is joining the room; there is no `call:accept`.
        if is_conversation_id(&channel)
            && let Some(sid) = &c.server_user_id
        {
            crate::calls::answered(state, &channel, sid);
        }
    } else if !room.is_empty() {
        leave_room(state, conn, &room);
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
    // Last: TS sends the client list after its synchronous emits.
    crate::members::sync_all_clients(state);
}

/// The browser's media connection came up or went down, by stream id.
pub(crate) fn peer_connected(state: &State, p: &Value, up: bool) {
    let Some(stream) = p.as_str() else { return };
    let found = {
        let mut clients = state.clients.lock().unwrap();
        let mut ids: Vec<(u64, String)> = clients.iter().filter(|(_, c)| c.voice.stream_id == stream).map(|(id, c)| (c.seq, id.clone())).collect();
        ids.sort();
        ids.first().and_then(|(_, id)| clients.get_mut(id)).map(|c| c.voice.is_connected_to_voice = up).is_some()
    };
    if found {
        crate::members::announce(state);
    }
}
