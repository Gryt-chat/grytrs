use rusqlite::Connection;
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};

use crate::auth::tokens::{self, TokenPayload};
use crate::db::messages::{self as msgs, Message};
use crate::db::members;
use crate::http::State;
use crate::message_requests::Gate;
use crate::permissions;
use crate::profanity::{CensorStyle, Outcome, ProfanityMode};
use crate::socket::Conn;

const NONCE_MAX_LEN: usize = 128;
const NONCE_NAMESPACE: [u8; 16] = [0x5a, 0x0c, 0x5d, 0x3e, 0x8f, 0x63, 0x4b, 0x8e, 0x9d, 0x0a, 0x6b, 0x1f, 0x4c, 0x2e, 0x7a, 0x19];
const MESSAGE_MAX_LEN: usize = 4000;
pub(crate) const SEALED_MAX_LEN: usize = 64 * 1024;
pub(crate) const MAX_ATTACHMENTS: usize = 50;
const MAX_REPLY_ID: usize = 64;
const DEFAULT_UPLOAD_MAX_BYTES: i64 = 25 * 1024 * 1024;

pub fn message_id_for_nonce(sender: &str, conversation_id: &str, nonce: &str) -> String {
    uuid_v5(&NONCE_NAMESPACE, &serde_json::to_string(&json!([sender, conversation_id, nonce])).unwrap())
}

pub(crate) fn uuid_v5(namespace: &[u8; 16], name: &str) -> String {
    let mut h = Sha1::new();
    h.update(namespace);
    h.update(name.as_bytes());
    let mut b: [u8; 16] = h.finalize()[..16].try_into().unwrap();
    b[6] = (b[6] & 0x0f) | 0x50;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

pub(crate) fn require_auth(db: &Connection, state: &State, conn: &Conn, payload: &Value, now: i64) -> rusqlite::Result<Option<TokenPayload>> {
    let refuse = |error: &str, message: &str| conn.emit("server:error", json!({ "error": error, "message": message }));
    let Some(token) = payload.get("accessToken").and_then(Value::as_str) else {
        refuse("invalid_payload", "accessToken is required.");
        return Ok(None);
    };
    let Some(p) = tokens::verify_access_token(token, &state.cfg.jwt_secret, now / 1000, false) else {
        refuse("token_invalid", "Invalid access token.");
        return Ok(None);
    };
    if Some(p.server_host.as_str()) != conn.host.as_deref() {
        refuse("token_invalid", "Invalid access token for this server.");
        return Ok(None);
    }
    let Some(cfg) = members::server_config(db)? else {
        refuse("settings_failed", "Server is not initialized yet.");
        return Ok(None);
    };
    if p.token_version != cfg.token_version {
        conn.emit("token:revoked", json!({ "reason": "token_version_mismatch", "message": "Your session token is stale. Please rejoin." }));
        return Ok(None);
    }
    let user = match members::check_session(db, &p.gryt_user_id, &p.server_user_id, now)? {
        Ok(u) => u,
        Err((code, message)) => {
            refuse(code, message);
            return Ok(None);
        }
    };
    if p.user_token_version.unwrap_or(0) != user.token_version {
        conn.emit("token:revoked", json!({ "reason": "user_token_version_mismatch", "message": "Your session was ended. Please sign in again." }));
        return Ok(None);
    }
    Ok(Some(p))
}

pub(crate) fn with_sender(mut m: Message, user: Option<&members::User>) -> Message {
    match user {
        Some(u) => {
            m.insert("sender_nickname".into(), u.nickname.clone().into());
            match &u.avatar_file_id {
                Some(a) => m.insert("sender_avatar_file_id".into(), a.clone().into()),
                None => m.shift_remove("sender_avatar_file_id"),
            };
            m.insert("sender_is_bot".into(), u.gryt_user_id.starts_with(crate::auth::identity::BOT_SUB_PREFIX).into());
        }
        None => {
            m.shift_remove("sender_nickname");
            m.shift_remove("sender_avatar_file_id");
            m.insert("sender_is_bot".into(), false.into());
        }
    }
    m
}

// None for anything but a voice channel, else whether its text chat is on.
pub(crate) fn voice_text(db: &Connection, channel_id: &str) -> rusqlite::Result<Option<bool>> {
    Ok(crate::db::channels::list_channels(db)?.into_iter().find(|c| c.channel_id == channel_id && c.kind == "voice").map(|c| c.text_in_voice))
}

pub(crate) fn in_call(clients: &std::collections::HashMap<String, crate::http::Client>, sid: &str, channel_id: &str) -> bool {
    clients.values().any(|c| c.server_user_id.as_deref() == Some(sid) && c.voice.has_joined_channel && c.voice.voice_channel_id == channel_id)
}

pub(crate) const VOICE_TEXT_OFF: &str = "Text chat is disabled in this voice channel";

// Why this person can't react, vote or edit in a voice channel's text, or None when they can.
pub(crate) fn voice_write_refusal(state: &State, db: &Connection, sid: &str, channel_id: &str) -> rusqlite::Result<Option<&'static str>> {
    Ok(match voice_text(db, channel_id)? {
        None => None,
        Some(false) => Some(VOICE_TEXT_OFF),
        Some(true) => (!in_call(&state.clients.lock().unwrap(), sid, channel_id)).then_some("You must be connected to this voice channel"),
    })
}

