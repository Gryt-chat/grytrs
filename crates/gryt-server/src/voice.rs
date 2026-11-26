//! Joining and leaving voice: `socket/handlers/voice.ts`, with `voiceCapabilities.ts`,
//! `voiceRooms.ts`, `screenShares.ts` and `blockedInVoice.ts`'s hidden peers.
//! The reconnect stash and the SFU sync are `voiceStash.ts` and `setupSFUSync`. shortcut: no rate limits until slice 8.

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
    if !joining && !sid.is_empty() {
        forget_stash(state, &sid);
        if let Some(sfu) = sfu {
            sfu.untrack(&sid);
        }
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
        resume_held_voice(state, conn, room);
        let db = state.db.as_ref().unwrap().lock().unwrap();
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
pub(crate) fn sync_hidden_peers(state: &State, db: &Connection, sid: &str) -> rusqlite::Result<()> {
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

const VOICE_RECOVERY_GRACE_MS: i64 = 45_000;
const SFU_RECONNECT_GRACE_MS: i64 = 10_000;

/// A dropped socket's call, held against the member: the stream id is why a sync can't rebuild it.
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

/// `voiceStateOf`.
fn stash_of(c: &Client, now: i64) -> Stash {
    let v = &c.voice;
    Stash {
        voice_channel_id: v.voice_channel_id.clone(), stream_id: v.stream_id.clone(), nickname: c.nickname.clone(), screen_share_enabled: v.screen_share_enabled,
        screen_share_video_stream_id: v.screen_share_video_stream_id.clone(), screen_share_audio_stream_id: v.screen_share_audio_stream_id.clone(),
        camera_enabled: v.camera_enabled, camera_stream_id: v.camera_stream_id.clone(), is_muted: v.is_muted, is_deafened: v.is_deafened, held_at: now,
    }
}

/// Never shortens one already running, so a short wait inside a recovery keeps the long one.
fn begin_grace(state: &State, sid: &str, now: i64, duration: i64) {
    if sid.is_empty() {
        return;
    }
    let mut g = state.grace.lock().unwrap();
    let until = g.get(sid).copied().unwrap_or(0).max(now + duration);
    g.insert(sid.into(), until);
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

/// So the next sync can't put back somebody who left on purpose while their media closes.
fn forget_stash(state: &State, sid: &str) {
    state.stash.lock().unwrap().remove(sid);
    clear_grace(state, sid);
}

/// `recoveringSocketId`: the newest socket of theirs, not in a call, that connected after the drop.
fn recovering_socket(state: &State, sid: &str, held_at: i64) -> Option<Conn> {
    let clients = state.clients.lock().unwrap();
    let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    sockets.sort_by_key(|c| c.seq);
    sockets.into_iter().filter(|s| clients.get(&s.id).is_some_and(|c| c.server_user_id.as_deref() == Some(sid) && !c.voice.has_joined_channel) && s.connected_at >= held_at).last()
}

/// `applyVoiceState`: puts a held call back on a socket. No `voice:peer:joined`, since nobody
/// was told they left.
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

/// `io.to(room).emit`: everybody in the room.
fn to_whole_room(state: &State, room: &str, event: &str, payload: Value) {
    let rooms = state.rooms.lock().unwrap();
    let mut s: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| rooms.get(&c.id).is_some_and(|r| r.contains(room))).cloned().collect();
    drop(rooms);
    s.sort_by_key(|c| c.seq);
    for c in s {
        c.emit(event, payload.clone());
    }
}

/// `resumeHeldVoice`: asking for the channel again after a drop is the sure sign the app is
/// still in that call. A reload never asks, so it's never put back.
fn resume_held_voice(state: &State, conn: &Conn, channel: &str) {
    let Some(c) = client(state, conn) else { return };
    let Some(sid) = c.server_user_id.clone() else { return };
    let Some(held) = state.stash.lock().unwrap().remove(&sid) else { return };
    if held.voice_channel_id != channel {
        // Gone somewhere else, so the channel they dropped out of hears it now.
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

/// `removeFromVoice`: out of the call on the server's say. The SFU, the room and the socket
/// are all told. TS leaves `screenShares` as it was here (GRYT-2303).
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

/// Every socket of a member, out of voice.
pub(crate) fn remove_member_from_voice(state: &State, matches: impl Fn(&Client) -> bool) {
    let mut ids: Vec<(u64, String)> = state.clients.lock().unwrap().iter().filter(|(_, c)| matches(c)).map(|(id, c)| (c.seq, id.clone())).collect();
    ids.sort();
    for (_, id) in ids {
        remove_from_voice(state, &id);
    }
}

/// `endOneToOneCall`: a block ends their one-to-one call, the ring and both of them in the room.
pub(crate) fn end_one_to_one_call(state: &State, a: &str, b: &str) {
    let pair = crate::dm::direct_conversation_id(a, b);
    crate::calls::withdrawn(state, &pair);
    remove_member_from_voice(state, |c| matches!(c.server_user_id.as_deref(), Some(s) if s == a || s == b) && c.voice.has_joined_channel && c.voice.voice_channel_id == pair);
}

/// `disconnect_members`, and only somebody ranked below you.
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
        if st.rank <= crate::permissions::effective_standing(&db, target, None).rank {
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
            conn.emit("server:error", json!({ "error": "not_found", "message": "User is not in a voice channel." }));
            return Ok(());
        };
        // A deliberate leave: no reconnect protection, or a just-recovered user ignores the kick.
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
        // Before the lists: TS sends those after its synchronous emits.
        conn.emit("voice:disconnect:success", json!({ "targetServerUserId": target }));
        crate::members::announce(state);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("voice:disconnect:user failed {e}");
        conn.emit("server:error", json!({ "error": "disconnect_failed", "message": "Failed to disconnect user." }));
    }
}

/// The socket went. A call is held rather than ended, whatever took the socket: the SFU
/// decides when it's over. Returns whether a call was held.
pub(crate) fn socket_gone(state: &State, conn: &Conn, c: &Client) -> bool {
    let Some(sid) = c.server_user_id.clone().filter(|s| !s.is_empty() && !s.starts_with("temp_")) else { return false };
    let sfu = state.sfu.get();
    if c.voice.has_joined_channel {
        state.stash.lock().unwrap().insert(sid.clone(), stash_of(c, crate::time::now_ms()));
        begin_grace(state, &sid, crate::time::now_ms(), VOICE_RECOVERY_GRACE_MS);
        crate::members::announce(state);
        // The SFU may have dropped the peer first, and then no peer_left is coming.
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

/// An unregistered socket that was somehow in a room still tells it it's gone.
pub(crate) fn left_on_disconnect(state: &State, conn: &Conn, c: &Client) {
    let room = room_name(state, &c.voice.voice_channel_id);
    to_room(state, conn, &room, "voice:peer:left", json!({ "clientId": conn.id, "nickname": c.nickname, "channelId": c.voice.voice_channel_id }));
}

/// `pushVoiceCapabilitiesFor` and `pushVoiceCapabilities`: what the SFU lets a member send,
/// told again whenever it may have moved. The doctor's room always speaks.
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
    // The SFU already stopped forwarding it; this makes the member list say so.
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
        if !refs.contains(&CAP_SPEAK) && !c.voice.is_muted {
            c.voice.is_muted = true;
            changed = true;
        }
    }
    if changed {
        crate::members::sync_all_clients(state);
    }
}

/// The SFU has the peer, so any recovery is over and the seat follows it here.
pub(crate) fn on_peer_joined(state: &State, room: &str, user: &str) {
    clear_grace(state, user);
    if let Some(sfu) = state.sfu.get() {
        sfu.untrack(user);
        sfu.track(room, user);
    }
    push_capabilities(state, room, user, true);
}

/// Takes nobody out: switching channels closes the old peer first. The sync decides.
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

/// `onSyncResponse`: the SFU's list of who has media is the truth, and this server follows it.
pub(crate) fn on_sync(state: &State, rooms: &[Value]) {
    let Some(sfu) = state.sfu.get() else { return };
    let prefix = format!("{}_", state.cfg.server_id);
    let mut users: Vec<String> = Vec::new();
    let mut channel_of: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for r in rooms {
        let room_id = r["room_id"].as_str().unwrap_or("");
        let channel = room_id.strip_prefix(&prefix).unwrap_or(room_id).to_string();
        for uid in r["user_ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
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
    // Put back anyone the SFU carries that the socket layer lost.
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
    // Gone for good, so drop what's held, or a later reconnect puts them back into a call that ended.
    let now = crate::time::now_ms();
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
    // Anybody this server has in a call that the SFU no longer knows.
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

/// `pushVoiceCapabilities`: everyone in voice, after a change that can move what they may do.
pub(crate) fn push_all_capabilities(state: &State) {
    let Some(sfu) = state.sfu.get() else { return };
    for (user, t) in sfu.active_users() {
        push_capabilities(state, &t.room_id, &user, false);
    }
}

/// Out of a channel they may no longer see, or one being deleted: the room and the socket are
/// told, the SFU stops tracking them, and no peer hears a leave. `forget` drops the held call too.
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
        sfu.untrack(sid);
    }
    if forget && let Some(sid) = c.server_user_id.as_deref() {
        forget_stash(state, sid);
    }
}
