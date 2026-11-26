//! Direct messages: the contact gate (`socket/utils/contactGate.ts`) and how a conversation
//! looks to one member (`socket/handlers/dm.ts`, `db/sqlite/conversations.ts`).

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::auth::tokens::TokenPayload;
use crate::db::members;
use crate::http::State;
use crate::socket::Conn;

/// `directConversationId`: the sorted pair, hashed, so either side names the same DM.
pub fn direct_conversation_id(a: &str, b: &str) -> String {
    let mut pair = [a, b];
    pair.sort();
    let digest = Sha256::digest(format!("{}\0{}", pair[0], pair[1]).as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("dm_{}", &hex[..32])
}

pub fn member_ids(db: &Connection, conversation_id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = db.prepare("SELECT server_user_id FROM conversation_members WHERE conversation_id = ?")?;
    stmt.query_map([conversation_id], |r| r.get(0))?.collect()
}

/// "everyone", "friends" or "nobody", with no row or an unknown word reading as friends.
pub(crate) fn messages_rule(db: &Connection, gryt_user_id: &str) -> rusqlite::Result<String> {
    let rule: Option<String> = db.query_row("SELECT messages FROM contact_prefs WHERE gryt_user_id = ?", [gryt_user_id], |r| r.get(0)).optional()?;
    Ok(rule.filter(|r| ["everyone", "friends", "nobody"].contains(&r.as_str())).unwrap_or("friends".into()))
}

/// `isFriendOf`: a friend here, or until they have one, somebody they've written to one-to-one.
fn is_friend_of(db: &Connection, recipient: &members::User, sender: &members::User) -> rusqlite::Result<bool> {
    let (a, b) = if recipient.gryt_user_id < sender.gryt_user_id { (&recipient.gryt_user_id, &sender.gryt_user_id) } else { (&sender.gryt_user_id, &recipient.gryt_user_id) };
    let exists = |sql: &str, args: &[&dyn rusqlite::ToSql]| db.query_row(sql, args, |_| Ok(())).optional().map(|r| r.is_some());
    if exists("SELECT 1 FROM friendships WHERE a_gryt_user_id = ? AND b_gryt_user_id = ?", &[a, b])? {
        return Ok(true);
    }
    let g = &recipient.gryt_user_id;
    if exists("SELECT 1 FROM friendships WHERE a_gryt_user_id = ? OR b_gryt_user_id = ? LIMIT 1", &[g, g])? {
        return Ok(false);
    }
    let r = &recipient.server_user_id;
    let dm = direct_conversation_id(r, &sender.server_user_id);
    exists("SELECT 1 FROM messages WHERE conversation_id = ? AND (sender_server_id = ? OR mls_sender_server_id = ?) LIMIT 1", &[&dm, r, r])
}

fn calls_rule(db: &Connection, gryt_user_id: &str) -> rusqlite::Result<String> {
    let rule: Option<String> = db.query_row("SELECT calls FROM contact_prefs WHERE gryt_user_id = ?", [gryt_user_id], |r| r.get(0)).optional()?;
    Ok(rule.filter(|r| ["everyone", "friends", "nobody"].contains(&r.as_str())).unwrap_or("friends".into()))
}

/// `mayCall`: a call has to pass the recipient's message setting and their call setting.
pub fn may_call(db: &Connection, sender: &str, recipient: &str) -> rusqlite::Result<bool> {
    let Some(r) = members::user_by_server_id(db, recipient)? else { return Ok(false) };
    let s = members::user_by_server_id(db, sender)?;
    for rule in [messages_rule(db, &r.gryt_user_id)?, calls_rule(db, &r.gryt_user_id)?] {
        let ok = match rule.as_str() {
            "everyone" => true,
            "nobody" => false,
            _ => match &s {
                Some(s) => is_friend_of(db, &r, s)?,
                None => false,
            },
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `mayMessage`: the recipient's own setting, which nobody gets past, owner included.
pub fn may_message(db: &Connection, sender: &str, recipient: &str) -> rusqlite::Result<bool> {
    let Some(r) = members::user_by_server_id(db, recipient)? else { return Ok(false) };
    match messages_rule(db, &r.gryt_user_id)?.as_str() {
        "everyone" => Ok(true),
        "nobody" => Ok(false),
        _ => match members::user_by_server_id(db, sender)? {
            Some(s) => is_friend_of(db, &r, &s),
            None => Ok(false),
        },
    }
}

type Row = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

/// How one member sees a conversation; None once everybody else has left.
fn build_view(db: &Connection, server_user_id: &str, conversation_id: &str, (kind, name, icon, created, last): Row) -> rusqlite::Result<Option<Value>> {
    let group = kind.as_deref() == Some("group");
    let mut stmt = db.prepare("SELECT server_user_id FROM conversation_members WHERE conversation_id = ? AND server_user_id != ?")?;
    let others: Vec<String> = stmt.query_map([conversation_id, server_user_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut members_out = Vec::new();
    for id in others {
        let u = members::user_by_server_id(db, &id)?;
        members_out.push(json!({
            "server_user_id": id,
            "nickname": u.as_ref().map_or("Unknown".to_string(), |u| u.nickname.clone()),
            "avatar_file_id": u.as_ref().and_then(|u| u.avatar_file_id.clone()),
            "avatar_worn": u.as_ref().and_then(|u| u.avatar_worn.clone()),
        }));
    }
    // Everybody else has left, so there's no name to give it.
    if members_out.is_empty() {
        return Ok(None);
    }
    let reiso = |s: Option<String>| s.filter(|s| !s.is_empty()).map(|s| crate::time::reiso(&s));
    Ok(Some(json!({
        "conversation_id": conversation_id,
        "kind": if group { "group" } else { "dm" },
        "name": if group { name } else { None },
        "icon_file_id": if group { icon } else { None },
        "created_at": reiso(created).unwrap_or_else(|| crate::time::iso(0)),
        "last_message_at": reiso(last),
        "members": members_out.clone(),
        "other": members_out[0],
    })))
}

const COLUMNS: &str = "c.kind, c.name, c.icon_file_id, c.created_at, c.last_message_at";
/// An empty one-to-one is in nobody's list but its opener's. Groups are exempt.
const LISTED: &str = "(c.kind != 'dm' OR c.last_message_at IS NOT NULL OR c.created_by_server_user_id = ?)";

/// This conversation as it shows in one member's list, or None when it isn't in it:
/// `directConversationViews(...).find(...)`.
pub fn view_in_list(db: &Connection, server_user_id: &str, conversation_id: &str) -> rusqlite::Result<Option<Value>> {
    let sql = format!("SELECT {COLUMNS} FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id WHERE m.server_user_id = ? AND c.conversation_id = ? AND {LISTED}");
    let Some(r) = db.query_row(&sql, [server_user_id, conversation_id, server_user_id], row).optional()? else { return Ok(None) };
    build_view(db, server_user_id, conversation_id, r)
}

/// `conversationViewFor`: any conversation they're in, listed or not.
fn view_for(db: &Connection, server_user_id: &str, conversation_id: &str) -> rusqlite::Result<Option<Value>> {
    let sql = format!("SELECT {COLUMNS} FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id WHERE m.server_user_id = ? AND c.conversation_id = ?");
    let Some(r) = db.query_row(&sql, [server_user_id, conversation_id], row).optional()? else { return Ok(None) };
    build_view(db, server_user_id, conversation_id, r)
}

/// `directConversationViews`: most recent first, an unused one by when it was opened.
fn views(db: &Connection, server_user_id: &str) -> rusqlite::Result<Vec<Value>> {
    let sql = format!(
        "SELECT c.conversation_id, {COLUMNS} FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id
         WHERE m.server_user_id = ? AND {LISTED} ORDER BY COALESCE(c.last_message_at, c.created_at) DESC"
    );
    let rows: Vec<(String, Row)> = db
        .prepare(&sql)?
        .query_map([server_user_id, server_user_id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, r) in rows {
        out.extend(build_view(db, server_user_id, &id, r)?);
    }
    Ok(out)
}

/// `touchConversation`.
pub fn touch(db: &Connection, conversation_id: &str, at: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE conversations SET last_message_at = ? WHERE conversation_id = ?", [at, conversation_id]).map(drop)
}

/// Whether the conversation has had a message yet, read before the send.
pub fn is_empty(db: &Connection, conversation_id: &str) -> rusqlite::Result<bool> {
    let last: Option<Option<String>> = db.query_row("SELECT last_message_at FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get(0)).optional()?;
    Ok(last.flatten().is_none_or(|l| l.is_empty()))
}

const MAX_CONVERSATION_MEMBERS: usize = 10;
const MESSAGES_REFUSED: &str = "They're not taking messages from you on this server.";

fn err(conn: &Conn, code: &str, message: &str) {
    conn.emit("dm:error", json!({ "error": code, "message": message }));
}

fn has_str(p: &Value, keys: &[&str]) -> bool {
    keys.iter().all(|k| p.get(*k).is_some_and(Value::is_string))
}

/// `requireAuth`, then each permission in turn, refused as TS refuses them.
fn auth(state: &State, db: &Connection, conn: &Conn, p: &Value, perms: &[&str]) -> rusqlite::Result<Option<TokenPayload>> {
    let Some(a) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(None) };
    let standing = crate::permissions::effective_standing(db, &a.server_user_id, Some(&a.gryt_user_id));
    if let Some(perm) = perms.iter().find(|perm| !standing.has(perm)) {
        conn.emit("server:error", json!({ "error": "forbidden", "message": format!("You do not have permission to do that ({perm})."), "permission": perm }));
        return Ok(None);
    }
    Ok(Some(a))
}

fn dms_off(db: &Connection, conn: &Conn) -> bool {
    let off = members::server_config(db).ok().flatten().is_some_and(|c| !c.allow_dms);
    if off {
        err(conn, "dms_disabled", "Direct messages are turned off on this server");
    }
    off
}

pub(crate) fn either_has_blocked(db: &Connection, a: &str, b: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT 1 FROM blocks WHERE (blocker_gryt_user_id = ? AND blocked_gryt_user_id = ?) OR (blocker_gryt_user_id = ? AND blocked_gryt_user_id = ?) LIMIT 1",
        [a, b, b, a],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

fn kind(db: &Connection, conversation_id: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT kind FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get::<_, Option<String>>(0))
        .optional()
        .map(|k| k.map(|k| if k.as_deref() == Some("group") { "group".into() } else { "dm".into() }))
}

pub(crate) fn sockets_of(state: &State, server_user_id: &str) -> Vec<Conn> {
    let clients = state.clients.lock().unwrap();
    let mut out: Vec<Conn> = state.sockets.lock().unwrap().values().filter(|c| clients.get(&c.id).and_then(|c| c.server_user_id.as_deref()) == Some(server_user_id)).cloned().collect();
    out.sort_by_key(|c| c.seq);
    out
}

fn add_member(db: &Connection, conversation_id: &str, server_user_id: &str, at: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO conversation_members (conversation_id, server_user_id, created_at) VALUES (?, ?, ?) ON CONFLICT(conversation_id, server_user_id) DO NOTHING",
        [conversation_id, server_user_id, at],
    )
    .map(drop)
}

/// Trimmed to 80, and blank back to reading the name off the members.
fn set_name(db: &Connection, conversation_id: &str, name: Option<&str>) -> rusqlite::Result<()> {
    let name = name.map(|n| crate::js::slice(crate::js::trim(n), 80)).filter(|n| !n.is_empty());
    db.execute("UPDATE conversations SET name = ? WHERE conversation_id = ? AND kind = 'group'", rusqlite::params![name, conversation_id]).map(drop)
}

fn set_icon(db: &Connection, conversation_id: &str, file_id: Option<&str>) -> rusqlite::Result<()> {
    db.execute("UPDATE conversations SET icon_file_id = ? WHERE conversation_id = ? AND kind = 'group'", rusqlite::params![file_id, conversation_id]).map(drop)
}

/// A group picture is shown to every member, so it has to be readable first.
fn icon_refused(db: &Connection, conn: &Conn, p: &Value, auth: &TokenPayload) -> bool {
    let Some(icon) = p.get("iconFileId").and_then(Value::as_str).filter(|i| !i.is_empty()) else { return false };
    let refused = crate::files::read_verdict(db, icon, Some(&auth.server_user_id), Some(&auth.gryt_user_id)) != crate::files::Verdict::Allowed;
    if refused {
        err(conn, "unknown_file", "That picture is not available");
    }
    refused
}

fn is_bot(user: &members::User) -> bool {
    user.gryt_user_id.starts_with(crate::auth::identity::BOT_SUB_PREFIX)
}

/// `dropMlsGroupForConversation`: a DM id comes from the pair, so a group left behind would
/// be handed to the next conversation those two open.
pub(crate) fn drop_mls_group(db: &Connection, conversation_id: &str) -> rusqlite::Result<()> {
    let group: Option<String> = db.query_row("SELECT group_id FROM mls_groups WHERE conversation_id = ?", [conversation_id], |r| r.get(0)).optional()?;
    if let Some(g) = group {
        for table in ["mls_log", "mls_welcomes", "mls_groups"] {
            db.execute(&format!("DELETE FROM {table} WHERE group_id = ?"), [&g])?;
        }
    }
    Ok(())
}

/// `purgeOrphanedConversations`: nobody active left in it, so nothing of it is kept.
fn purge_orphaned(db: &Connection) -> rusqlite::Result<()> {
    let ids: Vec<String> = db
        .prepare(
            "SELECT c.conversation_id FROM conversations c WHERE NOT EXISTS (
               SELECT 1 FROM conversation_members m JOIN users u ON u.server_user_id = m.server_user_id WHERE m.conversation_id = c.conversation_id AND u.is_active = 1)",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in ids {
        drop_mls_group(db, &id)?;
        for table in ["messages", "conversation_members", "conversations"] {
            db.execute(&format!("DELETE FROM {table} WHERE conversation_id = ?"), [&id])?;
        }
    }
    Ok(())
}

fn run(state: &State, conn: &Conn, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return err(conn, "failed", failed) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed}: {e}");
        err(conn, "failed", failed);
    }
}

/// The caller's own side comes from the verified token.
pub(crate) fn open(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "targetServerUserId"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not open the conversation", |db| {
        let Some(a) = auth(state, db, conn, p, &["send_direct_messages"])? else { return Ok(()) };
        if dms_off(db, conn) {
            return Ok(());
        }
        let (me, target) = (a.server_user_id.as_str(), p["targetServerUserId"].as_str().unwrap());
        if target == me {
            err(conn, "invalid_target", "You cannot open a conversation with yourself");
            return Ok(());
        }
        let Some(user) = members::user_by_server_id(db, target)?.filter(|u| u.is_active) else {
            err(conn, "unknown_member", "That person is not a member of this server");
            return Ok(());
        };
        if is_bot(&user) {
            err(conn, "invalid_target", "You cannot message a bot");
            return Ok(());
        }
        // `unknown_member` on purpose: a client would render the real reason.
        if either_has_blocked(db, &a.gryt_user_id, &user.gryt_user_id)? {
            err(conn, "unknown_member", "That person is not a member of this server");
            return Ok(());
        }
        let id = direct_conversation_id(me, target);
        if kind(db, &id)?.is_none() {
            if !may_message(db, me, target)? {
                err(conn, "contact_refused", MESSAGES_REFUSED);
                return Ok(());
            }
            let now = crate::time::iso_now();
            db.execute("INSERT INTO conversations (conversation_id, kind, created_by_server_user_id, created_at) VALUES (?, 'dm', ?, ?) ON CONFLICT(conversation_id) DO NOTHING", [&id, me, &now])?;
            add_member(db, &id, me, &now)?;
            add_member(db, &id, target, &now)?;
        }
        // The other end only once there's something to tell them about.
        let audience = if is_empty(db, &id)? { vec![me] } else { vec![me, target] };
        for sid in audience {
            if let Some(view) = view_for(db, sid, &id)? {
                for c in sockets_of(state, sid) {
                    c.emit("dm:opened", view.clone());
                }
            }
        }
        Ok(())
    });
}

/// A new id every time: adding somebody to a one-to-one leaves the pair as it was.
pub(crate) fn group_create(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken"]) || !p.get("memberIds").is_some_and(Value::is_array) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not start the group", |db| {
        let Some(a) = auth(state, db, conn, p, &["send_direct_messages", "create_groups"])? else { return Ok(()) };
        if dms_off(db, conn) {
            return Ok(());
        }
        let me = a.server_user_id.as_str();
        let mut targets: Vec<&str> = Vec::new();
        for id in p["memberIds"].as_array().unwrap().iter().filter_map(Value::as_str).filter(|id| *id != me) {
            if !targets.contains(&id) {
                targets.push(id);
            }
        }
        if targets.len() < 2 {
            err(conn, "too_few", "A group needs at least two other people");
            return Ok(());
        }
        if targets.len() + 1 > MAX_CONVERSATION_MEMBERS {
            err(conn, "too_many", &format!("A group can hold {MAX_CONVERSATION_MEMBERS} people"));
            return Ok(());
        }
        for id in &targets {
            let Some(user) = members::user_by_server_id(db, id)?.filter(|u| u.is_active) else {
                err(conn, "unknown_member", "Somebody in that list is not a member of this server");
                return Ok(());
            };
            if is_bot(&user) {
                err(conn, "invalid_target", "You cannot add a bot to a group");
                return Ok(());
            }
            if either_has_blocked(db, &a.gryt_user_id, &user.gryt_user_id)? {
                err(conn, "unknown_member", "Somebody in that list is not a member of this server");
                return Ok(());
            }
            if !may_message(db, me, id)? {
                let message = format!("{} isn't taking messages from you on this server.", user.nickname);
                conn.emit("dm:error", json!({ "error": "contact_refused", "message": message, "server_user_id": id }));
                return Ok(());
            }
        }
        if icon_refused(db, conn, p, &a) {
            return Ok(());
        }
        let id = format!("dm_g{}", members::random_uuid().replace('-', ""));
        let now = crate::time::iso_now();
        db.execute("INSERT INTO conversations (conversation_id, kind, created_by_server_user_id, created_at) VALUES (?, 'group', ?, ?)", [&id, me, &now])?;
        let everyone: Vec<String> = std::iter::once(me).chain(targets.iter().copied()).map(String::from).collect();
        for m in &everyone {
            add_member(db, &id, m, &now)?;
        }
        if let Some(name) = p.get("name").and_then(Value::as_str).filter(|n| !crate::js::trim(n).is_empty()) {
            set_name(db, &id, Some(name))?;
        }
        if let Some(icon) = p.get("iconFileId").and_then(Value::as_str).filter(|i| !i.is_empty()) {
            set_icon(db, &id, Some(icon))?;
        }
        crate::send::announce_conversation(state, db, &id, &everyone);
        Ok(())
    });
}