pub(crate) fn channel_recipients(state: &State, db: &Connection, channel_id: &str, sender: Option<&str>) -> rusqlite::Result<Vec<Conn>> {
    let blockers = sender.map(|s| msgs::blockers_of_sender(db, s)).transpose()?.unwrap_or_default();
    let voice = voice_text(db, channel_id)?.is_some();
    let gated = permissions::scoped_channel_ids(db).is_none_or(|s| s.contains(channel_id));
    let clients = state.clients.lock().unwrap();
    let mut view: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
    let mut out = Vec::new();
    let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    sockets.sort_by_key(|c| c.seq);
    for conn in sockets {
        let Some(c) = clients.get(&conn.id) else { continue };
        if !c.permissions.as_ref().is_some_and(|p| p.contains(&"read_messages")) {
            continue;
        }
        let sid = c.server_user_id.clone().unwrap_or_default();
        if voice && !in_call(&clients, &sid, channel_id) {
            continue;
        }
        if gated {
            let ok = *view.entry(sid.clone()).or_insert_with(|| permissions::visible_channel_ids(db, Some(&sid), c.gryt_user_id.as_deref()).contains(channel_id));
            if !ok {
                continue;
            }
        }
        if Some(sid.as_str()) != sender && blockers.contains(&sid) {
            continue;
        }
        out.push(conn);
    }
    Ok(out)
}

pub(crate) fn dm_recipients(state: &State, db: &Connection, conversation_id: &str, member_ids: &[String], sender: Option<&str>) -> rusqlite::Result<Vec<Conn>> {
    let blockers = sender.map(|s| msgs::blockers_of_sender(db, s)).transpose()?.unwrap_or_default();
    let clients = state.clients.lock().unwrap();
    let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
    sockets.sort_by_key(|c| c.seq);
    sockets.retain(|conn| {
        let sid = clients.get(&conn.id).and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"));
        sid.is_some_and(|s| member_ids.contains(&s) && (Some(s.as_str()) == sender || !blockers.contains(&s)))
    });
    drop(clients);
    crate::message_requests::audience(state, db, conversation_id, sockets)
}

pub(crate) fn announce_conversation(state: &State, db: &Connection, conversation_id: &str, member_ids: &[String]) {
    let mut unique: Vec<&String> = Vec::new();
    for m in member_ids {
        if !unique.contains(&m) {
            unique.push(m);
        }
    }
    for sid in unique {
        let view = match crate::dm::view_in_list(db, sid, conversation_id) {
            Ok(Some(v)) => v,
            Ok(None) => continue,
            Err(e) => return eprintln!("announcing the conversation failed {conversation_id}: {e}"),
        };
        let clients = state.clients.lock().unwrap();
        let mut sockets: Vec<Conn> = state.sockets.lock().unwrap().values().cloned().collect();
        sockets.sort_by_key(|c| c.seq);
        for conn in sockets.iter().filter(|c| clients.get(&c.id).and_then(|c| c.server_user_id.as_deref()) == Some(sid.as_str())) {
            conn.emit("dm:opened", view.clone());
        }
    }
}

pub(crate) fn attempted_mentions(db: &Connection, text: &str, rights: Option<&crate::mentions::Rights>) -> rusqlite::Result<(f64, f64, f64, bool)> {
    let Some(r) = rights.filter(|_| text.contains('@')) else { return Ok((0.0, 0.0, 0.0, rights.is_some_and(|r| r.everyone))) };
    let all = crate::mentions::Rights { everyone: true, roles: r.roles.clone(), channels: r.channels.clone() };
    let tried = crate::mentions::canonicalize(text, &all);
    let members: Vec<(String, String)> = members::all_users(db)?.into_iter().map(|u| (u.server_user_id, u.nickname)).collect();
    let users = crate::mentions::find_mentions(&tried.for_nicknames, &members).len() as f64;
    Ok((users, f64::from(u8::from(tried.everyone) + u8::from(tried.here)), tried.role_ids.len() as f64, r.everyone))
}

pub(crate) fn match_list(matches: Vec<crate::profanity::Span>) -> Value {
    matches.iter().map(|s| json!({ "startIndex": s.start_index, "endIndex": s.end_index })).collect()
}

// How far this person's words get in this direct message now, new or edited, or why nobody's do.
pub(crate) fn dm_gate(db: &Connection, cfg: Option<&members::ServerConfig>, conversation_id: &str, dm_members: &[String], sid: &str, gryt: &str) -> rusqlite::Result<Result<Gate, Value>> {
    if cfg.is_some_and(|c| !c.allow_dms) {
        return Ok(Err(json!({ "error": "dms_disabled", "message": "Direct messages are turned off on this server" })));
    }
    if !permissions::effective_standing(db, sid, Some(gryt)).has("send_direct_messages") {
        return Ok(Err(json!({ "error": "forbidden", "message": "You do not have permission to send direct messages here.", "permission": "send_direct_messages" })));
    }
    let group = msgs::conversation_kind(db, conversation_id)?.as_deref() == Some("group");
    let peer = dm_members.iter().find(|m| *m != sid);
    Ok(Ok(match peer {
        Some(peer) if !group => crate::message_requests::gate(db, sid, peer)?,
        _ => Gate::Open,
    }))
}

