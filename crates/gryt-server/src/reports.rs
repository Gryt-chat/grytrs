use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use crate::auth::tokens::TokenPayload;
use crate::db::members;
use crate::http::State;
use crate::moderation::audit;
use crate::permissions::{self, Standing};
use crate::socket::Conn;

const REASON_MAX: usize = 1000;
const MLS_ID_MAX: usize = 64;
const MLS_TEXT_MAX: usize = 32_000;

struct Report {
    report_id: String,
    message_id: String,
    conversation_id: String,
    reporter: String,
    text: Option<String>,
    attachments: Option<Vec<String>>,
    sender: String,
    sender_nickname: Option<String>,
    unverified: bool,
    created_at: String,
}

fn pending(db: &Connection) -> rusqlite::Result<Vec<Report>> {
    let mut stmt = db.prepare(
        "SELECT report_id, message_id, conversation_id, reporter_server_user_id, message_text, message_attachments, message_sender_server_id,
                message_sender_nickname, unverified, created_at FROM reports WHERE COALESCE(status, 'pending') = 'pending' ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let attachments: Option<String> = r.get(5)?;
        Ok(Report {
            report_id: r.get(0)?,
            message_id: r.get(1)?,
            conversation_id: r.get(2)?,
            reporter: r.get(3)?,
            text: r.get(4)?,
            attachments: attachments.filter(|a| !a.is_empty()).and_then(|a| serde_json::from_str(&a).ok()),
            sender: r.get(6)?,
            sender_nickname: r.get(7)?,
            unverified: r.get::<_, Option<i64>>(8)? == Some(1),
            created_at: r.get(9)?,
        })
    })?;
    rows.collect()
}

fn already_reported(db: &Connection, message_id: &str, reporter: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM reports WHERE message_id = ? AND reporter_server_user_id = ? AND COALESCE(status, 'pending') = 'pending')", [message_id, reporter], |r| r.get(0))
}

fn resolve_for_message(db: &Connection, message_id: &str, resolution: &str, by: &str, conversation_id: Option<&str>) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE reports SET status = ?1, resolved_by_server_user_id = ?2, resolved_at = ?3
         WHERE message_id = ?4 AND (?5 IS NULL OR conversation_id = ?5) AND COALESCE(status, 'pending') = 'pending'",
        params![resolution, by, crate::time::iso_now(), message_id, conversation_id],
    )
    .map(drop)
}

struct Aggregate {
    first: Report,
    reporters: Vec<String>,
    first_at: i64,
    first_at_iso: String,
    ids: Vec<String>,
}

fn aggregated(db: &Connection) -> rusqlite::Result<Vec<Aggregate>> {
    let mut out: Vec<Aggregate> = Vec::new();
    let mut at_message: HashMap<(String, String), usize> = HashMap::new();
    for r in pending(db)? {
        let at = crate::time::parse_iso(&r.created_at).unwrap_or(0);
        let i = *at_message.entry((r.conversation_id.clone(), r.message_id.clone())).or_insert(out.len());
        if let Some(a) = out.get_mut(i) {
            if !a.reporters.contains(&r.reporter) {
                a.reporters.push(r.reporter.clone());
            }
            a.ids.push(r.report_id.clone());
            if at < a.first_at {
                (a.first_at, a.first_at_iso) = (at, r.created_at.clone());
            }
        } else {
            out.push(Aggregate { reporters: vec![r.reporter.clone()], first_at: at, first_at_iso: r.created_at.clone(), ids: vec![r.report_id.clone()], first: r });
        }
    }
    out.sort_by(|a, b| b.reporters.len().cmp(&a.reporters.len()).then(b.first_at.cmp(&a.first_at)));
    Ok(out)
}

fn insert_report(db: &Connection, r: &Report) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO reports (report_id, message_id, conversation_id, reporter_server_user_id, message_text, message_attachments, message_sender_server_id, message_sender_nickname, unverified, status, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pending', ?)",
        params![
            members::random_uuid(), r.message_id, r.conversation_id, r.reporter, r.text, r.attachments.as_ref().map(|a| json!(a).to_string()),
            r.sender, r.sender_nickname, i64::from(r.unverified), crate::time::iso_now()
        ],
    )
    .map(drop)
}

