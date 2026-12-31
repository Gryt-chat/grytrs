use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::db::{channels, members, roles};
use crate::http::{Client, State};
use crate::permissions::{self, PERMISSIONS};
use crate::socket::Conn;

const DEFAULT_AVATAR_MAX_BYTES: i64 = 8 * 1024 * 1024;
const DEFAULT_UPLOAD_MAX_BYTES: i64 = 25 * 1024 * 1024;

fn public_voice_room<'a>(id: &'a str, visible: Option<&HashSet<&str>>) -> &'a str {
    if id.starts_with("dm_") || visible.is_some_and(|v| !v.contains(id)) { "" } else { id }
}

pub(crate) fn public_client_list(clients: &HashMap<String, Client>, visible: Option<&HashSet<&str>>) -> Map<String, Value> {
    let mut joined: Vec<(&String, &Client)> = clients
        .iter()
        .filter(|(_, c)| !c.browser)
        .filter(|(_, c)| c.server_user_id.as_deref().is_some_and(|s| !s.is_empty() && !s.starts_with("temp_")))
        .collect();
    joined.sort_by_key(|(_, c)| c.seq);
    joined
        .into_iter()
        .map(|(id, c)| {
            let v = &c.voice;
            let record = json!({
                "serverUserId": c.server_user_id, "nickname": c.nickname, "isMuted": v.is_muted, "isDeafened": v.is_deafened,
                "isServerMuted": c.is_server_muted, "isServerDeafened": c.is_server_deafened, "isAFK": v.is_afk,
                "streamID": v.stream_id, "hasJoinedChannel": v.has_joined_channel,
                "voiceChannelId": public_voice_room(&v.voice_channel_id, visible), "isConnectedToVoice": v.is_connected_to_voice,
                "cameraEnabled": v.camera_enabled, "cameraStreamID": v.camera_stream_id, "screenShareEnabled": v.screen_share_enabled,
                "screenShareVideoStreamID": v.screen_share_video_stream_id, "screenShareAudioStreamID": v.screen_share_audio_stream_id,
                "screenShares": v.screen_shares,
            });
            (id.clone(), record)
        })
        .chain(crate::discord::voice_participants::all().into_iter().filter_map(|p| {
            let room = public_voice_room(&p.channel_id, visible);
            (!room.is_empty()).then(|| (format!("discord-voice:{}", p.server_user_id), crate::discord::voice_participants::record(&p, room)))
        }))
        .collect()
}

pub(crate) fn video_ceiling(raw: Option<&str>) -> Option<Value> {
    let s = crate::js::trim(raw?).to_lowercase();
    let (h, f) = s.split_once('p')?;
    let digits = |t: &str, r: std::ops::RangeInclusive<usize>| r.contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(h, 3..=4) || !digits(f, 2..=3) {
        return None;
    }
    let (height, fps): (i64, f64) = (h.parse().ok()?, f.parse().ok()?);
    let base = match height {
        2160 => 20_000_000.0,
        1440 => 12_000_000.0,
        1080 => 6_000_000.0,
        720 => 3_000_000.0,
        480 => 1_500_000.0,
        360 => 800_000.0,
        _ => return None,
    };
    if !(1.0..=240.0).contains(&fps) {
        return None;
    }
    let bps = (base * (fps / 30.0).powf(0.7)).min(50_000_000.0);
    Some(json!({ "maxHeight": height, "maxFps": fps as i64, "maxKbps": (bps * 1.25 / 1000.0).round() as i64 }))
}

fn public_host(external: Option<&str>) -> Option<String> {
    let raw = crate::js::trim(external?);
    let (scheme, rest) = match raw.find("://") {
        Some(i) if i > 0 && raw[..i].bytes().all(|b| b.is_ascii_alphabetic()) => (raw[..i].to_lowercase(), &raw[i + 3..]),
        _ => ("http".into(), raw),
    };
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.to_lowercase();
    let default_port = match scheme.as_str() {
        "http" | "ws" => ":80",
        "https" | "wss" => ":443",
        _ => "",
    };
    let host = host.strip_suffix(default_port).filter(|_| !default_port.is_empty()).unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_string())
}

