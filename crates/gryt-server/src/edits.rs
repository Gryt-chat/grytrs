use rusqlite::Connection;
use serde_json::{Value, json};

use crate::db::members;
use crate::db::messages::{self as msgs, Message};
use crate::http::State;
use crate::permissions;
use crate::profanity::{Outcome, ProfanityMode};
use crate::send::{channel_recipients, dm_recipients, require_auth, with_sender};
use crate::message_requests::Gate;
use crate::socket::Conn;

const MESSAGE_MAX_LEN: usize = 4000;

pub(crate) fn recipients(state: &State, db: &Connection, conversation_id: &str, is_dm: bool) -> rusqlite::Result<Vec<Conn>> {
    if is_dm { dm_recipients(state, db, conversation_id, &crate::dm::member_ids(db, conversation_id)?, None) } else { channel_recipients(state, db, conversation_id, None) }
}

fn authorise(db: &Connection, state: &State, conn: &Conn, payload: &Value, now: i64) -> rusqlite::Result<Option<(String, String, bool)>> {
    let Some(auth) = require_auth(db, state, conn, payload, now)? else { return Ok(None) };
    let conversation_id = crate::js::string(&payload["conversationId"]);
    match crate::chat::conversation_access(db, &conversation_id, &auth.server_user_id)? {
        Ok(kind) => Ok(Some((auth.server_user_id, auth.gryt_user_id, kind == "dm"))),
        Err(refusal) => {
            conn.emit("chat:error", refusal);
            Ok(None)
        }
    }
}

fn run(state: &State, conn: &Conn, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return conn.emit("chat:error", failed.into()) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed}: {e}");
        conn.emit("chat:error", failed.into());
    }
}

pub(crate) fn toggle(reactions: &[Value], src: &Value, sid: &str) -> Vec<Value> {
    let mut next: Vec<Value> = reactions.to_vec();
    match next.iter_mut().find(|r| r.get("src") == Some(src)) {
        Some(r) => {
            let mut users: Vec<Value> = r.get("users").and_then(Value::as_array).cloned().unwrap_or_default();
            match users.iter().position(|u| u.as_str() == Some(sid)) {
                Some(i) => {
                    users.remove(i);
                }
                None => users.push(sid.into()),
            }
            r["amount"] = users.len().into();
            r["users"] = users.into();
        }
        None => next.push(json!({ "src": src, "amount": 1, "users": [sid] })),
    }
    next.into_iter().filter(|r| r.get("amount").and_then(Value::as_f64).is_some_and(|a| a > 0.0)).collect()
}

const REACTION_SRC_MAX_CHARS: usize = 64;
const DISTINCT_REACTIONS_MAX: usize = 20;

fn reaction_src_ok(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= REACTION_SRC_MAX_CHARS)
}

fn room_for(reactions: &[Value], src: &Value) -> bool {
    reactions.len() < DISTINCT_REACTIONS_MAX || reactions.iter().any(|r| r.get("src") == Some(src))
}