#[track_caller]
fn chat_error(conn: &Conn, v: Value) {
    conn.emit("chat:error", v);
}

pub(crate) fn auth_with(state: &State, db: &Connection, conn: &Conn, p: &Value, perm: Option<&str>) -> rusqlite::Result<Option<(TokenPayload, Standing)>> {
    let Some(a) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(None) };
    let st = permissions::effective_standing(db, &a.server_user_id, Some(&a.gryt_user_id));
    if let Some(perm) = perm.filter(|perm| !st.has(perm)) {
        conn.emit("server:error", json!({ "error": "forbidden", "message": format!("You do not have permission to do that ({perm})."), "permission": perm }));
        return Ok(None);
    }
    Ok(Some((a, st)))
}

fn report_mls_copy(db: &Connection, conn: &Conn, reporter: &str, conversation_id: &str, p: &Value) -> rusqlite::Result<()> {
    let copy = p["mls"].as_object().and_then(|m| {
        let sender = m.get("senderServerUserId")?.as_str().filter(|s| !s.is_empty())?;
        let text = m.get("text")?.as_str().filter(|t| crate::js::len(t) <= MLS_TEXT_MAX)?;
        Some((sender.to_string(), text.to_string()))
    });
    let message_id = p["messageId"].as_str().filter(|m| crate::js::len(m) <= MLS_ID_MAX);
    let (Some((sender, text)), Some(message_id)) = (copy, message_id) else {
        chat_error(conn, "Invalid report payload".into());
        return Ok(());
    };
    let members_of = crate::dm::member_ids(db, conversation_id)?;
    let exists: bool = db.query_row("SELECT count(*) FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get::<_, i64>(0))? > 0;
    if !exists || !members_of.iter().any(|m| m == reporter) || !members_of.contains(&sender) {
        chat_error(conn, "Message not found".into());
        return Ok(());
    }
    if sender == reporter {
        chat_error(conn, "You cannot report your own message".into());
        return Ok(());
    }
    if already_reported(db, message_id, reporter)? {
        conn.emit("report:already_reported", json!({ "messageId": message_id }));
        return Ok(());
    }
    let sender_nickname = members::user_by_server_id(db, &sender)?.map(|u| u.nickname);
    let report = Report {
        report_id: String::new(), message_id: message_id.into(), conversation_id: conversation_id.into(), reporter: reporter.into(), text: Some(text),
        attachments: None, sender, sender_nickname, unverified: true, created_at: String::new(),
    };
    insert_report(db, &report)?;
    conn.emit("report:submitted", json!({ "messageId": message_id }));
    audit(db, Some(reporter), "message_report", Some(message_id), Some(json!({ "conversationId": conversation_id, "unverified": true })));
    Ok(())
}

pub(crate) fn report_message(state: &State, conn: &Conn, p: &Value) {
    let field = |k: &str| p.get(k).filter(|v| crate::js::truthy(Some(v)));
    if field("conversationId").is_none() || field("messageId").is_none() || field("accessToken").is_none() {
        return chat_error(conn, "Invalid report payload".into());
    }
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, None)? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let conversation_id = crate::js::string(&p["conversationId"]);
        if !permissions::may_in_channel(&db, &conversation_id, Some(me), "report_messages", Some(&auth.gryt_user_id)) {
            chat_error(conn, json!({ "error": "forbidden", "message": "You do not have permission to report messages here.", "permission": "report_messages" }));
            return Ok(());
        }
        if let Err(refusal) = crate::chat::conversation_access(&db, &conversation_id, me)? {
            chat_error(conn, refusal);
            return Ok(());
        }
        if p.get("mls").is_some() {
            return report_mls_copy(&db, conn, me, &conversation_id, p);
        }
        let message_id = crate::js::string(&p["messageId"]);
        let Some(message) = crate::db::messages::message_by_id(&db, &conversation_id, &message_id)? else {
            chat_error(conn, "Message not found".into());
            return Ok(());
        };
        let sender = message["sender_server_id"].as_str().unwrap_or("").to_string();
        if sender == me {
            chat_error(conn, "You cannot report your own message".into());
            return Ok(());
        }
        if already_reported(&db, &message_id, me)? {
            conn.emit("report:already_reported", json!({ "messageId": p["messageId"] }));
            return Ok(());
        }
        let report = Report {
            report_id: String::new(), message_id: message_id.clone(), conversation_id: conversation_id.clone(), reporter: me.into(),
            text: message["text"].as_str().map(String::from),
            attachments: message["attachments"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()),
            sender_nickname: members::user_by_server_id(&db, &sender)?.map(|u| u.nickname), sender, unverified: false, created_at: String::new(),
        };
        insert_report(&db, &report)?;
        conn.emit("report:submitted", json!({ "messageId": p["messageId"] }));
        audit(&db, Some(me), "message_report", Some(&message_id), Some(json!({ "conversationId": conversation_id })));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("chat:report failed {e}");
        chat_error(conn, "Failed to submit report".into());
    }
}