const SPAM_EXEMPT: &[&str] = &["kick_members", "ban_members", "mute_members", "manage_messages", "manage_roles", "manage_server"];

pub(crate) fn dropped_as_spam(state: &State, db: &Connection, cfg: Option<&members::ServerConfig>, user: &members::User, gryt: &str, send: &crate::spam::Send, is_dm: bool, now: i64) -> rusqlite::Result<Option<i64>> {
    if cfg.is_some_and(|c| !c.spam_filter_enabled) {
        return Ok(None);
    }
    let st = permissions::effective_standing(db, &user.server_user_id, Some(gryt));
    if st.is_owner || gryt.starts_with(crate::auth::identity::BOT_SUB_PREFIX) || SPAM_EXEMPT.iter().any(|p| st.has(p)) {
        return Ok(None);
    }
    let sensitivity = cfg.map_or("normal", |c| c.spam_sensitivity);
    let since = crate::time::parse_iso(&user.created_at);
    let verdict = state.spam.lock().unwrap().evaluate(&user.server_user_id, since, send, sensitivity, now);
    if !verdict.spam {
        return Ok(None);
    }
    crate::moderation::time_out_spammer(state, db, &user.server_user_id, &verdict, sensitivity, if is_dm { "dm" } else { "channel" }, now).map(Some)
}

pub(crate) fn file_refusal(db: &Connection, cfg: Option<&members::ServerConfig>, sid: &str, gryt: &str, files: &[Value]) -> rusqlite::Result<Option<Value>> {
    let max_bytes = cfg.and_then(|c| c.upload_max_bytes).unwrap_or(DEFAULT_UPLOAD_MAX_BYTES);
    for f in files {
        let id = crate::js::string(f);
        let row = f.as_str().map(|i| msgs::file_row(db, i)).transpose()?.flatten();
        let readable = row.is_some() && crate::files::read_verdict(db, &id, Some(sid), Some(gryt)) == crate::files::Verdict::Allowed;
        let Some(row) = row.filter(|_| readable) else {
            return Ok(Some(format!("Attachment not found: {id}").into()));
        };
        if max_bytes > 0 && row.size.is_some_and(|n| n > max_bytes) {
            let name = row.original_name.filter(|n| !n.is_empty()).unwrap_or(id);
            return Ok(Some(format!("File \"{name}\" is too large. Max {:.1}MB.", max_bytes as f64 / 1_048_576.0).into()));
        }
    }
    Ok(None)
}

pub(crate) fn mention_rights(db: &Connection, conversation_id: &str, sid: &str, gryt: &str, is_dm: bool, text: &str) -> rusqlite::Result<crate::mentions::Rights> {
    let at = text.contains('@');
    let roles = if at {
        crate::db::roles::list_role_definitions(db)?.into_iter().map(|r| (r.role_id, r.name, r.mentionable)).collect()
    } else {
        Vec::new()
    };
    let everyone = !is_dm && at && permissions::may_in_channel(db, conversation_id, Some(sid), "mention_everyone", Some(gryt));
    let channels = if !is_dm && text.contains('#') {
        let visible = permissions::visible_channel_ids(db, Some(sid), Some(gryt));
        crate::db::channels::list_channels(db)?.into_iter().filter(|c| visible.contains(&c.channel_id)).map(|c| (c.channel_id, c.name)).collect()
    } else {
        Vec::new()
    };
    Ok(crate::mentions::Rights { everyone, roles, channels })
}

// Not a closure, so the log gets the line that refused it.
struct Refuse<'a> {
    conn: &'a Conn,
    nonce: Option<&'a str>,
}

impl Refuse<'_> {
    #[track_caller]
    fn because(&self, e: Value) {
        match self.nonce {
            Some(n) => self.conn.emit_args("chat:error", vec![e, json!({ "nonce": n })]),
            None => self.conn.emit("chat:error", e),
        }
    }
}

pub(crate) fn send(state: &State, conn: &Conn, payload: &Value) {
    let nonce = nonce_of(payload);
    let refuse = Refuse { conn, nonce: nonce.as_deref() };
    if !payload.is_object() || !payload["conversationId"].is_string() || !payload["accessToken"].is_string() {
        return refuse.because("Invalid payload".into());
    }
    let Some(db) = &state.db else { return refuse.because("Failed to send message".into()) };
    let (timed_out, promoted) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
    let result = send_with(state, conn, &db.lock().unwrap(), payload, nonce.as_deref(), &refuse, &timed_out, &promoted);
    if let Err(e) = result {
        eprintln!("chat:send failed: {e}");
        refuse.because("Message not persisted (temporary storage issue)".into());
    }
    if timed_out.get() {
        crate::members::announce(state);
    }
    if promoted.get() {
        crate::details::broadcast_ui_update(state);
    }
}

pub(crate) fn nonce_of(payload: &Value) -> Option<String> {
    payload.get("nonce").and_then(Value::as_str).filter(|n| !n.is_empty() && crate::js::len(n) <= NONCE_MAX_LEN).map(String::from)
}

