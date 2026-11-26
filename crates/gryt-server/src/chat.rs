//! `chat:fetch` and what it leans on in `socket/handlers/chat.ts` and `utils/conversationAccess.ts`.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value, json};

use crate::db::messages::{self as msgs, Message};
use crate::http::State;
use crate::permissions;
use crate::socket::Conn;

const WEBHOOK_PREFIX: &str = "webhook:";
const DISCORD_PREFIX: &str = "discord:";

/// `refuseRead`: "not yet" for a socket still restoring, so the client asks again.
pub(crate) fn refuse_read(conn: &Conn, identified: bool, event: &str) {
    conn.emit(event, if identified {
        json!({ "error": "forbidden", "message": "You do not have permission to read this channel.", "permission": "read_messages" })
    } else {
        json!({ "error": "unidentified", "message": "Still working out who you are — try again in a moment.", "retryAfterMs": 2000 })
    });
}

/// `resolveConversationAccess`: "dm" or "channel", or the refusal as the socket sends it.
pub(crate) fn conversation_access(db: &Connection, conversation_id: &str, server_user_id: &str) -> rusqlite::Result<Result<&'static str, Value>> {
    let not_found = json!({ "error": "not_found", "message": "No such conversation" });
    if server_user_id.is_empty() || server_user_id.starts_with("temp_") {
        return Ok(Err(json!({ "error": "unauthenticated", "message": "You are not signed in to this server" })));
    }
    if msgs::conversation_kind(db, conversation_id)?.is_some() {
        return Ok(if msgs::is_conversation_member(db, conversation_id, server_user_id)? { Ok("dm") } else { Err(not_found) });
    }
    if !crate::db::channels::list_channels(db)?.iter().any(|c| c.channel_id == conversation_id) {
        return Ok(Err(not_found));
    }
    // `mayViewChannel`, which TS calls without the gryt id.
    if permissions::Rules::read(db).is_err() {
        return Ok(Err(json!({ "error": "unavailable", "message": "Could not check that just now. Try again in a moment." })));
    }
    Ok(if permissions::may_in_channel(db, conversation_id, Some(server_user_id), "read_messages", None) { Ok("channel") } else { Err(not_found) })
}

/// `{...m, k: v}`, where an undefined `v` drops the key from the JSON.
fn set(m: &mut Message, k: &str, v: Option<Value>) {
    match v {
        Some(v) => {
            m.insert(k.into(), v);
        }
        None => {
            m.shift_remove(k);
        }
    }
}

fn sender(m: &Message) -> &str {
    m["sender_server_id"].as_str().unwrap_or("")
}