pub(crate) fn report_user(state: &State, conn: &Conn, p: &Value) {
    let reason = p.get("reason").and_then(Value::as_str).map(crate::js::trim).unwrap_or("");
    if !crate::js::truthy(p.get("serverUserId")) || !crate::js::truthy(p.get("accessToken")) || reason.is_empty() {
        return chat_error(conn, "Invalid report payload".into());
    }
    if crate::js::len(reason) > REASON_MAX {
        return chat_error(conn, format!("Keep the reason under {REASON_MAX} characters.").into());
    }
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, _)) = auth_with(state, &db, conn, p, Some("report_messages"))? else { return Ok(()) };
        let target_id = crate::js::string(&p["serverUserId"]);
        if target_id == auth.server_user_id {
            chat_error(conn, "You cannot report yourself".into());
            return Ok(());
        }
        let Some(target) = members::user_by_server_id(&db, &target_id)? else {
            chat_error(conn, "User not found".into());
            return Ok(());
        };
        let already: i64 = db.query_row(
            "SELECT count(*) FROM user_reports WHERE status = 'pending' AND reported_server_user_id = ? AND reporter_server_user_id = ?",
            [&target_id, &auth.server_user_id],
            |r| r.get(0),
        )?;
        if already > 0 {
            conn.emit("report:user_already_reported", json!({ "serverUserId": p["serverUserId"] }));
            return Ok(());
        }
        db.execute(
            "INSERT INTO user_reports (report_id, reported_server_user_id, reported_nickname, reporter_server_user_id, reporter_nickname, reason, status, created_at) VALUES (?, ?, ?, ?, ?, ?, 'pending', ?)",
            params![members::random_uuid(), target_id, target.nickname, auth.server_user_id, auth.nickname, reason, crate::time::iso_now()],
        )?;
        conn.emit("report:user_submitted", json!({ "serverUserId": p["serverUserId"] }));
        audit(&db, Some(&auth.server_user_id), "user_report", Some(&target_id), None);
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("user:report failed {e}");
        chat_error(conn, "Failed to submit report".into());
    }
}