pub(crate) fn react(state: &State, conn: &Conn, p: &Value) {
    let truthy = |k: &str| crate::js::truthy(p.get(k));
    if !p.is_object() || !["conversationId", "messageId", "reactionSrc", "accessToken"].iter().all(|k| truthy(k)) || !reaction_src_ok(&p["reactionSrc"]) {
        return conn.emit("chat:error", "Invalid reaction payload".into());
    }
    let agreed = std::cell::Cell::new(false);
    run(state, conn, "Failed to add reaction", |db| {
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let (conversation_id, message_id) = (crate::js::string(&p["conversationId"]), crate::js::string(&p["messageId"]));
        // An app without the button has no other way to agree.
        if permissions::effective_standing(db, &sid, Some(&gryt)).gate.is_some_and(|g| g.page_id == message_id) {
            agreed.set(crate::readme::agree(db, &sid, &message_id)?);
        }
        if let Some(refusal) = crate::send::voice_write_refusal(state, db, &sid, &conversation_id)? {
            conn.emit("chat:error", refusal.into());
            return Ok(());
        }
        if !permissions::may_in_channel(db, &conversation_id, Some(&sid), "add_reactions", Some(&gryt)) {
            conn.emit("chat:error", json!({ "error": "forbidden", "message": "You do not have permission to react here.", "permission": "add_reactions" }));
            return Ok(());
        }
        if members::user_by_server_id(db, &sid)?.is_none() {
            conn.emit("chat:error", "User not found".into());
            return Ok(());
        }
        let Some(mut message) = msgs::message_by_id(db, &conversation_id, &message_id)? else {
            conn.emit("chat:error", "Message not found".into());
            return Ok(());
        };
        let old = message.get("reactions").and_then(Value::as_array).cloned().unwrap_or_default();
        if !room_for(&old, &p["reactionSrc"]) {
            conn.emit("chat:error", json!({ "error": "too_many_reactions", "message": format!("A message can have {DISTINCT_REACTIONS_MAX} different reactions.") }));
            return Ok(());
        }
        let next = toggle(&old, &p["reactionSrc"], &sid);
        let stored = (!next.is_empty()).then(|| Value::Array(next.clone()));
        db.execute("UPDATE messages SET reactions = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![stored.as_ref().map(Value::to_string), conversation_id, message_id])?;
        crate::message_cache::changed(state, db, &conversation_id, &message_id);
        message.insert("reactions".into(), stored.unwrap_or(Value::Null));
        let record = message.clone();

        let poll = message.get("poll").cloned();
        let now = crate::time::now_ms();
        let shared = crate::chat::enrich_senders(db, vec![message])?.into_iter().map(|m| crate::chat::poll_for_viewer(m, None, now)).collect();
        let shared = crate::chat::enrich_attachments(state, db, shared)?.pop().unwrap_or_default();
        let clients = state.clients.lock().unwrap().clone();
        for r in recipients(state, db, &conversation_id, is_dm)? {
            let viewer = clients.get(&r.id).and_then(|c| c.server_user_id.clone());
            let mut out = shared.clone();
            if let Some(poll) = &poll
                && out.get("kind").is_some()
            {
                let mut theirs = Message::new();
                theirs.insert("poll".into(), poll.clone());
                if let Some(p) = crate::chat::poll_for_viewer(theirs, viewer.as_deref(), now).remove("poll") {
                    out.insert("poll".into(), p);
                }
            }
            r.emit("chat:reaction", Value::Object(out));
        }
        if !is_dm {
            crate::discord::outbound::reactions(state, db, &record);
        }
        Ok(())
    });
    if agreed.get() {
        crate::readme::let_in(state);
    }
}

pub(crate) fn delete_everywhere(state: &State, db: &Connection, conversation_id: &str, message_id: &str, message: &Message, is_dm: bool) -> rusqlite::Result<bool> {
    if crate::readme::is_page(db, conversation_id, message_id)? {
        return Ok(false);
    }
    if db.execute("DELETE FROM messages WHERE conversation_id = ? AND message_id = ?", [conversation_id, message_id])? == 0 {
        return Ok(false);
    }
    crate::message_cache::removed(state, conversation_id, message_id);
    let files: Vec<String> = message.get("attachments").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    if let Err(e) = crate::media::delete_unreferenced(db, &state.cfg.data_dir, &files) {
        eprintln!("attachment cleanup after delete failed {e}");
    }
    if !is_dm {
        crate::discord::outbound::deleted(state, db, message_id);
    }
    let to = recipients(state, db, conversation_id, is_dm)?;
    for r in &to {
        r.emit("chat:deleted", json!({ "conversation_id": conversation_id, "message_id": message_id }));
    }
    if let Some(thread_id) = message.get("thread_id").and_then(Value::as_str) {
        db.execute("UPDATE threads SET reply_count = MAX(0, reply_count - 1) WHERE thread_id = ?", [thread_id])?;
        if let Some(t) = msgs::thread(db, thread_id)? {
            let update = json!({
                "conversation_id": t.conversation_id, "thread_id": t.thread_id, "root_message_id": t.root_message_id,
                "reply_count": t.reply_count, "last_message_at": t.last_message_at, "status": t.status,
            });
            for r in &to {
                r.emit("thread:updated", update.clone());
            }
        }
        return Ok(true);
    }
    let root: Option<(String, String, String)> = rusqlite::OptionalExtension::optional(db.query_row(
        "SELECT thread_id, conversation_id, root_message_id FROM threads WHERE root_message_id = ?",
        [message_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ))?;
    if let Some((thread_id, conv, root_id)) = root {
        let reply_files = msgs::thread_reply_files(db, &thread_id)?;
        db.execute("DELETE FROM messages WHERE thread_id = ?", [&thread_id])?;
        db.execute("DELETE FROM threads WHERE thread_id = ?", [&thread_id])?;
        if let Err(e) = crate::media::delete_unreferenced(db, &state.cfg.data_dir, &reply_files) {
            eprintln!("attachment cleanup after thread delete failed {e}");
        }
        for r in &to {
            r.emit("thread:deleted", json!({ "conversation_id": conv, "thread_id": thread_id, "root_message_id": root_id }));
        }
    }
    Ok(true)
}

pub(crate) fn delete(state: &State, conn: &Conn, p: &Value) {
    let truthy = |k: &str| crate::js::truthy(p.get(k));
    if !p.is_object() || !["conversationId", "messageId", "accessToken"].iter().all(|k| truthy(k)) {
        return conn.emit("chat:error", "Invalid delete payload".into());
    }
    run(state, conn, "Failed to delete message", |db| {
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let (conversation_id, message_id) = (crate::js::string(&p["conversationId"]), crate::js::string(&p["messageId"]));
        let Some(message) = msgs::message_by_id(db, &conversation_id, &message_id)? else {
            conn.emit("chat:error", "Message not found".into());
            return Ok(());
        };
        if crate::readme::is_page(db, &conversation_id, &message_id)? {
            conn.emit("chat:error", json!({ "error": "readme_page", "message": "This is a page, not a message. Delete it from the page itself." }));
            return Ok(());
        }
        let own = message["sender_server_id"] == sid.as_str();
        let may = |perm| permissions::may_in_channel(db, &conversation_id, Some(&sid), perm, Some(&gryt));
        // A DM has no moderators: manage_messages is a server permission and doesn't reach into it.
        let in_dm = crate::dm::is_conversation_id(&conversation_id);
        let allowed = if own { may("delete_own_messages") || may("manage_messages") } else { !in_dm && may("manage_messages") };
        if !allowed {
            let (message, permission) = if own {
                ("You do not have permission to delete messages here.", "delete_own_messages")
            } else {
                ("You can only delete your own messages.", "manage_messages")
            };
            conn.emit("chat:error", json!({ "error": "forbidden", "message": message, "permission": permission }));
            return Ok(());
        }
        if !delete_everywhere(state, db, &conversation_id, &message_id, &message, is_dm)? {
            conn.emit("chat:error", "Failed to delete message".into());
        }
        Ok(())
    });
}

pub(crate) fn edit(state: &State, conn: &Conn, p: &Value) {
    let truthy = |k: &str| crate::js::truthy(p.get(k));
    if !p.is_object() || !truthy("conversationId") || !truthy("messageId") || !p["text"].is_string() || !truthy("accessToken") {
        return conn.emit("chat:error", "Invalid edit payload".into());
    }
    let text = crate::js::trim(p["text"].as_str().unwrap());
    if crate::js::len(text) > MESSAGE_MAX_LEN {
        return conn.emit("chat:error", json!({ "error": "message_too_long", "message": "Messages are limited to 4,000 characters." }));
    }
    // Absent means the files stay as they are; a list is the message's whole new set.
    let wanted = match p.get("attachments") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) if a.iter().all(Value::is_string) => {
            let mut ids: Vec<String> = Vec::new();
            for id in a.iter().filter_map(Value::as_str) {
                if !ids.iter().any(|i| i == id) {
                    ids.push(id.to_string());
                }
            }
            Some(ids)
        }
        Some(_) => return conn.emit("chat:error", "Invalid edit payload".into()),
    };
    let sealed = p.get("sealed").and_then(Value::as_str).filter(|s| !s.is_empty());
    if sealed.is_some() && !text.is_empty() {
        return conn.emit("chat:error", "A message is sealed or it is not.".into());
    }
    if sealed.is_some_and(|s| crate::js::len(s) > crate::send::SEALED_MAX_LEN) {
        return conn.emit("chat:error", "That message is too large to send encrypted.".into());
    }
    if text.is_empty() && sealed.is_none() && wanted.as_ref().is_none_or(Vec::is_empty) {
        return conn.emit("chat:error", "Edited message cannot be empty".into());
    }
    if wanted.as_ref().is_some_and(|w| w.len() > crate::send::MAX_ATTACHMENTS) {
        return conn.emit("chat:error", json!({ "error": "too_many_attachments", "message": format!("A message can carry at most {} files.", crate::send::MAX_ATTACHMENTS) }));
    }
    run(state, conn, "Failed to edit message", |db| {
        let now = crate::time::now_ms();
        let Some(auth) = require_auth(db, state, conn, p, now)? else { return Ok(()) };
        let (sid, gryt) = (auth.server_user_id.as_str(), auth.gryt_user_id.as_str());
        if let Some(user) = members::user_by_server_id(db, sid)?
            && user.moderation(now).0
        {
            let until = user.server_mute_expires_at.as_deref().map(crate::time::reiso);
            let message = until.as_ref().map_or("You are muted on this server.".to_string(), |u| format!("You are muted on this server until {u}."));
            conn.emit("chat:error", json!({ "error": "muted", "expiresAt": until, "message": message }));
            return Ok(());
        }
        let (conversation_id, message_id) = (crate::js::string(&p["conversationId"]), crate::js::string(&p["messageId"]));
        let is_dm = match crate::chat::conversation_access(db, &conversation_id, sid)? {
            Ok(kind) => kind == "dm",
            Err(refusal) => {
                conn.emit("chat:error", refusal);
                return Ok(());
            }
        };
        if let Some(refusal) = crate::send::voice_write_refusal(state, db, sid, &conversation_id)? {
            conn.emit("chat:error", refusal.into());
            return Ok(());
        }
        let Some(message) = msgs::message_by_id(db, &conversation_id, &message_id)? else {
            conn.emit("chat:error", "Message not found".into());
            return Ok(());
        };
        if message["sender_server_id"] != sid {
            conn.emit("chat:error", "You can only edit your own messages".into());
            return Ok(());
        }
        if crate::readme::is_page(db, &conversation_id, &message_id)? {
            conn.emit("chat:error", json!({ "error": "readme_page", "message": "This is a page, not a message. Edit it from the page itself." }));
            return Ok(());
        }
        if message.contains_key("poll") {
            conn.emit("chat:error", json!({ "error": "poll_not_editable", "message": "Polls can't be edited." }));
            return Ok(());
        }
        // A sealed message takes only a sealed edit, so its new version never sits here in the clear.
        match (crate::js::truthy(message.get("sealed")), sealed.is_some()) {
            (true, false) => {
                conn.emit("chat:error", json!({ "error": "sealed_not_editable", "message": "An encrypted message can only be edited encrypted." }));
                return Ok(());
            }
            (false, true) => {
                conn.emit("chat:error", "A message is sealed or it is not.".into());
                return Ok(());
            }
            _ => {}
        }
        if !permissions::may_in_channel(db, &conversation_id, Some(sid), "edit_own_messages", Some(gryt)) {
            conn.emit("chat:error", json!({ "error": "forbidden", "message": "You do not have permission to edit messages here.", "permission": "edit_own_messages" }));
            return Ok(());
        }
        let cfg = members::server_config(db).ok().flatten();
        let dm_members = if is_dm { crate::dm::member_ids(db, &conversation_id)? } else { Vec::new() };
        if is_dm {
            let why = match crate::send::dm_gate(db, cfg.as_ref(), &conversation_id, &dm_members, sid, gryt)? {
                Ok(Gate::Open) => None,
                Ok(Gate::Request) => Gate::Refused.refusal(true),
                Ok(gate) => gate.refusal(true),
                Err(why) => Some(why),
            };
            if let Some(why) = why {
                conn.emit("chat:error", why);
                return Ok(());
            }
        }
        let old: Vec<String> = message.get("attachments").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        let added: Vec<Value> = wanted.iter().flatten().filter(|id| !old.contains(id)).map(|id| Value::from(id.as_str())).collect();
        if !added.is_empty() {
            if !permissions::may_in_channel(db, &conversation_id, Some(sid), "attach_files", Some(gryt)) {
                conn.emit("chat:error", json!({ "error": "forbidden", "message": "You do not have permission to attach files here.", "permission": "attach_files" }));
                return Ok(());
            }
            if let Some(why) = crate::send::file_refusal(db, cfg.as_ref(), sid, gryt, &added)? {
                conn.emit("chat:error", why);
                return Ok(());
            }
            let files = added.len() as f64;
            let spam = if is_dm {
                let recipients = dm_members.iter().filter(|m| *m != sid).cloned().collect();
                crate::spam::Send::Dm { conversation_id: conversation_id.clone(), recipients, size: 0.0, new_conversation: false, attachments: files }
            } else {
                crate::spam::Send::Channel { conversation_id: conversation_id.clone(), text: String::new(), user_mentions: 0.0, mass_mentions: 0.0, role_mentions: 0.0, may_mention_everyone: false, attachments: files }
            };
            if let Some(user) = members::user_by_server_id(db, sid)?
                && let Some(until) = crate::send::dropped_as_spam(state, db, cfg.as_ref(), &user, gryt, &spam, is_dm, now)?
            {
                let iso = crate::time::iso(until);
                conn.emit("chat:error", json!({ "error": "muted", "expiresAt": iso, "message": format!("The spam filter muted you on this server until {iso}."), "reason": "spam" }));
                return Ok(());
            }
        }
        let mut edited = if text.is_empty() {
            String::new()
        } else {
            let rights = crate::send::mention_rights(db, &conversation_id, sid, gryt, is_dm, text)?;
            crate::mentions::canonicalize(text, &rights).text
        };
        let mut profanity_matches = None;
        if let Some(c) = cfg.as_ref().filter(|c| c.profanity_mode != ProfanityMode::Off && !edited.is_empty()) {
            match crate::profanity::process(&edited, c.profanity_mode, c.censor_style) {
                Outcome::Reject => {
                    conn.emit("chat:error", "Message blocked: contains profanity.".into());
                    return Ok(());
                }
                Outcome::Pass { text, matches } => {
                    edited = text;
                    profanity_matches = matches.map(crate::send::match_list);
                }
            }
        }
        let stored = Some(edited.as_str()).filter(|t| !t.is_empty());
        let files = wanted.as_ref().filter(|w| !w.is_empty()).map(|w| json!(w).to_string());
        let changed = db.execute(
            "UPDATE messages SET text = ?1, attachments = CASE WHEN ?2 THEN ?3 ELSE attachments END, sealed = CASE WHEN ?7 THEN ?8 ELSE sealed END, edited_at = ?4 WHERE conversation_id = ?5 AND message_id = ?6",
            rusqlite::params![stored, wanted.is_some(), files, crate::time::iso(now), conversation_id, message_id, sealed.is_some(), sealed],
        )?;
        let removed: Vec<String> = wanted.as_ref().map(|w| old.iter().filter(|id| !w.contains(id)).cloned().collect()).unwrap_or_default();
        for id in &removed {
            db.execute("DELETE FROM message_attachments WHERE file_id = ? AND conversation_id = ? AND message_id = ?", [id, &conversation_id, &message_id])?;
        }
        for id in added.iter().filter_map(Value::as_str) {
            db.execute("INSERT OR IGNORE INTO message_attachments (file_id, conversation_id, message_id) VALUES (?, ?, ?)", [id, &conversation_id, &message_id])?;
        }
        crate::message_cache::changed(state, db, &conversation_id, &message_id);
        let Some(updated) = (changed > 0).then(|| msgs::message_by_id(db, &conversation_id, &message_id)).transpose()?.flatten() else {
            conn.emit("chat:error", "Failed to edit message".into());
            return Ok(());
        };
        crate::link_preview::warm(state, db, &auth, &edited);
        let record = updated.clone();
        let user = members::user_by_server_id(db, sid)?;
        let mut enriched = match &user {
            Some(_) => with_sender(updated, user.as_ref()),
            None => {
                let mut m = updated;
                m.insert("sender_nickname".into(), "Unknown".into());
                m.shift_remove("sender_avatar_file_id");
                m.insert("sender_is_bot".into(), false.into());
                m
            }
        };
        if let Some(m) = profanity_matches {
            enriched.insert("profanity_matches".into(), m);
        }
        let enriched = Value::Object(crate::chat::enrich_attachments(state, db, vec![enriched])?.pop().unwrap_or_default());
        let readers = if is_dm { dm_recipients(state, db, &conversation_id, &dm_members, Some(sid))? } else { channel_recipients(state, db, &conversation_id, None)? };
        for r in readers {
            r.emit("chat:edited", enriched.clone());
        }
        if !is_dm {
            crate::discord::outbound::edited(state, db, &record);
        }
        if let Err(e) = crate::media::delete_unreferenced(db, &state.cfg.data_dir, &removed) {
            eprintln!("attachment cleanup after edit failed {e}");
        }
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_reaction_is_a_short_string_and_a_message_holds_twenty_kinds() {
        assert!(super::reaction_src_ok(&json!(":party:")));
        assert!(!super::reaction_src_ok(&json!("x".repeat(65))));
        assert!(!super::reaction_src_ok(&json!({ "src": "a" })));
        assert!(!super::reaction_src_ok(&json!("  ")));
        let full: Vec<_> = (0..20).map(|i| json!({ "src": format!(":e{i}:"), "amount": 1, "users": ["u"] })).collect();
        assert!(super::room_for(&full, &json!(":e3:")));
        assert!(!super::room_for(&full, &json!(":new:")));
        assert!(super::room_for(&full[..19], &json!(":new:")));
    }

    #[test]
    fn a_second_reaction_takes_the_first_back() {
        let once = super::toggle(&[], &json!("👍"), "u");
        assert_eq!(once, vec![json!({ "src": "👍", "amount": 1, "users": ["u"] })]);
        let other = super::toggle(&once, &json!("👍"), "v");
        assert_eq!(other[0]["amount"], 2);
        assert_eq!(super::toggle(&super::toggle(&once, &json!("👍"), "u"), &json!("🎉"), "u"), vec![json!({ "src": "🎉", "amount": 1, "users": ["u"] })]);
    }
}

fn apply_vote(poll: &Value, voter: &str, picks: &[Value], now_ms: i64, voter_roles: &[String]) -> Result<Value, &'static str> {
    let closed = poll["ends_at"].as_str().filter(|s| !s.is_empty()).and_then(crate::time::parse_iso).is_some_and(|t| t <= now_ms);
    if closed {
        return Err("poll_closed");
    }
    if let Some(allowed) = poll["allowed_roles"].as_array()
        && !allowed.iter().any(|r| r.as_str().is_some_and(|r| voter_roles.iter().any(|v| v == r)))
    {
        return Err("poll_not_allowed");
    }
    let count = poll["options"].as_array().map_or(0, Vec::len) as f64;
    let mut unique: Vec<i64> = Vec::new();
    for p in picks {
        let Some(n) = p.as_f64().filter(|n| n.fract() == 0.0 && *n >= 0.0 && *n < count) else { return Err("poll_choice") };
        if !unique.contains(&(n as i64)) {
            unique.push(n as i64);
        }
    }
    unique.sort_unstable();
    if poll["multi"] != true && unique.len() > 1 {
        return Err("poll_choice");
    }
    let mut next = poll.clone();
    let votes = next["votes"].as_object_mut().ok_or("poll_missing")?;
    if unique.is_empty() {
        votes.shift_remove(voter);
    } else {
        votes.insert(voter.into(), json!(unique));
    }
    Ok(next)
}

pub(crate) fn vote(state: &State, conn: &Conn, p: &Value) {
    let truthy = |k: &str| crate::js::truthy(p.get(k));
    if !p.is_object() || !truthy("conversationId") || !truthy("messageId") || !p["choices"].is_array() || !truthy("accessToken") {
        return conn.emit("chat:error", "Invalid vote payload".into());
    }
    run(state, conn, "Failed to vote", |db| {
        let now = crate::time::now_ms();
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p, now)? else { return Ok(()) };
        let (conversation_id, message_id) = (crate::js::string(&p["conversationId"]), crate::js::string(&p["messageId"]));
        if let Some(refusal) = crate::send::voice_write_refusal(state, db, &sid, &conversation_id)? {
            conn.emit("chat:error", refusal.into());
            return Ok(());
        }
        if !permissions::may_in_channel(db, &conversation_id, Some(&sid), "add_reactions", Some(&gryt)) {
            conn.emit("chat:error", json!({ "error": "forbidden", "message": "You do not have permission to vote here.", "permission": "add_reactions" }));
            return Ok(());
        }
        let roles = permissions::effective_standing(db, &sid, Some(&gryt)).role_ids;
        let message = msgs::message_by_id(db, &conversation_id, &message_id)?;
        let stored = message.as_ref().and_then(|m| m.get("poll")).filter(|p| p.get("votes").is_some() && p["options"].is_array());
        let result = match stored {
            None => Err("poll_missing"),
            Some(poll) => apply_vote(poll, &sid, p["choices"].as_array().unwrap(), now, &roles),
        };
        let next = match result {
            Ok(next) => next,
            Err(code) => {
                conn.emit("chat:error", json!({ "error": code, "message": crate::polls::refusal(code) }));
                return Ok(());
            }
        };
        db.execute("UPDATE messages SET poll = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![next.to_string(), conversation_id, message_id])?;
        crate::message_cache::changed(state, db, &conversation_id, &message_id);
        let clients = state.clients.lock().unwrap().clone();
        for r in recipients(state, db, &conversation_id, is_dm)? {
            let mut one = Message::new();
            one.insert("poll".into(), next.clone());
            let viewer = clients.get(&r.id).and_then(|c| c.server_user_id.clone());
            let poll = crate::chat::poll_for_viewer(one, viewer.as_deref(), now).remove("poll");
            r.emit("poll:updated", json!({ "conversation_id": conversation_id, "message_id": message_id, "poll": poll }));
        }
        Ok(())
    });
}

const MAX_PINS: i64 = 50;

pub(crate) fn pin(state: &State, conn: &Conn, p: &Value) {
    let truthy = |k: &str| crate::js::truthy(p.get(k));
    if !p.is_object() || !truthy("conversationId") || !truthy("messageId") || !p["pinned"].is_boolean() || !truthy("accessToken") {
        return conn.emit("chat:error", "Invalid pin payload".into());
    }
    run(state, conn, "Failed to pin message", |db| {
        let Some((sid, gryt, is_dm)) = authorise(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        let (conversation_id, message_id) = (crate::js::string(&p["conversationId"]), crate::js::string(&p["messageId"]));
        if !is_dm && !permissions::may_in_channel(db, &conversation_id, Some(&sid), "manage_messages", Some(&gryt)) {
            conn.emit("chat:error", json!({ "error": "forbidden", "message": "You do not have permission to pin messages here.", "permission": "manage_messages" }));
            return Ok(());
        }
        let Some(message) = msgs::message_by_id(db, &conversation_id, &message_id)? else {
            conn.emit("chat:error", "Message not found".into());
            return Ok(());
        };
        let pinned = p["pinned"] == true;
        let already = message.contains_key("pinned_at") == pinned;
        if !already && pinned {
            let count: i64 = db.query_row("SELECT COUNT(*) AS n FROM messages WHERE conversation_id = ? AND pinned_at IS NOT NULL", [&conversation_id], |r| r.get(0))?;
            if count >= MAX_PINS {
                conn.emit("chat:error", json!({ "error": "too_many_pins", "message": format!("A conversation can have {MAX_PINS} pins. Unpin one first.") }));
                return Ok(());
            }
        }
        let updated = if already {
            Some(message)
        } else {
            let (at, by) = if pinned { (Some(crate::time::iso_now()), Some(sid.clone())) } else { (None, None) };
            let changed = db.execute("UPDATE messages SET pinned_at = ?, pinned_by = ? WHERE conversation_id = ? AND message_id = ?", rusqlite::params![at, by, conversation_id, message_id])?;
            crate::message_cache::changed(state, db, &conversation_id, &message_id);
            (changed > 0).then(|| msgs::message_by_id(db, &conversation_id, &message_id)).transpose()?.flatten()
        };
        let Some(updated) = updated else {
            conn.emit("chat:error", "Failed to pin message".into());
            return Ok(());
        };
        let event = json!({
            "conversation_id": conversation_id, "message_id": message_id,
            "pinned_at": updated.get("pinned_at").cloned().unwrap_or(Value::Null), "pinned_by": updated.get("pinned_by").cloned().unwrap_or(Value::Null),
        });
        for r in recipients(state, db, &conversation_id, is_dm)? {
            r.emit("chat:pinned", event.clone());
        }
        if !is_dm {
            crate::discord::outbound::pinned(state, db, &message_id, updated.get("pinned_at").is_some_and(|v| !v.is_null()));
        }
        Ok(())
    });
}

pub(crate) fn pins(state: &State, conn: &Conn, p: &Value) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    let Some(db) = &state.db else { return conn.emit("chat:error", "Failed to fetch pins".into()) };
    let db = db.lock().unwrap();
    let sid = client.as_ref().and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_"));
    let gryt = client.as_ref().and_then(|c| c.gryt_user_id.clone());
    let Some(sid) = sid.filter(|s| permissions::effective_standing(&db, s, gryt.as_deref()).has("read_messages")) else {
        let identified = client.as_ref().and_then(|c| c.server_user_id.as_deref()).is_some_and(|s| !s.is_empty() && !s.starts_with("temp_"));
        return crate::chat::refuse_read(conn, identified, "chat:error");
    };
    if let Some(r) = crate::rate::limited(state, conn, "chat:fetch", &crate::rate::FETCH) {
        return conn.emit("chat:error", r);
    }
    let Some(conversation_id) = p.get("conversationId").and_then(Value::as_str) else { return conn.emit("chat:error", "Invalid pins payload".into()) };
    let result = (|| -> rusqlite::Result<()> {
        if let Err(refusal) = crate::chat::conversation_access(&db, conversation_id, &sid)? {
            conn.emit("chat:error", refusal);
            return Ok(());
        }
        if crate::send::voice_text(&db, conversation_id)? == Some(false) {
            conn.emit("chat:error", crate::send::VOICE_TEXT_OFF.into());
            return Ok(());
        }
        let hidden = msgs::blocked_server_ids_for(&db, &sid)?;
        let pinned: Vec<Message> = msgs::pinned_messages(&db, conversation_id, MAX_PINS)?.into_iter().filter(|m| !hidden.contains(m["sender_server_id"].as_str().unwrap_or(""))).collect();
        let now = crate::time::now_ms();
        let items: Vec<Message> = crate::chat::enrich_senders(&db, pinned)?.into_iter().map(|m| crate::chat::poll_for_viewer(m, Some(&sid), now)).collect();
        let items = crate::chat::enrich_attachments(state, &db, items)?;
        conn.emit("chat:pins", json!({ "conversation_id": conversation_id, "items": items }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("chat:pins failed: {e}");
        conn.emit("chat:error", "Failed to fetch pins".into());
    }
}