/// Anybody in a group may add to it; `create_groups` too, or an old group still grows.
pub(crate) fn group_add(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId", "targetServerUserId"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not add them", |db| {
        let Some(a) = auth(state, db, conn, p, &["send_direct_messages", "create_groups"])? else { return Ok(()) };
        let (me, conversation_id, target) = (a.server_user_id.as_str(), p["conversationId"].as_str().unwrap(), p["targetServerUserId"].as_str().unwrap());
        let members_now = member_ids(db, conversation_id)?;
        let Some(k) = kind(db, conversation_id)?.filter(|_| members_now.iter().any(|m| m == me)) else {
            err(conn, "not_found", "No such conversation");
            return Ok(());
        };
        if k != "group" {
            err(conn, "not_a_group", "Start a group to add more people");
            return Ok(());
        }
        let user = members::user_by_server_id(db, target)?;
        let Some(user) = user.filter(|u| u.is_active && !is_bot(u)) else {
            err(conn, "unknown_member", "That person is not a member of this server");
            return Ok(());
        };
        if either_has_blocked(db, &a.gryt_user_id, &user.gryt_user_id)? {
            err(conn, "unknown_member", "That person is not a member of this server");
            return Ok(());
        }
        if !may_message(db, me, target)? {
            conn.emit("dm:error", json!({ "error": "contact_refused", "message": MESSAGES_REFUSED, "server_user_id": target }));
            return Ok(());
        }
        let added = !members_now.iter().any(|m| m == target);
        if added && members_now.len() >= MAX_CONVERSATION_MEMBERS {
            err(conn, "failed", &format!("A group can hold {MAX_CONVERSATION_MEMBERS} people"));
            return Ok(());
        }
        if added {
            add_member(db, conversation_id, target, &crate::time::iso_now())?;
        }
        let everyone = member_ids(db, conversation_id)?;
        crate::send::announce_conversation(state, db, conversation_id, &everyone);
        // Everybody in it sees who added whom, the new member too. Not for a repeat add.
        if added {
            let by = members::user_by_server_id(db, me)?.map_or("Somebody".to_string(), |u| u.nickname);
            let text = format!("[@{by}](mention:{me}) added [@{}](mention:{target})", user.nickname);
            post_system_message(state, db, conversation_id, &everyone, &text);
        }
        Ok(())
    });
}