fn user_reports(db: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut stmt = db.prepare(
        "SELECT report_id, reported_server_user_id, reported_nickname, reporter_server_user_id, reporter_nickname, reason, created_at FROM user_reports WHERE status = 'pending' ORDER BY created_at ASC",
    )?;
    type Row = (String, String, Option<String>, String, Option<String>, String, String);
    let rows: Vec<Row> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut by: Vec<(String, Option<String>, Vec<String>, Vec<Value>, i64, String, Vec<String>)> = Vec::new();
    for (id, reported, nick, reporter, reporter_nick, reason, at) in rows {
        let t = crate::time::parse_iso(&at).unwrap_or(0);
        let i = match by.iter().position(|e| e.0 == reported) {
            Some(i) => i,
            None => {
                by.push((reported.clone(), nick.clone(), Vec::new(), Vec::new(), t, at.clone(), Vec::new()));
                by.len() - 1
            }
        };
        let e = &mut by[i];
        if nick.is_some() {
            e.1 = nick;
        }
        if !e.2.contains(&reporter) {
            e.2.push(reporter.clone());
        }
        e.6.push(id);
        e.3.push(json!({ "reporterServerUserId": reporter, "reporterNickname": reporter_nick, "reason": reason, "createdAt": crate::time::reiso(&at) }));
        if t < e.4 {
            (e.4, e.5) = (t, at);
        }
    }
    by.sort_by(|a, b| b.2.len().cmp(&a.2.len()).then(a.4.cmp(&b.4)));
    Ok(by
        .into_iter()
        .map(|(reported, nick, reporters, reasons, _, first, ids)| {
            json!({
                "reportedServerUserId": reported, "reportedNickname": nick, "reportCount": reporters.len(), "reporters": reporters, "reasons": reasons,
                "firstReportedAt": crate::time::reiso(&first), "reportIds": ids,
            })
        })
        .collect())
}

// A DM has no channel to check, so only those who act on reports see the ones made in a DM.
pub(crate) fn may_see_reported(db: &Connection, conversation_id: &str, st: &Standing, sid: &str, gryt: Option<&str>) -> rusqlite::Result<bool> {
    if crate::db::messages::conversation_kind(db, conversation_id)?.is_some() {
        return Ok(st.has("manage_reports"));
    }
    permissions::may_view_channel(db, conversation_id, sid, gryt)
}

pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("view_reports"))? else { return Ok(()) };
        let all = aggregated(&db)?;
        let users = user_reports(&db)?;
        let mut visible = Vec::new();
        for a in all {
            if may_see_reported(&db, &a.first.conversation_id, &st, &auth.server_user_id, Some(&auth.gryt_user_id))? {
                visible.push(a);
            }
        }
        let mut files: HashMap<String, crate::db::messages::FileRow> = HashMap::new();
        for id in visible.iter().flat_map(|a| a.first.attachments.iter().flatten()) {
            if !files.contains_key(id)
                && let Some(f) = crate::db::messages::file_row(&db, id)?
            {
                files.insert(id.clone(), f);
            }
        }
        let reports: Vec<Value> = visible
            .into_iter()
            .map(|a| {
                let r = &a.first;
                let enriched = r.attachments.as_ref().map(|ids| {
                    ids.iter()
                        .map(|id| match files.get(id) {
                            None => json!({ "file_id": id, "mime": null, "size": null, "original_name": null, "width": null, "height": null, "has_thumbnail": false }),
                            Some(f) => json!({
                                "file_id": id, "mime": f.mime, "size": f.size, "original_name": f.original_name, "width": f.width, "height": f.height,
                                "has_thumbnail": f.has_thumbnail,
                            }),
                        })
                        .collect::<Vec<_>>()
                });
                let mut o = Map::new();
                for (k, v) in [
                    ("messageId", json!(r.message_id)), ("conversationId", json!(r.conversation_id)), ("messageText", json!(r.text)),
                    ("attachments", json!(r.attachments)), ("enrichedAttachments", json!(enriched)), ("senderServerUserId", json!(r.sender)),
                    ("senderNickname", json!(r.sender_nickname)),
                ] {
                    o.insert(k.into(), v);
                }
                if r.unverified {
                    o.insert("unverified".into(), true.into());
                }
                o.insert("reportCount".into(), a.reporters.len().into());
                o.insert("reporters".into(), json!(a.reporters));
                o.insert("firstReportedAt".into(), crate::time::reiso(&a.first_at_iso).into());
                o.insert("reportIds".into(), json!(a.ids));
                Value::Object(o)
            })
            .collect();
        conn.emit("reports:list", json!({ "serverId": state.cfg.server_id, "userReports": users, "reports": reports }));
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("reports:list failed {e}");
        conn.emit("server:error", json!({ "error": "reports_failed", "message": "Failed to load reports." }));
    }
}