/// `enrichSenders`: names, pictures and the bot tag.
pub(crate) fn enrich_senders(db: &Connection, messages: Vec<Message>) -> rusqlite::Result<Vec<Message>> {
    let ids: Vec<String> = messages.iter().map(|m| sender(m).to_string()).filter(|s| !s.is_empty()).collect::<HashSet<_>>().into_iter().collect();
    if ids.is_empty() {
        return Ok(messages);
    }
    let discord: Vec<&str> = ids.iter().filter_map(|i| i.strip_prefix(DISCORD_PREFIX)).collect();
    let mut links: HashMap<String, String> = HashMap::new();
    if !discord.is_empty() {
        let mut stmt = db.prepare(&format!("SELECT discord_user_id, server_user_id FROM discord_member_links WHERE discord_user_id IN ({})", vec!["?"; discord.len()].join(",")))?;
        for row in stmt.query_map(params_from_iter(discord.iter()), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (d, s) = row?;
            links.insert(d, s);
        }
    }
    let users: Vec<&str> = ids.iter().map(String::as_str).filter(|i| !i.starts_with(WEBHOOK_PREFIX) && !i.starts_with(DISCORD_PREFIX)).chain(links.values().map(String::as_str)).collect();
    // (nickname, avatar file, gryt id), as `getUsersByServerIds` reads them.
    let mut info: HashMap<String, (String, Option<String>, String)> = HashMap::new();
    if !users.is_empty() {
        let mut stmt = db.prepare(&format!("SELECT server_user_id, gryt_user_id, nickname, avatar_file_id FROM users WHERE server_user_id IN ({})", vec!["?"; users.len()].join(",")))?;
        for row in stmt.query_map(params_from_iter(users.iter()), |r| {
            Ok((r.get::<_, String>(0)?, (r.get::<_, Option<String>>(2)?.unwrap_or("Unknown".into()), r.get::<_, Option<String>>(3)?.filter(|s| !s.is_empty()), r.get::<_, Option<String>>(1)?.unwrap_or_default())))
        })? {
            let (sid, i) = row?;
            info.insert(sid, i);
        }
    }
    let mut webhooks: HashMap<String, (Value, Option<String>)> = HashMap::new();
    if ids.iter().any(|i| i.starts_with(WEBHOOK_PREFIX)) {
        let mut stmt = db.prepare("SELECT webhook_id, display_name, avatar_file_id FROM webhooks ORDER BY created_at DESC")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)))? {
            let (id, name, avatar) = row?;
            webhooks.insert(id, (name.map_or(Value::Null, Value::from), avatar));
        }
    }
    let present = |m: &Message, k: &str| m.get(k).filter(|v| !v.is_null()).cloned();
    Ok(messages
        .into_iter()
        .map(|mut m| {
            let sid = sender(&m).to_string();
            if let Some(wh) = sid.strip_prefix(WEBHOOK_PREFIX) {
                let w = webhooks.get(wh);
                let name = present(&m, "sender_display_name").or(present(&m, "sender_nickname")).or(w.map(|w| w.0.clone()).filter(|v| !v.is_null())).unwrap_or("Webhook".into());
                let avatar = present(&m, "sender_avatar_file_id").or(w.and_then(|w| w.1.clone()).map(Value::from));
                set(&mut m, "sender_nickname", Some(name));
                set(&mut m, "sender_avatar_file_id", avatar);
            } else if let Some(d) = sid.strip_prefix(DISCORD_PREFIX) {
                match links.get(d).and_then(|member| info.get(member).map(|i| (member, i))) {
                    Some((member, (nick, avatar, _))) => {
                        set(&mut m, "sender_nickname", Some(nick.clone().into()));
                        set(&mut m, "sender_avatar_file_id", avatar.clone().map(Value::from));
                        set(&mut m, "sender_linked_server_id", Some(member.clone().into()));
                    }
                    None => {
                        let name = present(&m, "sender_display_name").unwrap_or("Discord user".into());
                        let avatar = present(&m, "sender_avatar_file_id");
                        set(&mut m, "sender_nickname", Some(name));
                        set(&mut m, "sender_avatar_file_id", avatar);
                    }
                }
                set(&mut m, "sender_imported_from", Some("discord".into()));
            } else {
                let i = info.get(&sid);
                set(&mut m, "sender_nickname", Some(i.map_or("Unknown".into(), |i| i.0.clone()).into()));
                set(&mut m, "sender_avatar_file_id", i.and_then(|i| i.1.clone()).map(Value::from));
                set(&mut m, "sender_is_bot", Some(i.is_some_and(|i| i.2.starts_with(crate::auth::identity::BOT_SUB_PREFIX)).into()));
            }
            m
        })
        .collect())
}

/// `pollForViewer` and `publicPoll`: totals, voters unless anonymous, and only the viewer's own picks.
pub(crate) fn poll_for_viewer(mut m: Message, viewer: Option<&str>, now_ms: i64) -> Message {
    let Some(p) = m.get("poll").and_then(Value::as_object).filter(|p| p.contains_key("votes") && p.get("options").is_some_and(Value::is_array)).cloned() else {
        return m;
    };
    let anonymous = crate::js::truthy(p.get("anonymous"));
    let mut options: Vec<Map<String, Value>> = p["options"].as_array().unwrap().iter().map(|text| {
        let mut o = Map::new();
        o.insert("text".into(), text.clone());
        o.insert("count".into(), 0.into());
        if !anonymous {
            o.insert("voters".into(), json!([]));
        }
        o
    }).collect();
    let votes = p["votes"].as_object().cloned().unwrap_or_default();
    for (voter, picks) in &votes {
        for i in picks.as_array().into_iter().flatten().filter_map(Value::as_u64) {
            if let Some(o) = options.get_mut(i as usize) {
                o["count"] = (o["count"].as_i64().unwrap() + 1).into();
                if let Some(Value::Array(v)) = o.get_mut("voters") {
                    v.push(voter.clone().into());
                }
            }
        }
    }
    let ends_at = p.get("ends_at").cloned().unwrap_or(Value::Null);
    let closed = ends_at.as_str().filter(|s| !s.is_empty()).and_then(crate::time::parse_iso).is_some_and(|t| t <= now_ms);
    let mut public = json!({
        "question": p.get("question"), "options": options, "multi": p.get("multi"), "anonymous": p.get("anonymous"),
        "ends_at": ends_at, "allowed_roles": p.get("allowed_roles").cloned().unwrap_or(Value::Null), "closed": closed, "voter_count": votes.len(),
    });
    if let Some(v) = viewer {
        public["mine"] = votes.get(v).cloned().unwrap_or(json!([]));
    }
    m.insert("kind".into(), "poll".into());
    m.insert("poll".into(), public);
    m.shift_remove("text_fallback");
    m
}