/// `postConversationSystemMessage`: logged and dropped on failure, as in TS.
fn post_system_message(state: &State, db: &Connection, conversation_id: &str, member_ids: &[String], text: &str) {
    let (message_id, created_at) = (members::random_uuid(), crate::time::iso_now());
    let posted = db.execute(
        "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, attachments, reactions, reply_to_message_id, thread_id, cards, text_fallback, sender_display_name, sender_avatar_file_id, mls_seq, mls_sender_server_id, poll, created_at) VALUES (?, ?, 'system', ?, NULL, NULL, NULL, NULL, NULL, NULL, 0, NULL, NULL, NULL, NULL, NULL, ?)",
        [conversation_id, &message_id, text, &created_at],
    );
    let recipients = posted.and_then(|_| crate::send::dm_recipients(state, db, member_ids, None));
    match recipients {
        Ok(to) => {
            let mut msg = serde_json::Map::new();
            for (k, v) in [
                ("conversation_id", json!(conversation_id)), ("sender_server_id", json!("system")), ("text", json!(text)), ("attachments", Value::Null),
                ("reactions", Value::Null), ("created_at", json!(created_at)), ("message_id", json!(message_id)), ("sender_nickname", json!("System")),
            ] {
                msg.insert(k.into(), v);
            }
            for c in to {
                c.emit("chat:new", Value::Object(msg.clone()));
            }
        }
        Err(e) => eprintln!("[systemMessage] Failed to post a conversation system message: {e}"),
    }
}