pub(crate) fn outranks(db: &Connection, conn: &Conn, me: &TokenPayload, st: &Standing, target: &str, action: &str) -> bool {
    let refuse = |m: String| conn.emit("server:error", json!({ "error": "forbidden", "message": m }));
    if target == me.server_user_id {
        refuse(format!("Cannot {action} yourself."));
        return false;
    }
    if !st.is_main_owner && st.rank <= permissions::rank_of(db, target) {
        refuse(format!("Cannot {action} a user with an equal or higher role."));
        return false;
    }
    true
}

fn audience(state: &State, db: &Connection, conversation_id: &str) -> rusqlite::Result<Vec<Conn>> {
    let is_dm = crate::db::messages::conversation_kind(db, conversation_id)?.is_some();
    crate::edits::recipients(state, db, conversation_id, is_dm)
}

// Each reader hears only of the conversations they can read, so a purge doesn't list somebody's DMs to everyone.
pub(crate) fn tell_purged(state: &State, db: &Connection, target: &str, affected: &[&str]) -> rusqlite::Result<()> {
    let mut seen_by: Vec<(Conn, Vec<&str>)> = Vec::new();
    for c in affected {
        for s in audience(state, db, c)? {
            match seen_by.iter_mut().find(|(x, _)| x.id == s.id) {
                Some((_, list)) => list.push(c),
                None => seen_by.push((s, vec![*c])),
            }
        }
    }
    for (s, list) in &seen_by {
        s.emit("chat:purge_user", json!({ "sender_server_user_id": target, "affected_conversations": list }));
    }
    Ok(())
}

fn was_reported(db: &Connection, conversation_id: &str, message_id: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM reports WHERE conversation_id = ? AND message_id = ? AND COALESCE(status, 'pending') = 'pending')", [conversation_id, message_id], |r| r.get(0))
}

