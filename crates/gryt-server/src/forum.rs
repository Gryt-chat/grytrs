use serde_json::{Map, Value, json};

use crate::db::members;
use crate::db::messages::{self as msgs, Thread};
use crate::http::State;
use crate::permissions;
use crate::profanity::{CensorStyle, Outcome, ProfanityMode};
use crate::send::{attempted_mentions, channel_recipients, dropped_as_spam, mention_rights, require_auth};
use crate::socket::Conn;

fn topic_ids(db: &rusqlite::Connection, conversation_id: &str, limit: Option<&Value>, before: Option<&str>, before_id: Option<&str>) -> rusqlite::Result<(Vec<String>, bool)> {
    let limit = limit.and_then(Value::as_i64).map_or(100, |l| l.clamp(1, 100));
    let mut stmt = db.prepare("SELECT thread_id FROM threads WHERE conversation_id = ?1 AND (?2 IS NULL OR last_message_at < ?2 OR (last_message_at = ?2 AND thread_id < ?3)) ORDER BY last_message_at DESC, thread_id DESC LIMIT ?4")?;
    let ids: Vec<String> = stmt.query_map(rusqlite::params![conversation_id, before, before_id, limit], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let more = ids.len() as i64 >= limit;
    Ok((ids, more))
}

pub(crate) fn topics(state: &State, conn: &Conn, p: &Value) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    let Some(db) = &state.db else { return conn.emit("forum:error", "Failed to list topics".into()) };
    let db = db.lock().unwrap();
    let sid = client.as_ref().and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"));
    let gryt = client.as_ref().and_then(|c| c.gryt_user_id.clone());
    let Some(sid) = sid.filter(|s| permissions::effective_standing(&db, s, gryt.as_deref()).has("read_messages")) else {
        let identified = client.as_ref().and_then(|c| c.server_user_id.as_deref()).is_some_and(|s| !s.is_empty() && !s.starts_with("temp_"));
        return crate::chat::refuse_read(conn, identified, "forum:error");
    };
    if let Some(r) = crate::rate::limited(state, conn, "chat:fetch", &crate::rate::FETCH) {
        return conn.emit("forum:error", r);
    }
    let Some(conversation_id) = p.get("conversationId").and_then(Value::as_str) else { return conn.emit("forum:error", "Invalid payload".into()) };
    let result = (|| -> rusqlite::Result<()> {
        if let Err(refusal) = crate::chat::conversation_access(&db, conversation_id, &sid)? {
            conn.emit("forum:error", refusal);
            return Ok(());
        }
        let before = p.get("before").and_then(Value::as_str).and_then(crate::time::parse_iso).map(crate::time::iso);
        let before_id = p.get("beforeThreadId").and_then(Value::as_str);
        let (ids, has_more) = topic_ids(&db, conversation_id, p.get("limit"), before.as_deref(), before_id)?;
        let threads: Vec<Thread> = ids.iter().filter_map(|id| msgs::thread(&db, id).transpose()).collect::<rusqlite::Result<_>>()?;
        let mut roots = Vec::new();
        for t in &threads {
            if let Some(r) = msgs::message_by_id(&db, conversation_id, &t.root_message_id)? {
                roots.push(r);
            }
        }
        let now = crate::time::now_ms();
        let roots: Vec<_> = crate::chat::enrich_senders(&db, roots)?.into_iter().map(|m| crate::chat::poll_for_viewer(m, Some(&sid), now)).collect();
        let mut nickname = crate::chat::nickname_lookup(&db);
        let mut topics = Vec::new();
        for t in &threads {
            let root = roots.iter().find(|r| r["message_id"] == t.root_message_id.as_str());
            let participants: i64 = db.query_row(
                "SELECT COUNT(DISTINCT sender_server_id) AS c FROM messages WHERE thread_id = ? OR message_id = ?",
                [&t.thread_id, &t.root_message_id],
                |r| r.get(0),
            )?;
            let preview = root.and_then(|r| r["text"].as_str()).filter(|s| !s.is_empty()).map(|s| crate::js::slice(&crate::mentions::as_text(s, &mut nickname), 200).to_string());
            let mut row = t.summary(None);
            let o = row.as_object_mut().unwrap();
            o.insert("participant_count".into(), participants.into());
            o.insert("creator_server_id".into(), t.created_by.clone().into());
            o.insert("creator_nickname".into(), root.and_then(|r| r.get("sender_nickname")).cloned().unwrap_or(Value::Null));
            o.insert("creator_avatar_file_id".into(), root.and_then(|r| r.get("sender_avatar_file_id")).cloned().unwrap_or(Value::Null));
            o.insert("preview".into(), preview.into());
            topics.push(row);
        }
        let mut list = json!({ "conversation_id": conversation_id, "topics": topics, "hasMore": has_more });
        if let Some(before) = before {
            list["before"] = before.into();
        }
        conn.emit("forum:topics:list", list);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("forum:topics failed: {e}");
        conn.emit("forum:error", "Failed to list topics".into());
    }
}

pub(crate) fn create_topic(state: &State, conn: &Conn, p: &Value) {
    if !["conversationId", "title", "accessToken"].iter().all(|k| p.get(*k).is_some_and(Value::is_string)) {
        return conn.emit("forum:error", "Invalid payload".into());
    }
    let refuse = |v: Value| conn.emit("forum:error", v);
    let Some(db) = &state.db else { return refuse("Failed to create topic".into()) };
    let timed_out = std::cell::Cell::new(false);
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let now = crate::time::now_ms();
        let Some(auth) = require_auth(&db, state, conn, p, now)? else { return Ok(()) };
        let (sid, gryt) = (auth.server_user_id.as_str(), auth.gryt_user_id.as_str());
        if let Some(user) = members::user_by_server_id(&db, sid)?
            && user.moderation(now).0
        {
            let until = user.server_mute_expires_at.as_deref().map(crate::time::reiso);
            let message = until.as_ref().map_or("You are muted on this server.".to_string(), |u| format!("You are muted on this server until {u}."));
            refuse(json!({ "error": "muted", "expiresAt": until, "message": message }));
            return Ok(());
        }
        let conversation_id = p["conversationId"].as_str().unwrap();
        match crate::chat::conversation_access(&db, conversation_id, sid)? {
            Err(refusal) => {
                refuse(refusal);
                return Ok(());
            }
            Ok("dm") => {
                refuse(json!({ "error": "not_a_forum", "message": "Topics can only be created in a channel." }));
                return Ok(());
            }
            Ok(_) => {}
        }
        if crate::readme::is_book(&db, conversation_id)? {
            refuse(json!({ "error": "readme_channel", "message": "This channel holds pages. You can't write in it." }));
            return Ok(());
        }
        if !permissions::may_in_channel(&db, conversation_id, Some(sid), "send_messages", Some(gryt)) {
            refuse(json!({ "error": "forbidden", "message": "This channel is read-only for your role.", "permission": "send_messages" }));
            return Ok(());
        }
        let channel = crate::db::channels::list_channels(&db)?.into_iter().find(|c| c.channel_id == conversation_id);
        if channel.as_ref().is_some_and(|c| c.automated) && !gryt.starts_with(crate::auth::identity::BOT_SUB_PREFIX) {
            refuse(json!({ "error": "automated_channel", "message": "This is an automated channel — only bots and the system can post here." }));
            return Ok(());
        }
        let title = crate::js::slice(crate::js::trim(p["title"].as_str().unwrap()), 200).to_string();
        let text = p.get("text").and_then(Value::as_str).map(crate::js::trim).unwrap_or("");
        if title.is_empty() {
            refuse(json!({ "error": "empty_title", "message": "A topic needs a title." }));
            return Ok(());
        }
        if text.is_empty() {
            refuse(json!({ "error": "empty_body", "message": "A topic needs a first message." }));
            return Ok(());
        }
        if crate::js::len(text) > 4000 {
            refuse(json!({ "error": "message_too_long", "message": "Messages are limited to 4,000 characters." }));
            return Ok(());
        }
        let (mode, style) = members::server_config(&db).ok().flatten().map_or((ProfanityMode::Off, CensorStyle::Grawlix), |c| (c.profanity_mode, c.censor_style));
        let clean = |s: &str| match crate::profanity::process(s, mode, style) {
            _ if mode == ProfanityMode::Off => Some(s.to_string()),
            Outcome::Reject => None,
            Outcome::Pass { text, .. } => Some(text),
        };
        let (Some(title), Some(text)) = (clean(&title), clean(text)) else {
            refuse("Message blocked: contains profanity.".into());
            return Ok(());
        };
        let Some(user) = members::user_by_server_id(&db, sid)? else {
            refuse("User not found. Please rejoin.".into());
            return Ok(());
        };
        let topic_text = format!("{title}\n{text}");
        let rights = mention_rights(&db, conversation_id, sid, gryt, false, &topic_text)?;
        let (users, mass, roles, allowed) = attempted_mentions(&db, &topic_text, Some(&rights))?;
        let send = crate::spam::Send::Channel {
            conversation_id: conversation_id.into(), text: topic_text, user_mentions: users, mass_mentions: mass, role_mentions: roles,
            may_mention_everyone: allowed, attachments: 0.0,
        };
        let cfg = members::server_config(&db).ok().flatten();
        if let Some(until) = dropped_as_spam(state, &db, cfg.as_ref(), &user, gryt, &send, false, now)? {
            let iso = crate::time::iso(until);
            refuse(json!({ "error": "muted", "expiresAt": iso, "message": format!("The spam filter muted you on this server until {iso}."), "reason": "spam" }));
            timed_out.set(true);
            return Ok(());
        }

        let message_id = members::random_uuid();
        let created_at = crate::time::iso(now);
        db.execute(
            "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, attachments, reactions, reply_to_message_id, thread_id, cards, text_fallback, sender_display_name, sender_avatar_file_id, mls_seq, mls_sender_server_id, poll, created_at) VALUES (?, ?, ?, ?, NULL, NULL, NULL, NULL, NULL, NULL, 0, NULL, NULL, NULL, NULL, NULL, ?)",
            rusqlite::params![conversation_id, message_id, sid, text, created_at],
        )?;
        crate::message_cache::appended(state, &db, &conversation_id, &message_id);
        let valid: Vec<String> = channel.map(|c| c.forum_tags.iter().filter_map(|t| t["id"].as_str().map(String::from)).collect()).unwrap_or_default();
        let tags: Vec<&str> = p.get("tagIds").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter(|t| valid.iter().any(|v| v == t)).take(20).collect()).unwrap_or_default();
        let thread = Thread {
            thread_id: members::random_uuid(), conversation_id: conversation_id.into(), root_message_id: message_id.clone(), title: Some(title),
            created_by: Some(sid.into()), status: "open".into(), tags: json!(tags), reply_count: 0, locked: false, answer_message_id: None,
            created_at: created_at.clone(), last_message_at: created_at.clone(),
        };
        db.execute(
            "INSERT INTO threads (thread_id, conversation_id, root_message_id, title, created_by, status, reply_count, locked, created_at, last_message_at, tags) VALUES (?, ?, ?, ?, ?, 'open', 0, 0, ?, ?, ?)",
            rusqlite::params![thread.thread_id, conversation_id, message_id, thread.title, sid, created_at, created_at, (!tags.is_empty()).then(|| json!(tags).to_string())],
        )?;
        let summary = thread.summary(None);
        for r in channel_recipients(state, &db, conversation_id, Some(sid))? {
            r.emit("thread:created", summary.clone());
        }
        let mut root = Map::new();
        for (k, v) in [
            ("conversation_id", json!(conversation_id)), ("sender_server_id", json!(sid)), ("text", json!(text)), ("attachments", Value::Null),
            ("reactions", Value::Null), ("created_at", json!(created_at)), ("message_id", json!(message_id)),
        ] {
            root.insert(k.into(), v);
        }
        let root = crate::send::with_sender(root, Some(&user));
        let mut created = summary;
        created["root"] = Value::Object(root);
        conn.emit("forum:topic:created", created);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("forum:topic:create failed: {e}");
        refuse("Failed to create topic".into());
    }
    if timed_out.get() {
        crate::members::announce(state);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn topics_come_newest_first_and_at_most_a_hundred_at_a_time() {
        let dir = std::env::temp_dir().join(format!("gryt-forum-topics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        for n in 0..120 {
            db.execute(
                "INSERT INTO threads (thread_id, conversation_id, root_message_id, title, created_by, created_at, last_message_at) VALUES (?1, 'f', ?1, 't', 'u', 'x', ?2)",
                rusqlite::params![format!("t{n:03}"), format!("2026-01-01T00:{:02}:{:02}Z", n / 60, n % 60)],
            )
            .unwrap();
        }
        let ids = |limit: Option<&serde_json::Value>| super::topic_ids(&db, "f", limit, None, None).unwrap().0;
        assert_eq!(ids(None).len(), 100);
        assert_eq!(ids(None)[0], "t119");
        assert_eq!(ids(Some(&json!(5))).len(), 5);
        assert_eq!(ids(Some(&json!(0))).len(), 1);
        assert_eq!(ids(Some(&json!(1000))).len(), 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_next_page_starts_below_the_oldest_topic_already_sent_and_says_when_it_is_the_last() {
        let dir = std::env::temp_dir().join(format!("gryt-forum-before-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        for n in 0..5 {
            db.execute(
                "INSERT INTO threads (thread_id, conversation_id, root_message_id, title, created_by, created_at, last_message_at) VALUES (?1, 'f', ?1, 't', 'u', 'x', ?2)",
                rusqlite::params![format!("t{n}"), format!("2026-01-01T00:00:0{n}.000Z")],
            )
            .unwrap();
        }
        let page = |before: Option<&str>| super::topic_ids(&db, "f", Some(&json!(2)), before, None).unwrap();
        assert_eq!(page(None), (vec!["t4".to_string(), "t3".to_string()], true));
        assert_eq!(page(Some("2026-01-01T00:00:03.000Z")), (vec!["t2".to_string(), "t1".to_string()], true));
        assert_eq!(page(Some("2026-01-01T00:00:01.000Z")), (vec!["t0".to_string()], false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_topics_active_at_the_same_moment_across_a_page_boundary_both_get_listed() {
        let dir = std::env::temp_dir().join(format!("gryt-forum-tie-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        for (id, at) in [("t0", "00"), ("t1", "01"), ("t2", "01"), ("t3", "02")] {
            db.execute(
                "INSERT INTO threads (thread_id, conversation_id, root_message_id, title, created_by, created_at, last_message_at) VALUES (?1, 'f', ?1, 't', 'u', 'x', ?2)",
                rusqlite::params![id, format!("2026-01-01T00:00:{at}.000Z")],
            )
            .unwrap();
        }
        let page = |before: Option<&str>, id: Option<&str>| super::topic_ids(&db, "f", Some(&json!(2)), before, id).unwrap().0;
        assert_eq!(page(None, None), ["t3", "t2"]);
        assert_eq!(page(Some("2026-01-01T00:00:01.000Z"), Some("t2")), ["t1", "t0"]);
        assert_eq!(page(Some("2026-01-01T00:00:01.000Z"), None), ["t0"], "a date-only cursor from an older client still works");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