/// Drops the membership, so nothing arrives afterwards and the history stops being yours.
pub(crate) fn group_leave(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not leave the group", |db| {
        let Some(a) = auth(state, db, conn, p, &[])? else { return Ok(()) };
        let (me, conversation_id) = (a.server_user_id.as_str(), p["conversationId"].as_str().unwrap());
        let Some(k) = kind(db, conversation_id)?.filter(|_| member_ids(db, conversation_id).is_ok_and(|m| m.iter().any(|m| m == me))) else {
            err(conn, "not_found", "No such conversation");
            return Ok(());
        };
        if k != "group" {
            err(conn, "not_a_group", "Hide a direct message instead of leaving it");
            return Ok(());
        }
        db.execute("DELETE FROM conversation_members WHERE conversation_id = ? AND server_user_id = ?", [conversation_id, me])?;
        let remaining = member_ids(db, conversation_id)?;
        if remaining.is_empty()
            && let Err(e) = purge_orphaned(db)
        {
            eprintln!("purging the empty group failed {e}");
        }
        for c in sockets_of(state, me) {
            c.emit("dm:left", json!({ "conversation_id": conversation_id }));
        }
        crate::send::announce_conversation(state, db, conversation_id, &remaining);
        Ok(())
    });
}

/// Both nullable, and both mean back to the drawn one.
pub(crate) fn group_update(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not update the group", |db| {
        let Some(a) = auth(state, db, conn, p, &["send_direct_messages"])? else { return Ok(()) };
        let conversation_id = p["conversationId"].as_str().unwrap();
        let member = member_ids(db, conversation_id)?.contains(&a.server_user_id);
        if kind(db, conversation_id)?.as_deref() != Some("group") || !member {
            err(conn, "not_found", "No such conversation");
            return Ok(());
        }
        if icon_refused(db, conn, p, &a) {
            return Ok(());
        }
        if let Some(name) = p.get("name") {
            set_name(db, conversation_id, name.as_str())?;
        }
        if let Some(icon) = p.get("iconFileId") {
            set_icon(db, conversation_id, icon.as_str().filter(|i| !i.is_empty()))?;
        }
        crate::send::announce_conversation(state, db, conversation_id, &member_ids(db, conversation_id)?);
        Ok(())
    });
}