/// `enrichAttachments`: each file's shape, and a message whose files are all gone and that
/// says nothing is deleted on the way out, as TS does.
pub(crate) fn enrich_attachments(db: &Connection, messages: Vec<Message>) -> rusqlite::Result<Vec<Message>> {
    let ids: Vec<String> = messages.iter().flat_map(|m| m.get("attachments").and_then(Value::as_array).into_iter().flatten()).filter_map(|v| v.as_str().map(String::from)).collect();
    if ids.is_empty() {
        return Ok(messages);
    }
    let mut files = HashMap::new();
    for id in ids.iter().collect::<HashSet<_>>() {
        if let Some(f) = msgs::file_row(db, id)? {
            let refused = f.quarantined && msgs::image_job_failed(db, id)?;
            files.insert(id.clone(), (f, refused));
        }
    }
    let mut out = Vec::new();
    for mut m in messages {
        let Some(list) = m.get("attachments").and_then(Value::as_array).filter(|a| !a.is_empty()).cloned() else {
            out.push(m);
            continue;
        };
        let enriched: Vec<Value> = list.iter().map(|v| {
            let id = v.as_str().map(String::from);
            match id.as_ref().and_then(|i| files.get(i)) {
                None => json!({ "file_id": v, "mime": null, "size": null, "original_name": null, "width": null, "height": null, "has_thumbnail": false }),
                Some((f, _)) if f.deleted => json!({ "file_id": v, "deleted": true, "mime": f.mime, "size": f.size, "original_name": f.original_name, "width": null, "height": null, "has_thumbnail": false }),
                Some((f, refused)) => {
                    let mut a = Map::new();
                    if f.quarantined {
                        a.insert("processing".into(), (!refused).into());
                        a.insert("refused".into(), (*refused).into());
                    }
                    for (k, val) in [("file_id", v.clone()), ("mime", json!(f.mime)), ("size", json!(f.size)), ("original_name", json!(f.original_name)), ("width", json!(f.width)), ("height", json!(f.height)), ("has_thumbnail", f.has_thumbnail.into())] {
                        a.insert(k.into(), val);
                    }
                    Value::Object(a)
                }
            }
        }).collect();
        let has_text = m.get("text").and_then(Value::as_str).is_some_and(|t| !crate::js::trim(t).is_empty());
        if !has_text && enriched.iter().all(|a| a["mime"].is_null()) {
            let (c, id) = (m["conversation_id"].as_str().unwrap_or(""), m["message_id"].as_str().unwrap_or(""));
            if let Err(e) = msgs::delete_message(db, c, id) {
                eprintln!("Auto-pruned empty message with missing attachments {id}: {e}");
            }
            continue;
        }
        m.insert("enriched_attachments".into(), enriched.into());
        out.push(m);
    }
    Ok(out)
}

/// `nicknameLookup`: each sender read once per reply, a failed read as no nickname.
pub(crate) fn nickname_lookup(db: &Connection) -> impl FnMut(&str) -> Option<String> + '_ {
    let mut seen: Vec<(String, Option<String>)> = Vec::new();
    move |id| {
        if let Some((_, n)) = seen.iter().find(|(k, _)| k == id) {
            return n.clone();
        }
        let n = crate::db::members::user_by_server_id(db, id).ok().flatten().map(|u| u.nickname);
        seen.push((id.into(), n.clone()));
        n
    }
}