const WRITE_EVENTS: &[&str] = &[
    "chat:send", "chat:edit", "chat:react", "chat:pin", "poll:vote", "thread:create", "forum:topic:create", "mls:send", "readme:save", "readme:set",
    "dm:group:create", "server:channels:upsert", "server:sidebar:item:upsert", "server:invites:create",
];

pub(crate) fn plan_message(mode: &str) -> &'static str {
    match mode {
        "read_only" => "This server is read-only until its plan is renewed. You can still read and talk in voice.",
        _ => "This server is paused until its owner renews its plan.",
    }
}

pub(crate) fn refused_by_plan(state: &State, conn: &Conn, event: &str, payload: &Value) -> bool {
    let Some(cfg) = state.db.as_ref().and_then(|db| members::server_config(&db.lock().unwrap()).ok().flatten()) else { return false };
    let refused = match cfg.plan_mode {
        "paused" => {
            let who = state.clients.lock().unwrap().get(&conn.id).filter(|c| c.server_user_id.as_deref().is_some_and(|s| !s.starts_with("temp_"))).and_then(|c| Some((c.server_user_id.clone()?, c.gryt_user_id.clone()?))).filter(|(_, g)| !g.is_empty());
            let db = state.db.as_ref().map(|d| d.lock().unwrap());
            !who.zip(db).is_some_and(|((sid, gryt), db)| permissions::effective_standing(&db, &sid, Some(&gryt)).is_owner)
        }
        "read_only" => WRITE_EVENTS.contains(&event),
        _ => false,
    };
    if refused {
        let mut error = json!({ "error": cfg.plan_mode, "message": plan_message(cfg.plan_mode) });
        // A chat event fails its own pending row, by nonce when it has one.
        match payload.get("nonce").and_then(Value::as_str) {
            _ if !event.starts_with("chat:") => {
                error["event"] = event.into();
                conn.emit("server:plan_mode", error)
            }
            Some(n) => conn.emit_args("chat:error", vec![error, json!({ "nonce": n })]),
            None => conn.emit("chat:error", error),
        }
    }
    refused
}

fn fallback_channels(state: &State) -> (Vec<Value>, Vec<Value>) {
    let voice_id = state.cfg.voice_channel_id.clone().unwrap_or("voice".into());
    let channels = vec![
        json!({ "name": "General", "type": "text", "id": "general", "description": "General text chat" }),
        json!({ "name": "Random", "type": "text", "id": "random", "description": "Random discussions and off-topic chat" }),
        json!({ "name": state.cfg.voice_channel_name.clone().unwrap_or("Voice Chat".into()), "type": "voice", "id": voice_id }),
    ];
    let items = channels.iter().enumerate().map(|(i, c)| json!({ "id": format!("sb_fallback_{}", c["id"].as_str().unwrap()), "kind": "channel", "position": (i + 1) * 10, "channelId": c["id"] })).collect();
    (channels, items)
}

fn put<T: Into<Value>>(m: &mut Map<String, Value>, k: &str, v: Option<T>) {
    if let Some(v) = v {
        m.insert(k.into(), v.into());
    }
}