fn send_with(state: &State, conn: &Conn, db: &Connection, payload: &Value, nonce: Option<&str>, refuse: &Refuse, timed_out: &std::cell::Cell<bool>, promoted: &std::cell::Cell<bool>) -> rusqlite::Result<()> {
    let now = crate::time::now_ms();
    let Some(auth) = require_auth(db, state, conn, payload, now)? else { return Ok(()) };
    let (sid, gryt) = (auth.server_user_id.as_str(), auth.gryt_user_id.as_str());
    let conversation_id = payload["conversationId"].as_str().unwrap();

    if let Some(user) = members::user_by_server_id(db, sid)?
        && user.moderation(now).0
    {
        let until = user.server_mute_expires_at.as_deref().map(crate::time::reiso);
        let message = match &until {
            Some(u) => format!("You are muted on this server until {u}."),
            None => "You are muted on this server.".into(),
        };
        refuse.because(json!({ "error": "muted", "expiresAt": until, "message": message }));
        return Ok(());
    }
    let is_dm = match crate::chat::conversation_access(db, conversation_id, sid)? {
        Ok(kind) => kind == "dm",
        Err(refusal) => {
            refuse.because(refusal);
            return Ok(());
        }
    };
    let message_id = nonce.map(|n| message_id_for_nonce(sid, conversation_id, n));
    let echo = |db: &Connection| -> rusqlite::Result<bool> {
        let Some(id) = &message_id else { return Ok(false) };
        let Some(written) = msgs::message_by_id(db, conversation_id, id)? else { return Ok(false) };
        let sender = members::user_by_server_id(db, sid)?;
        let again = crate::chat::poll_for_viewer(with_sender(written, sender.as_ref()), Some(sid), crate::time::now_ms());
        let mut again = crate::chat::enrich_attachments(state, db, vec![again])?.pop().unwrap_or_default();
        again.insert("nonce".into(), nonce.into());
        conn.emit("chat:new", Value::Object(again));
        Ok(true)
    };
    if echo(db)? {
        return Ok(());
    }
    if !is_dm && crate::readme::is_book(db, conversation_id)? {
        refuse.because(json!({ "error": "readme_channel", "message": "This channel holds pages. You can't write in it." }));
        return Ok(());
    }
    if let Some(refusal) = crate::readme::refusal(db, &permissions::effective_standing(db, sid, Some(gryt))) {
        refuse.because(refusal);
        return Ok(());
    }
    if !permissions::may_in_channel(db, conversation_id, Some(sid), "send_messages", Some(gryt)) {
        let message = if is_dm { "You don't have permission to send messages on this server." } else { "This channel is read-only for your role." };
        refuse.because(json!({ "error": "forbidden", "message": message, "permission": "send_messages" }));
        return Ok(());
    }
    let automated = !is_dm && crate::db::channels::list_channels(db)?.iter().any(|c| c.channel_id == conversation_id && c.automated);
    if automated && !gryt.starts_with(crate::auth::identity::BOT_SUB_PREFIX) {
        refuse.because(json!({ "error": "automated_channel", "message": "This is an automated channel — only bots and the system can post here." }));
        return Ok(());
    }
    let (mut thread_id, mut thread_root) = (None, None);
    if let Some(t) = payload.get("threadId").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        if is_dm {
            refuse.because(json!({ "error": "threads_not_allowed", "message": "Threads are not available in direct messages." }));
            return Ok(());
        }
        let Some(thread) = msgs::thread(db, t)?.filter(|th| th.conversation_id == conversation_id) else {
            refuse.because(json!({ "error": "thread_not_found", "message": "That thread no longer exists." }));
            return Ok(());
        };
        if thread.locked || thread.status == "closed" {
            refuse.because(json!({ "error": "thread_closed", "message": "This thread is closed to new replies." }));
            return Ok(());
        }
        thread_root = Some(thread.root_message_id);
        thread_id = Some(thread.thread_id);
    }
    if members::user_by_server_id(db, sid)?.is_none_or(|u| u.gryt_user_id != gryt) {
        refuse.because("Identity verification failed".into());
        return Ok(());
    }
    if let Some(text_on) = voice_text(db, conversation_id)? {
        if !text_on {
            refuse.because("Text chat is disabled in this voice channel".into());
            return Ok(());
        }
        if !in_call(&state.clients.lock().unwrap(), sid, conversation_id) {
            refuse.because("You must be connected to this voice channel to send messages".into());
            return Ok(());
        }
    }

    let text = payload.get("text").and_then(Value::as_str).map(crate::js::trim).unwrap_or("");
    let sealed_raw = payload.get("sealed").and_then(Value::as_str);
    let sealed = sealed_raw.filter(|s| !s.is_empty());
    let attachments = payload.get("attachments").and_then(Value::as_array);
    let mut poll = match payload.get("poll").filter(|p| !p.is_null()).map(|p| crate::polls::parse(p, now)) {
        Some(Err(code)) => {
            refuse.because(json!({ "error": code, "message": crate::polls::refusal(code) }));
            return Ok(());
        }
        Some(Ok(p)) => Some(p),
        None => None,
    };
    if poll.is_some() && (!text.is_empty() || sealed.is_some() || is_dm || thread_id.is_some()) {
        refuse.because(json!({ "error": "poll_not_allowed_here", "message": "Polls go in a channel, on their own." }));
        return Ok(());
    }
    if let Some(p) = &mut poll
        && let Some(roles) = p["allowed_roles"].as_array().cloned()
    {
        let known: Vec<String> = crate::db::roles::list_role_definitions(db)?.into_iter().map(|r| r.role_id).collect();
        let kept: Vec<Value> = roles.into_iter().filter(|r| r.as_str().is_some_and(|r| known.iter().any(|k| k == r))).collect();
        if kept.is_empty() {
            refuse.because(json!({ "error": "poll_roles", "message": crate::polls::refusal("poll_roles") }));
            return Ok(());
        }
        p["allowed_roles"] = Value::Array(kept);
    }
    if text.is_empty() && sealed.is_none() && poll.is_none() && attachments.is_none_or(|a| a.is_empty()) {
        refuse.because("Message is empty".into());
        return Ok(());
    }
    if sealed.is_some() && !text.is_empty() {
        refuse.because("A message is sealed or it is not.".into());
        return Ok(());
    }
    if sealed.is_some_and(|s| crate::js::len(s) > SEALED_MAX_LEN) {
        refuse.because("That message is too large to send encrypted.".into());
        return Ok(());
    }
    if crate::js::len(text) > MESSAGE_MAX_LEN {
        refuse.because(json!({ "error": "message_too_long", "message": "Messages are limited to 4,000 characters." }));
        return Ok(());
    }
    let files: Vec<Value> = attachments.cloned().unwrap_or_default();
    if files.len() > MAX_ATTACHMENTS {
        refuse.because(json!({ "error": "too_many_attachments", "message": format!("A message can carry at most {MAX_ATTACHMENTS} files.") }));
        return Ok(());
    }
    if !files.is_empty() && !permissions::may_in_channel(db, conversation_id, Some(sid), "attach_files", Some(gryt)) {
        refuse.because(json!({ "error": "forbidden", "message": "You do not have permission to attach files here.", "permission": "attach_files" }));
        return Ok(());
    }
    let cfg = members::server_config(db).ok().flatten();
    if sealed.is_some() && !is_dm {
        refuse.because(json!({ "error": "sealed_not_allowed", "message": "Only direct messages can be encrypted." }));
        return Ok(());
    }
    let dm_members = if is_dm { crate::dm::member_ids(db, conversation_id)? } else { Vec::new() };
    let mut gate = Gate::Open;
    if is_dm {
        gate = match dm_gate(db, cfg.as_ref(), conversation_id, &dm_members, sid, gryt)? {
            Ok(gate) => gate,
            Err(why) => {
                refuse.because(why);
                return Ok(());
            }
        };
        let asks = crate::message_requests::takes_requests(state, conn);
        if let Some(refusal) = gate.refusal(asks).or_else(|| crate::message_requests::too_much(gate, crate::js::len(text), sealed.map_or(0, str::len), files.len())) {
            refuse.because(refusal);
            return Ok(());
        }
    }
    if let Some(why) = file_refusal(db, cfg.as_ref(), sid, gryt, &files)? {
        refuse.because(why);
        return Ok(());
    }
    let Some(user) = members::user_by_server_id(db, sid)? else {
        refuse.because("User not found. Please rejoin.".into());
        return Ok(());
    };
    let reply_to = payload.get("replyToMessageId").and_then(Value::as_str).filter(|r| crate::js::len(r) <= MAX_REPLY_ID);
    // Before the profanity pass, whose offsets are into the stored text.
    let rights = if text.is_empty() { None } else { Some(mention_rights(db, conversation_id, sid, gryt, is_dm, text)?) };
    let canonical = rights.as_ref().map(|r| crate::mentions::canonicalize(text, r));
    let typed = text;
    let fallback = poll.as_ref().map(crate::polls::fallback_text);
    let mut stored = fallback.clone().or(canonical.as_ref().map(|c| c.text.clone())).unwrap_or(text.to_string());
    let (mode, style) = cfg.as_ref().map_or((ProfanityMode::Off, CensorStyle::Grawlix), |c| (c.profanity_mode, c.censor_style));
    let mut profanity_matches = None;
    if mode != ProfanityMode::Off && !stored.is_empty() {
        match crate::profanity::process(&stored, mode, style) {
            Outcome::Reject => {
                refuse.because("Message blocked: contains profanity.".into());
                return Ok(());
            }
            Outcome::Pass { text: t, .. } if poll.is_some() && t != stored => {
                refuse.because("Poll blocked: contains profanity.".into());
                return Ok(());
            }
            Outcome::Pass { text: t, matches } => {
                stored = t;
                profanity_matches = matches.map(match_list);
            }
        }
    }
    let text = stored.as_str();

    let was_empty = is_dm && crate::dm::is_empty(db, conversation_id)?;
    let spam_send = if is_dm {
        crate::spam::Send::Dm {
            conversation_id: conversation_id.into(),
            recipients: dm_members.iter().filter(|m| *m != sid).cloned().collect(),
            size: crate::js::len(sealed.unwrap_or(typed)) as f64,
            new_conversation: was_empty,
            attachments: files.len() as f64,
        }
    } else {
        let (users, mass, roles, allowed) = attempted_mentions(db, typed, rights.as_ref())?;
        crate::spam::Send::Channel {
            conversation_id: conversation_id.into(), text: if poll.is_some() { text.into() } else { typed.into() }, user_mentions: users, mass_mentions: mass, role_mentions: roles,
            may_mention_everyone: allowed, attachments: files.len() as f64,
        }
    };
    if let Some(until) = dropped_as_spam(state, db, cfg.as_ref(), &user, gryt, &spam_send, is_dm, now)? {
        let iso = crate::time::iso(until);
        refuse.because(json!({ "error": "muted", "expiresAt": iso, "message": format!("The spam filter muted you on this server until {iso}."), "reason": "spam" }));
        timed_out.set(true);
        return Ok(());
    }
    let id = message_id.clone().unwrap_or_else(members::random_uuid);
    let created_at = crate::time::iso(now);
    let inserted = db.execute(
        "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, attachments, reactions, reply_to_message_id, thread_id, cards, text_fallback, sender_display_name, sender_avatar_file_id, mls_seq, mls_sender_server_id, poll, created_at) VALUES (?, ?, ?, ?, ?, ?, NULL, ?, ?, NULL, 0, NULL, NULL, NULL, NULL, ?, ?)",
        rusqlite::params![conversation_id, id, sid, Some(text).filter(|t| !t.is_empty()), sealed_raw, (!files.is_empty()).then(|| Value::Array(files.clone()).to_string()), reply_to, thread_id, poll.as_ref().map(Value::to_string), created_at],
    );
    if let Err(e) = inserted {
        let duplicate = matches!(&e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation);
        if duplicate && echo(db)? {
            return Ok(());
        }
        return Err(e);
    }
    crate::message_cache::appended(state, db, conversation_id, &id);

    for f in &files {
        db.execute("INSERT OR IGNORE INTO message_attachments (file_id, conversation_id, message_id) VALUES (?, ?, ?)", rusqlite::params![crate::js::string(f), conversation_id, id])?;
    }
    crate::link_preview::warm(state, db, &auth, text);
    let mut created = Map::new();
    for (k, v) in [
        ("conversation_id", json!(conversation_id)),
        ("message_id", json!(id)),
        ("sender_server_id", json!(sid)),
        ("text", json!(Some(text).filter(|t| !t.is_empty()))),
        ("sealed", json!(sealed_raw)),
        ("attachments", if files.is_empty() { Value::Null } else { Value::Array(files.clone()) }),
        ("reactions", Value::Null),
        ("reply_to_message_id", json!(reply_to)),
        ("thread_id", json!(thread_id)),
    ] {
        created.insert(k.into(), v);
    }
    if let Some(p) = &poll {
        created.insert("poll".into(), p.clone());
    }
    created.insert("created_at".into(), json!(created_at));
    let record = created.clone();
    let mut with = with_sender(created, Some(&user));
    if let Some(m) = profanity_matches {
        with.insert("profanity_matches".into(), m);
    }
    let live = crate::chat::poll_for_viewer(with, None, now);
    let enriched = Value::Object(crate::chat::enrich_attachments(state, db, vec![live])?.pop().unwrap_or_default());
    let thread_update = match &thread_id {
        Some(t) => msgs::bump_thread(db, t, &created_at)?.map(|b| -> rusqlite::Result<Value> {
            let repliers = msgs::recent_repliers(db, std::slice::from_ref(&b.thread_id))?.remove(&b.thread_id).unwrap_or_default();
            Ok(json!({
                "conversation_id": b.conversation_id, "thread_id": b.thread_id, "root_message_id": b.root_message_id, "reply_count": b.reply_count,
                "last_message_at": b.last_message_at, "status": b.status, "recent_repliers": repliers,
            }))
        }).transpose()?,
        None => None,
    };
    if is_dm {
        if let Err(e) = crate::dm::touch(db, conversation_id, &created_at) {
            eprintln!("touchConversation failed {conversation_id}: {e}");
        }
        let direct = msgs::conversation_kind(db, conversation_id)?.as_deref() != Some("group");
        let announced = direct && crate::message_requests::written(state, db, conversation_id, sid, &dm_members, gate)?;
        if was_empty && !announced {
            announce_conversation(state, db, conversation_id, &dm_members);
        }
    }
    let recipients = if is_dm { dm_recipients(state, db, conversation_id, &dm_members, Some(sid))? } else { channel_recipients(state, db, conversation_id, Some(sid))? };
    let mine = |v: &Value| {
        let mut v = v.clone();
        v["nonce"] = nonce.into();
        v
    };
    for r in &recipients {
        r.emit("chat:new", if r.id == conn.id && nonce.is_some() { mine(&enriched) } else { enriched.clone() });
    }
    if nonce.is_some() && !recipients.iter().any(|r| r.id == conn.id) {
        conn.emit("chat:new", mine(&enriched));
    }
    if let Some(u) = &thread_update {
        for r in &recipients {
            r.emit("thread:updated", u.clone());
        }
    }
    let body = if sealed.is_some() { "New direct message".into() } else { crate::push::preview_text(enriched["text"].as_str(), files.len()) };
    let preview = || crate::push::message_preview(state, db, Some(&user.nickname), (!is_dm).then_some(conversation_id), &body, conversation_id, thread_id.is_none().then_some(id.as_str()));
    let everyone = |_: &crate::push::Device| true;
    let pushed = |what: &str, r: rusqlite::Result<()>| {
        if let Err(e) = r {
            eprintln!("{what} push failed {id}: {e}");
        }
    };
    if is_dm && gate != Gate::Request {
        pushed("dm", (|| {
            let blockers = msgs::blockers_of_sender(db, sid)?;
            let others: Vec<String> = dm_members.iter().filter(|m| *m != sid && !blockers.contains(*m)).cloned().collect();
            crate::push::notify(state, db, &others, &crate::push::Push { kind: "dm", conversation_id, accept: &everyone, preview: Some(&preview), even_if_present: false, sealed_for: None });
            Ok(())
        })());
    }
    if !is_dm && sealed.is_none() {
        crate::plugins::emit("message:created", json!({
            "messageId": id, "channelId": conversation_id, "userId": sid, "nickname": user.nickname,
            "text": record["text"].as_str().unwrap_or(""), "attachmentCount": files.len(), "at": created_at,
        }));
        crate::discord::outbound::created(state, db, &record, Some(&user.nickname), user.avatar_file_id.as_deref());
    }
    if let Some(c) = canonical.as_ref().filter(|_| gate != Gate::Request) {
        match notify_mentions(state, db, c, &enriched, &recipients, sid, is_dm) {
            Ok(kinds) if !is_dm => pushed("mention", (|| {
                let blockers = msgs::blockers_of_sender(db, sid)?;
                let (mut woken, mut crowd) = (Vec::new(), Vec::new());
                for (who, kind) in kinds {
                    if blockers.contains(&who) || (kind == "user" && !permissions::may_view_channel(db, conversation_id, &who, None)?) {
                        continue;
                    }
                    if kind == "user" || kind == "role" { woken.push(who) } else { crowd.push(who) }
                }
                crate::push::notify(state, db, &woken, &crate::push::Push { kind: "mention", conversation_id, accept: &everyone, preview: Some(&preview), even_if_present: false, sealed_for: None });
                crate::push::notify(state, db, &crowd, &crate::push::Push { kind: "mention", conversation_id, accept: &|d| d.everyone, preview: Some(&preview), even_if_present: false, sealed_for: None });
                Ok(())
            })()),
            Ok(_) => {}
            Err(e) => eprintln!("recording mentions failed {id}: {e}"),
        }
    }
    if !is_dm {
        pushed("message", (|| {
            let blockers = msgs::blockers_of_sender(db, sid)?;
            let mut loud = Vec::new();
            for who in crate::push::loud_accounts(db, conversation_id)? {
                if who != sid && !blockers.contains(&who) && permissions::may_view_channel(db, conversation_id, &who, None)? {
                    loud.push(who);
                }
            }
            crate::push::notify(state, db, &loud, &crate::push::Push { kind: "message", conversation_id, accept: &|d| d.loud.contains(conversation_id), preview: Some(&preview), even_if_present: false, sealed_for: None });
            Ok(())
        })());
    }
    if let (Some(t), Some(root), false) = (&thread_id, &thread_root, is_dm) {
        pushed("thread", (|| {
            let blockers = msgs::blockers_of_sender(db, sid)?;
            let wrote: Vec<String> = db.prepare("SELECT DISTINCT sender_server_id AS id FROM messages WHERE thread_id = ? OR message_id = ?")?.query_map([t, root], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            let mut told = Vec::new();
            for who in wrote {
                if who != sid && !blockers.contains(&who) && who != "system" && permissions::may_view_channel(db, conversation_id, &who, None)? {
                    told.push(who);
                }
            }
            crate::push::notify(state, db, &told, &crate::push::Push { kind: "message", conversation_id, accept: &everyone, preview: Some(&preview), even_if_present: false, sealed_for: None });
            Ok(())
        })());
    }
    if let Some(role) = crate::auto_roles::apply(db, sid, Some(gryt), crate::time::now_ms()) {
        crate::roles_admin::to_verified(state, "server:role:updated", json!({ "serverId": state.cfg.server_id, "serverUserId": sid, "role": role }));
        promoted.set(true);
    }
    Ok(())
}