/// `chat:fetch`. No voice-room gate: TS's never fires (GRYT-2304). TS also caches a page for 30 s; this reads it each time.
pub(crate) fn fetch(state: &State, conn: &Conn, payload: &Value) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    let sid = client.as_ref().and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"));
    let Some(db) = &state.db else { return conn.emit("chat:error", "Failed to fetch messages".into()) };
    let db = db.lock().unwrap();
    let Some(sid) = sid.filter(|s| permissions::effective_standing(&db, s, client.as_ref().and_then(|c| c.gryt_user_id.as_deref())).has("read_messages")) else {
        let identified = client.as_ref().and_then(|c| c.server_user_id.as_deref()).is_some_and(|s| !s.is_empty() && !s.starts_with("temp_"));
        return refuse_read(conn, identified, "chat:error");
    };
    if let Some(r) = crate::rate::limited(state, conn, "chat:fetch", &crate::rate::FETCH) {
        return conn.emit("chat:error", r);
    }
    let Some(conversation_id) = payload.get("conversationId").and_then(Value::as_str) else {
        return conn.emit("chat:error", "Invalid fetch payload".into());
    };
    match history(&db, conversation_id, &sid, payload) {
        Ok(Ok(h)) => conn.emit("chat:history", h),
        Ok(Err(refusal)) => conn.emit("chat:error", refusal),
        Err(e) => {
            eprintln!("chat:fetch failed: {e}");
            conn.emit("chat:error", "Failed to fetch messages".into());
        }
    }
}

fn history(db: &Connection, conversation_id: &str, sid: &str, payload: &Value) -> rusqlite::Result<Result<Value, Value>> {
    if let Err(refusal) = conversation_access(db, conversation_id, sid)? {
        return Ok(Err(refusal));
    }
    let limit = payload.get("limit").and_then(Value::as_f64).map_or(50, |l| l.floor().clamp(1.0, 100.0) as i64);
    let date = |k: &str| payload.get(k).and_then(Value::as_str).and_then(crate::time::parse_iso).map(crate::time::iso);
    let (before, after) = (date("before"), date("after"));
    let around = payload.get("around").and_then(Value::as_str);

    let (mut has_newer, mut has_older, mut anchor_found) = (None, None, None);
    let items = if let Some(around) = around {
        let anchor = msgs::message_by_id(db, conversation_id, around)?.filter(|a| a["thread_id"].is_null());
        anchor_found = Some(anchor.is_some());
        match anchor {
            Some(a) => {
                let half = (limit / 2).max(1);
                let at = a["created_at"].as_str().unwrap_or("").to_string();
                let older = msgs::list_messages(db, conversation_id, half, Some(&at))?;
                let newer = msgs::list_messages_after(db, conversation_id, half, &at)?;
                (has_older, has_newer) = (Some(older.len() as i64 >= half), Some(newer.len() as i64 >= half));
                older.into_iter().chain([a]).chain(newer).collect()
            }
            None => {
                (has_older, has_newer) = (Some(false), Some(false));
                Vec::new()
            }
        }
    } else if let Some(after) = &after {
        let items = msgs::list_messages_after(db, conversation_id, limit, after)?;
        has_newer = Some(items.len() as i64 >= limit);
        items
    } else {
        msgs::list_messages(db, conversation_id, limit, before.as_deref())?
    };

    let hidden = msgs::blocked_server_ids_for(db, sid)?;
    let visible: Vec<Message> = items
        .into_iter()
        .filter(|m| {
            let placeholder = m.get("mls_placeholder").and_then(|p| p.get("sender_server_id")).and_then(Value::as_str).unwrap_or("");
            !hidden.contains(sender(m)) && !hidden.contains(placeholder)
        })
        .collect();
    let now = crate::time::now_ms();
    let enriched: Vec<Message> = enrich_senders(db, visible)?.into_iter().map(|m| poll_for_viewer(m, Some(sid), now)).collect();
    let enriched = enrich_attachments(db, enriched)?;
    let roots: Vec<String> = enriched.iter().filter_map(|m| m["message_id"].as_str().map(String::from)).collect();
    let threads = msgs::thread_summaries(db, conversation_id, &roots)?;

    let has_more = has_older.unwrap_or(if after.is_some() { true } else { enriched.len() as i64 >= limit });
    let mut r = Map::new();
    r.insert("conversation_id".into(), conversation_id.into());
    r.insert("items".into(), enriched.into_iter().map(Value::Object).collect());
    r.insert("threads".into(), threads.into());
    r.insert("hasMore".into(), has_more.into());
    if let Some(a) = around {
        r.insert("around".into(), a.into());
        r.insert("anchorFound".into(), anchor_found.into());
    }
    if after.is_some() {
        r.insert("after".into(), payload["after"].clone());
    }
    if let Some(n) = has_newer {
        r.insert("hasNewer".into(), n.into());
    }
    if before.is_some() {
        r.insert("before".into(), payload["before"].clone());
    }
    Ok(Ok(Value::Object(r)))
}