/// Says whether the server takes new ones, which a client can't otherwise know.
pub(crate) fn list(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not list conversations", |db| {
        let Some(a) = auth(state, db, conn, p, &[])? else { return Ok(()) };
        let allow = members::server_config(db).ok().flatten().is_none_or(|c| c.allow_dms);
        conn.emit("dm:list", json!({ "items": views(db, &a.server_user_id)?, "allow_dms": allow }));
        Ok(())
    });
}

/// "Send me your copy", passed to the other members who are connected; nothing is kept here.
pub(crate) fn history_ask(state: &State, conn: &Conn, p: &Value, ack: Option<u64>) {
    let reply = |ok: bool| {
        if let Some(id) = ack {
            conn.ack(id, json!({ "ok": ok }));
        }
    };
    let Some(db) = &state.db else { return reply(false) };
    if !has_str(p, &["accessToken", "conversationId"]) {
        return reply(false);
    }
    if crate::rate::over(state, conn, "dm:history:ask", &crate::rate::DM_HISTORY_ASK) {
        return reply(false);
    }
    let db = db.lock().unwrap();
    let delivered = (|| -> rusqlite::Result<bool> {
        let Some(a) = crate::send::require_auth(&db, state, conn, p, crate::time::now_ms())? else { return Ok(false) };
        let (asker, conversation_id) = (a.server_user_id.as_str(), p["conversationId"].as_str().unwrap());
        let everyone = member_ids(&db, conversation_id)?;
        if !everyone.iter().any(|m| m == asker) {
            return Ok(false);
        }
        // `own`: the asker's other devices, which share its key and answer without asking anyone.
        let targets: Vec<&str> = if p.get("own") == Some(&Value::Bool(true)) { vec![asker] } else { everyone.iter().map(String::as_str).filter(|m| *m != asker).collect() };
        let mut delivered = false;
        for m in targets {
            for c in sockets_of(state, m).into_iter().filter(|c| c.id != conn.id) {
                c.emit("dm:history:asked", json!({ "conversationId": conversation_id, "from": asker }));
                delivered = true;
            }
        }
        Ok(delivered)
    })();
    reply(delivered.unwrap_or_else(|e| {
        eprintln!("dm:history:ask failed {e}");
        false
    }));
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dm_id_is_the_same_from_either_side() {
        assert_eq!(super::direct_conversation_id("user_b", "user_a"), super::direct_conversation_id("user_a", "user_b"));
        assert_eq!(super::direct_conversation_id("user_b", "user_a"), "dm_77204b9dd823a88136c7d3b512968ee7");
    }
}