pub(crate) fn resolve(state: &State, conn: &Conn, p: &Value) {
    let field = |k: &str| p.get(k).filter(|v| crate::js::truthy(Some(v)));
    if field("messageId").is_none() || field("action").is_none() || field("accessToken").is_none() {
        return conn.emit("server:error", json!({ "error": "invalid_payload", "message": "Missing required fields." }));
    }
    let Some(db) = &state.db else { return };
    let mut announce = false;
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_reports"))? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let message_id = crate::js::string(&p["messageId"]);
        let conversation_id = field("conversationId").map(crate::js::string);
        match p["action"].as_str() {
            Some("approve") => {
                resolve_for_message(&db, &message_id, "approved", me, conversation_id.as_deref())?;
                audit(&db, Some(me), "report_approve", Some(&message_id), None);
                conn.emit("reports:resolved", json!({ "messageId": p["messageId"], "action": "approve" }));
            }
            Some("delete") => {
                if let Some(c) = &conversation_id
                    && !was_reported(&db, c, &message_id)?
                {
                    conn.emit("server:error", json!({ "error": "not_found", "message": "That message has not been reported." }));
                    return Ok(());
                }
                if let Some(c) = &conversation_id
                    && crate::readme::is_page(&db, c, &message_id)?
                {
                    conn.emit("server:error", json!({ "error": "readme_page", "message": "This is a page, not a message. Delete it from the page itself." }));
                    return Ok(());
                }
                resolve_for_message(&db, &message_id, "deleted", me, conversation_id.as_deref())?;
                if let Some(c) = &conversation_id
                    && let Some(message) = crate::db::messages::message_by_id(&db, c, &message_id)?
                {
                    let is_dm = crate::db::messages::conversation_kind(&db, c)?.is_some();
                    crate::edits::delete_everywhere(state, &db, c, &message_id, &message, is_dm)?;
                }
                audit(&db, Some(me), "report_delete", Some(&message_id), Some(json!({ "conversationId": conversation_id })).map(drop_null));
                conn.emit("reports:resolved", json!({ "messageId": p["messageId"], "action": "delete" }));
            }
            Some("delete_all_and_ban") => {
                let Some(target) = field("senderServerUserId").map(crate::js::string) else {
                    conn.emit("server:error", json!({ "error": "invalid_payload", "message": "senderServerUserId required for ban." }));
                    return Ok(());
                };
                if !st.has("ban_members") || !st.has("manage_messages") {
                    conn.emit("server:error", json!({ "error": "forbidden", "message": "Deleting everything and banning needs Ban members and Manage messages." }));
                    return Ok(());
                }
                if !outranks(&db, conn, &auth, &st, &target, "ban") {
                    return Ok(());
                }
                resolve_for_message(&db, &message_id, "deleted", me, None)?;
                let not_a_page = crate::readme::and_not_a_page(&db)?;
                let deleted: Vec<(String, String)> =
                    db.prepare(&format!("SELECT conversation_id, message_id FROM messages WHERE sender_server_id = ?{not_a_page}"))?.query_map([&target], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
                db.execute(&format!("DELETE FROM messages WHERE sender_server_id = ?{not_a_page}"), [&target])?;
                crate::message_cache::reset(state);
                for a in aggregated(&db)? {
                    if a.first.sender == target {
                        resolve_for_message(&db, &a.first.message_id, "deleted", me, None)?;
                    }
                }
                let mut affected: Vec<&str> = Vec::new();
                for (c, _) in &deleted {
                    if !affected.contains(&c.as_str()) {
                        affected.push(c);
                    }
                }
                for c in &affected {
                    for s in audience(state, &db, c)? {
                        for (dc, m) in deleted.iter().filter(|(dc, _)| dc == c) {
                            s.emit("chat:deleted", json!({ "conversation_id": dc, "message_id": m }));
                        }
                    }
                }
                tell_purged(state, &db, &target, &affected)?;
                let gryt = crate::moderation::gryt_of(state, &db, &target)?;
                if let Some(g) = &gryt {
                    let reason = "Banned via report review (all messages deleted)";
                    crate::moderation::ban(&db, g, me, Some(reason), None)?;
                    crate::moderation::evict(state, &db, &target, g, "ban", Some(reason))?;
                }
                audit(&db, Some(me), "report_delete_all_and_ban", Some(&target), Some(json!({ "deletedCount": deleted.len(), "affectedConversations": affected, "banned": gryt.is_some() })));
                conn.emit("reports:resolved", json!({ "messageId": p["messageId"], "action": "delete_all_and_ban", "deletedCount": deleted.len() }));
                announce = true;
            }
            _ => {}
        }
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("reports:resolve failed {e}");
        conn.emit("server:error", json!({ "error": "resolve_failed", "message": "Failed to resolve report." }));
    }
    if announce {
        crate::members::announce(state);
    }
}

fn drop_null(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.retain(|_, x| !x.is_null());
    }
    v
}