fn notify_mentions(state: &State, db: &Connection, c: &crate::mentions::Canonical, msg: &Value, recipients: &[Conn], sender: &str, is_dm: bool) -> rusqlite::Result<Vec<(String, &'static str)>> {
    let mass = !is_dm && (c.everyone || c.here || !c.role_ids.is_empty());
    if !(msg["text"].as_str().is_some_and(|t| t.contains('@')) || mass) {
        return Ok(Vec::new());
    }
    let users = members::all_users(db)?;
    let mentionable: Vec<(String, String)> = users.iter().map(|u| (u.server_user_id.clone(), u.nickname.clone())).collect();
    let mut batches = vec![("user", crate::mentions::find_mentions(&c.for_nicknames, &mentionable))];
    let clients = state.clients.lock().unwrap();
    let sid_of = |r: &Conn| clients.get(&r.id).and_then(|c| c.server_user_id.clone());
    if mass {
        let connected: std::collections::HashSet<String> = recipients.iter().filter_map(sid_of).collect();
        let blockers = msgs::blockers_of_sender(db, sender)?;
        let people: Vec<(String, String)> = users
            .iter()
            .filter(|u| u.is_active && u.server_user_id != sender && !blockers.contains(&u.server_user_id))
            .map(|u| (u.server_user_id.clone(), u.gryt_user_id.clone()))
            .collect();
        let (mut role, mut here, mut everyone) = (Vec::new(), Vec::new(), Vec::new());
        for (sid, role_ids) in permissions::channel_readers(db, msg["conversation_id"].as_str().unwrap_or(""), &people) {
            if c.everyone {
                everyone.push(sid.clone());
            }
            if c.here && connected.contains(&sid) {
                here.push(sid.clone());
            }
            if c.role_ids.iter().any(|r| role_ids.contains(r)) {
                role.push(sid);
            }
        }
        batches.extend([("role", role), ("here", here), ("everyone", everyone)]);
    }
    let mut kind_of: Vec<(String, &'static str)> = Vec::new();
    let (conversation, message) = (msg["conversation_id"].as_str().unwrap_or(""), msg["message_id"].as_str().unwrap_or(""));
    for (kind, ids) in batches {
        let fresh: Vec<String> = ids.into_iter().filter(|id| !id.is_empty() && id != sender && !kind_of.iter().any(|(k, _)| k == id)).collect();
        if fresh.is_empty() {
            continue;
        }
        let tx = db.unchecked_transaction()?;
        let at = crate::time::iso_now();
        for id in &fresh {
            tx.execute("INSERT OR IGNORE INTO mentions (conversation_id, message_id, server_user_id, created_at, kind) VALUES (?, ?, ?, ?, ?)", rusqlite::params![conversation, message, id, at, kind])?;
        }
        tx.commit()?;
        kind_of.extend(fresh.into_iter().map(|id| (id, kind)));
    }
    let mut sockets: Vec<&Conn> = recipients.iter().collect();
    sockets.sort_by_key(|r| r.seq);
    for r in sockets {
        let Some(kind) = sid_of(r).and_then(|s| kind_of.iter().find(|(k, _)| *k == s).map(|(_, v)| *v)) else { continue };
        r.emit("mention:new", json!({ "conversationId": conversation, "messageId": message, "createdAt": msg["created_at"], "threadId": msg["thread_id"], "kind": kind }));
    }
    Ok(kind_of)
}

#[cfg(test)]
mod tests {
    #[test]
    fn nonce_ids_are_the_uuid_package_s_v5() {
        assert_eq!(super::message_id_for_nonce("user_1", "general", "n-1"), "1277ff84-104e-5e0f-8c28-dd1e87a1c230");
        assert_eq!(super::message_id_for_nonce("u", "dm_é", "😀"), "e3d1047b-a0d5-58e5-a891-a11a39d83e9d");
    }

    #[test]
    fn voice_channel_text_belongs_to_whoever_is_in_the_call() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("db/schema.sql")).unwrap();
        db.execute_batch("INSERT INTO channels (channel_id, name, type, position, text_in_voice, created_at, updated_at) VALUES ('general', 'g', 'text', 0, 1, '', ''), ('lounge', 'l', 'voice', 1, 1, '', ''), ('quiet', 'q', 'voice', 2, 0, '', '');").unwrap();
        let text = |id| super::voice_text(&db, id).unwrap();
        assert_eq!((text("general"), text("lounge"), text("quiet"), text("dm_x")), (None, Some(true), Some(false), None));

        let mut clients = std::collections::HashMap::new();
        let mut c = crate::http::Client { server_user_id: Some("ua".into()), ..Default::default() };
        (c.voice.has_joined_channel, c.voice.voice_channel_id) = (true, "lounge".into());
        clients.insert("a".to_string(), c);
        clients.insert("a2".to_string(), crate::http::Client { server_user_id: Some("ua".into()), ..Default::default() });
        clients.insert("b".to_string(), crate::http::Client { server_user_id: Some("ub".into()), ..Default::default() });
        assert!(super::in_call(&clients, "ua", "lounge"), "a second device of someone in the call counts");
        assert!(!super::in_call(&clients, "ua", "quiet"));
        assert!(!super::in_call(&clients, "ub", "lounge"));

        let state = crate::http::State::new(crate::Config::from_map(&Default::default()), None);
        *state.clients.lock().unwrap() = clients;
        let refusal = |sid, id| super::voice_write_refusal(&state, &db, sid, id).unwrap();
        assert_eq!(refusal("ua", "lounge"), None);
        assert_eq!(refusal("ub", "lounge"), Some("You must be connected to this voice channel"), "a reaction from outside the call");
        assert_eq!(refusal("ua", "quiet"), Some(super::VOICE_TEXT_OFF));
        assert_eq!((refusal("ub", "general"), refusal("ub", "dm_x")), (None, None));
    }
}