fn sidebar_for(db: &rusqlite::Connection, state: &State, sid: &str, gryt: Option<&str>) -> rusqlite::Result<(Vec<Value>, Vec<Value>, HashSet<String>)> {
    channels::ensure_default_sidebar_items(db, &state.cfg, crate::time::now_ms())?;
    let (all_items, all_channels) = (channels::list_sidebar_items(db)?, channels::list_channels(db)?);
    let scopes: HashMap<String, Option<String>> = channels::resolve_scopes(&all_channels, &all_items).into_iter().map(|(id, r)| (id, r.scope_id)).collect();
    let held: HashMap<String, Vec<&str>> = permissions::channel_permissions_by_channel(db, Some(sid), gryt).into_iter().collect();
    let allowing = |p: &str| held.iter().filter(|(_, l)| l.contains(&p)).map(|(id, _)| id.clone()).collect::<HashSet<String>>();
    let (visible, postable, joinable) = (allowing("read_messages"), allowing("send_messages"), allowing("join_voice"));
    let keep = permissions::keeps_empty_folders(db, Some(sid), gryt);
    let items = permissions::visible_sidebar_items(&all_items, &visible.iter().map(String::as_str).collect(), keep);

    let sidebar = items.iter().map(|it| {
        let mut m = Map::new();
        m.insert("id".into(), it.item_id.clone().into());
        m.insert("kind".into(), it.kind.into());
        m.insert("position".into(), it.position.into());
        put(&mut m, "channelId", it.channel_id.clone());
        put(&mut m, "spacerHeight", it.spacer_height);
        put(&mut m, "label", it.label.clone());
        put(&mut m, "parentItemId", it.parent_item_id.clone());
        Value::Object(m)
    }).collect();
    let by_id: HashMap<&str, &channels::Channel> = all_channels.iter().map(|c| (c.channel_id.as_str(), c)).collect();
    let record = |c: &channels::Channel| {
        let mut m = Map::new();
        m.insert("id".into(), c.channel_id.clone().into());
        m.insert("name".into(), c.name.clone().into());
        m.insert("type".into(), c.kind.into());
        put(&mut m, "description", c.description.clone());
        m.insert("requirePushToTalk".into(), c.require_push_to_talk.into());
        m.insert("disableRnnoise".into(), c.disable_rnnoise.into());
        put(&mut m, "maxBitrate", c.max_bitrate);
        m.insert("eSportsMode".into(), c.esports_mode.into());
        m.insert("textInVoice".into(), c.text_in_voice.into());
        let readme = crate::readme::describe(db, &c.channel_id).unwrap_or_default();
        m.insert("layout".into(), if readme.is_some() { "readme" } else { c.layout }.into());
        m.insert("automated".into(), c.automated.into());
        m.insert("defaultNotificationLevel".into(), c.notification_level().into());
        m.insert("forumTags".into(), c.forum_tags.clone().into());
        m.insert("poster".into(), c.poster.clone().into());
        m.insert("color".into(), c.color.clone().into());
        m.insert("icon".into(), c.icon.clone().into());
        m.insert("permissionScopeId".into(), scopes.get(&c.channel_id).cloned().flatten().into());
        m.insert("canSend".into(), (readme.is_none() && postable.contains(&c.channel_id)).into());
        put(&mut m, "readme", readme);
        m.insert("canJoin".into(), joinable.contains(&c.channel_id).into());
        m.insert("myPermissions".into(), json!(held.get(&c.channel_id).cloned().unwrap_or_default()));
        Value::Object(m)
    };
    let mut chans: Vec<Value> = items
        .iter()
        .filter(|it| it.kind == "channel")
        .filter_map(|it| it.channel_id.as_deref().filter(|c| !c.is_empty()).and_then(|c| by_id.get(c)))
        .map(|c| record(c))
        .collect();
    if chans.is_empty() {
        chans = all_channels.iter().filter(|c| visible.contains(&c.channel_id)).map(record).collect();
    }
    Ok((sidebar, chans, visible))
}