pub(crate) fn resolve_user(state: &State, conn: &Conn, p: &Value) {
    let field = |k: &str| p.get(k).filter(|v| crate::js::truthy(Some(v)));
    if field("reportedServerUserId").is_none() || field("action").is_none() || field("accessToken").is_none() {
        return conn.emit("server:error", json!({ "error": "invalid_payload", "message": "Missing required fields." }));
    }
    let Some(action) = p["action"].as_str().filter(|a| ["dismiss", "kick", "ban"].contains(a)) else {
        return conn.emit("server:error", json!({ "error": "invalid_payload", "message": "Unknown action." }));
    };
    let Some(db) = &state.db else { return };
    let mut announce = false;
    let result = (|| -> rusqlite::Result<()> {
        let db = db.lock().unwrap();
        let Some((auth, st)) = auth_with(state, &db, conn, p, Some("manage_reports"))? else { return Ok(()) };
        let me = auth.server_user_id.as_str();
        let target = crate::js::string(&p["reportedServerUserId"]);
        let close = |resolution: &str| db.execute(
            "UPDATE user_reports SET status = ?, resolved_by_server_user_id = ?, resolved_at = ? WHERE reported_server_user_id = ? AND status = 'pending'",
            params![resolution, me, crate::time::iso_now(), target],
        );
        if action == "dismiss" {
            let closed = close("dismissed")?;
            audit(&db, Some(me), "user_report_dismiss", Some(&target), Some(json!({ "closed": closed })));
            conn.emit("reports:user_resolved", json!({ "reportedServerUserId": p["reportedServerUserId"], "action": "dismiss" }));
            return Ok(());
        }
        let perm = if action == "ban" { "ban_members" } else { "kick_members" };
        if !st.has(perm) {
            conn.emit("server:error", json!({ "error": "forbidden", "message": format!("You do not have permission to do that ({perm})."), "permission": perm }));
            return Ok(());
        }
        if !outranks(&db, conn, &auth, &st, &target, action) {
            return Ok(());
        }
        close("actioned")?;
        let gryt = crate::moderation::gryt_of(state, &db, &target)?;
        if let Some(g) = &gryt {
            let given = match p.get("reason") {
                None | Some(Value::Null) => None,
                Some(Value::String(r)) => Some(crate::js::slice(crate::js::trim(r), REASON_MAX).to_string()),
                Some(_) => return Err(rusqlite::Error::InvalidQuery),
            };
            let fallback = if action == "ban" { "Banned via report review" } else { "Kicked via report review" };
            let reason = given.filter(|r| !r.is_empty()).unwrap_or(fallback.into());
            if action == "ban" {
                crate::moderation::ban(&db, g, me, Some(&reason), None)?;
            }
            crate::moderation::evict(state, &db, &target, g, action, Some(&reason))?;
        }
        audit(&db, Some(me), if action == "ban" { "user_report_ban" } else { "user_report_kick" }, Some(&target), Some(json!({ "evicted": gryt.is_some() })));
        conn.emit("reports:user_resolved", json!({ "reportedServerUserId": p["reportedServerUserId"], "action": action }));
        announce = true;
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("reports:resolve_user failed {e}");
        conn.emit("server:error", json!({ "error": "resolve_failed", "message": "Failed to resolve report." }));
    }
    if announce {
        crate::members::announce(state);
    }
}

#[cfg(test)]
mod resolve_tests {
    use super::{aggregated, resolve_for_message, was_reported};

    #[test]
    fn a_report_counts_until_it_is_resolved_however_many_came_after() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("db/schema.sql")).unwrap();
        let add = |id: &str, message: &str, at: i64| {
            db.execute(
                "INSERT INTO reports (report_id, message_id, conversation_id, reporter_server_user_id, message_sender_server_id, status, created_at) VALUES (?, ?, 'general', 'u1', 'u2', 'pending', ?)",
                [id.to_string(), message.to_string(), crate::time::iso(at)],
            )
            .unwrap();
        };
        add("r-first", "m1", 0);
        for i in 0..150 {
            add(&format!("r{i}"), &format!("n{i}"), 1_000 + i);
        }
        assert_eq!(aggregated(&db).unwrap().len(), 151);
        assert!(was_reported(&db, "general", "m1").unwrap());
        assert!(!was_reported(&db, "general", "m2").unwrap());
        assert!(!was_reported(&db, "dm_a", "m1").unwrap());
        resolve_for_message(&db, "m1", "approved", "mod", Some("dm_a")).unwrap();
        assert!(was_reported(&db, "general", "m1").unwrap());
        resolve_for_message(&db, "m1", "approved", "mod", None).unwrap();
        assert!(!was_reported(&db, "general", "m1").unwrap());
        assert_eq!(aggregated(&db).unwrap().len(), 150);
    }

    #[test]
    fn a_report_in_a_dm_shows_only_to_those_who_manage_reports() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("db/schema.sql")).unwrap();
        db.execute("INSERT INTO conversations (conversation_id, kind, created_at) VALUES ('dm_a', 'dm', '2026-01-01T00:00:00.000Z')", []).unwrap();
        let mut viewer = crate::permissions::effective_standing(&db, "mod", None);
        viewer.permissions = vec!["view_reports"];
        assert!(!super::may_see_reported(&db, "dm_a", &viewer, "mod", None).unwrap());
        viewer.permissions.push("manage_reports");
        assert!(super::may_see_reported(&db, "dm_a", &viewer, "mod", None).unwrap());
    }
}