pub(crate) fn send_details(state: &State, conn: &Conn) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| c.gryt_user_id.as_deref().is_some_and(|g| !g.is_empty()));
    let Some(client) = client else {
        return conn.emit("server:details", json!({ "error": "join_required", "message": "Please join the server first" }));
    };
    let Some(db) = &state.db else {
        return conn.emit("server:error", "Failed to get server details".into());
    };
    let db = db.lock().unwrap();
    let sid = client.server_user_id.clone().unwrap_or_default();
    let gryt = client.gryt_user_id.as_deref();

    let (sidebar, chans, visible) = match sidebar_for(&db, state, &sid, gryt) {
        Ok(r) => r,
        Err(_) => {
            let _ = channels::ensure_default_channels(&db, &state.cfg, crate::time::now_ms());
            let (c, i) = fallback_channels(state);
            (i, c, HashSet::new())
        }
    };

    let mut name = state.cfg.server_name.clone().unwrap_or("Unknown Server".into());
    let mut description = state.cfg.description.clone().unwrap_or("A Gryt server".into());
    let (mut icon, mut avatar_max, mut upload_max) = (None, DEFAULT_AVATAR_MAX_BYTES, DEFAULT_UPLOAD_MAX_BYTES);
    let (mut external_emojis, mut plan_mode, mut stored_video_max, mut video_profiles) = (false, "active", None, true);
    let mut keep_emojis = false;
    let mut is_main_owner = false;
    let (mut is_owner, mut role, mut role_ids, mut perms) = (false, members::FALLBACK_ROLE_ID.to_string(), Vec::new(), Vec::new());
    let mut role_defs = Vec::new();
    let mut gate = None;
    let mut theme = None;
    if let Ok(cfg) = members::server_config(&db) {
        if let Some(c) = &cfg {
            name = c.display_name.clone().filter(|s| !s.is_empty()).unwrap_or(name);
            description = c.description.clone().filter(|s| !s.is_empty()).unwrap_or(description);
            icon = c.icon_url.clone().filter(|s| !s.is_empty());
            avatar_max = c.avatar_max_bytes.unwrap_or(avatar_max);
            upload_max = c.upload_max_bytes.unwrap_or(upload_max);
            external_emojis = c.external_emojis_enabled;
            keep_emojis = c.keep_emojis;
            plan_mode = c.plan_mode;
            stored_video_max = c.plan_video_max.clone();
            video_profiles = c.video_profiles_enabled;
            theme = c.theme.clone();
        }
        is_main_owner = cfg.as_ref().and_then(|c| c.owner_gryt_user_id.as_deref()).is_some_and(|o| !o.is_empty() && Some(o) == gryt);
        is_owner = is_main_owner;
        if !sid.is_empty() && !sid.starts_with("temp_") {
            let st = permissions::effective_standing(&db, &sid, gryt);
            gate = st.gate.map(|g| json!({ "channelId": g.channel_id, "pageId": g.page_id }));
            is_owner = st.is_owner;
            (role, role_ids, perms) = (st.role_id, st.role_ids, st.permissions);
        } else if is_owner {
            role = permissions::OWNER_ROLE_ID.into();
        }
        role_defs = roles::list_role_definitions(&db).unwrap_or_default();
    }
    let video_max = video_ceiling(stored_video_max.as_deref()).or_else(|| video_ceiling(state.cfg.plan_video_max.as_deref()));
    let clients = {
        let all = state.clients.lock().unwrap();
        let mut list = public_client_list(&all, Some(&visible.iter().map(String::as_str).collect()));
        crate::voice_sessions::stamp(&mut list, &crate::voice_sessions::starts(state, &all));
        list
    };
    let sfu_host = state.cfg.sfu_hosts.first().cloned();

    let mut info = Map::new();
    let bridge = crate::discord::db::get(&db).ok().flatten();
    for (k, v) in [
        ("server_id", json!(state.cfg.server_id)),
        ("name", name.into()),
        ("description", description.into()),
        ("icon_url", icon.into()),
        ("theme", theme.into()),
        ("is_owner", is_owner.into()),
        // Also says the server takes several owners.
        ("is_main_owner", is_main_owner.into()),
        ("role", role.clone().into()),
        ("role_ids", if role_ids.is_empty() { json!([role]) } else { json!(role_ids) }),
        ("permissions", json!(perms)),
        ("permission_catalogue", json!(PERMISSIONS)),
        ("roles", role_defs.iter().map(|r| json!({ "id": r.role_id, "name": r.name, "color": r.color, "rank": r.rank, "permissions": r.permissions, "isSystem": r.is_system, "mentionable": r.mentionable })).collect()),
        ("polls", true.into()),
        ("readme_channels", true.into()),
        ("agree_first", gate.into()),
        ("discord_bridge", true.into()),
        ("discord_offer", (bridge.is_none() && !crate::discord::db::channels_have_messages(&db)).into()),
        ("discord_live", bridge.as_ref().is_some_and(|b| b.status == "linked").into()),
    ] {
        info.insert(k.into(), v);
    }
    put(&mut info, "public_host", public_host(state.cfg.external_host.as_deref()));
    for (k, v) in [
        ("max_members", json!(state.cfg.max_members)),
        ("voice_enabled", sfu_host.is_some().into()),
        ("avatar_max_bytes", avatar_max.into()),
        ("upload_max_bytes", upload_max.into()),
        ("uploads_checked", crate::upload_post::worker_clears().into()),
        ("video_profiles", (crate::upload_post::VIDEO.load(std::sync::atomic::Ordering::Relaxed) && video_profiles).into()),
        ("external_emojis", external_emojis.into()),
        ("keep_emojis", keep_emojis.into()),
        ("gifs", crate::gifs::key(state, &db).is_some().into()),
        ("video_max", video_max.unwrap_or(Value::Null)),
        ("plan_mode", plan_mode.into()),
    ] {
        info.insert(k.into(), v);
    }
    let dates = crate::settings::plan_dates();
    for (k, from) in [("plan_read_only_at", "readOnlyAt"), ("plan_paused_at", "pausedAt"), ("plan_deleted_at", "deletedAt")] {
        if let Some(v) = dates.get(from) {
            info.insert(k.into(), v.clone());
        }
    }
    for (k, v) in [
        ("version", state.cfg.server_version.clone().into()),
        ("engine", "rust".into()),
        ("plugins", crate::plugins::announced()),
        ("folder_permissions", true.into()),
    ] {
        info.insert(k.into(), v);
    }

    let mut details = Map::new();
    put(&mut details, "sfu_host", sfu_host);
    details.insert("sfu_hosts".into(), json!(state.cfg.sfu_hosts));
    details.insert("stun_hosts".into(), json!(state.cfg.stun_hosts));
    details.insert("voice_capacity_max".into(), json!(state.cfg.voice_seat_limit));
    details.insert("clients".into(), Value::Object(clients));
    details.insert("sidebar_items".into(), sidebar.into());
    details.insert("channels".into(), chans.into());
    details.insert("server_info".into(), Value::Object(info));
    conn.emit("server:details", Value::Object(details));
    crate::backgrounds::send(&db, conn);
}

#[cfg(test)]
mod tests {
    #[test]
    fn video_ceilings_and_public_hosts_read_like_ts() {
        use super::{public_host, video_ceiling};
        let kbps = |s: &str| video_ceiling(Some(s)).map(|v| v["maxKbps"].as_i64().unwrap());
        assert_eq!([" 1080P60 ", "720p30", "360p240", "1080p241", "999p30", "1080p", "x"].map(kbps), [Some(12184), Some(3750), Some(4287), None, None, None, None]);
        let host = |s: &str| public_host(Some(s));
        assert_eq!(host("https://Chat.Example.org/x"), Some("chat.example.org".into()));
        assert_eq!(host("chat.example.org:5000"), Some("chat.example.org:5000".into()));
        assert_eq!(host("http://chat.example.org:80"), Some("chat.example.org".into()));
        assert_eq!(host("https://a.b:443"), Some("a.b".into()));
        assert_eq!(host("https://a.b:80"), Some("a.b:80".into()));
        assert_eq!(host("user@a.b"), Some("a.b".into()));
        assert_eq!(host("  "), None);
    }
}

pub(crate) fn broadcast_ui_update(state: &State) {
    broadcast_ui_update_then(state, || {});
}

pub(crate) fn broadcast_ui_update_then(state: &State, between: impl FnOnce()) {
    if let Some(db) = &state.db {
        let db = db.lock().unwrap();
        for c in state.clients.lock().unwrap().values_mut() {
            let sid = c.server_user_id.as_deref().filter(|s| !s.is_empty() && !s.starts_with("temp_"));
            c.permissions = sid.map(|s| permissions::effective_standing(&db, s, c.gryt_user_id.as_deref()).permissions);
        }
    }
    let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    sockets.sort_by_key(|c| c.seq);
    for s in &sockets {
        crate::session::send_info(state, s);
    }
    between();
    for s in &sockets {
        if state.clients.lock().unwrap().get(&s.id).is_some_and(|c| c.gryt_user_id.as_deref().is_some_and(|g| !g.is_empty())) {
            send_details(state, s);
        }
    }
    crate::members::sync_all_clients(state);
    crate::members::broadcast_member_list(state);
    crate::voice::push_all_capabilities(state);
}
