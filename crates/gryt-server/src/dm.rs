use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::auth::tokens::TokenPayload;
use crate::db::members;
use crate::http::State;
use crate::message_requests::{Gate, Shown};
use crate::socket::Conn;

pub fn is_conversation_id(id: &str) -> bool {
    id.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("dm_"))
}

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

pub(crate) fn messages_rule(db: &Connection, gryt_user_id: &str) -> rusqlite::Result<String> {
    let rule: Option<String> = db.query_row("SELECT messages FROM contact_prefs WHERE gryt_user_id = ?", [gryt_user_id], |r| r.get(0)).optional()?;
    Ok(rule.filter(|r| ["everyone", "friends", "nobody"].contains(&r.as_str())).unwrap_or("friends".into()))
}

pub(crate) fn is_friend_of(db: &Connection, recipient: &members::User, sender: &members::User) -> rusqlite::Result<bool> {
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

pub fn may_call(db: &Connection, sender: &str, recipient: &str) -> rusqlite::Result<bool> {
    let (Some(r), Some(s)) = (members::user_by_server_id(db, recipient)?, members::user_by_server_id(db, sender)?) else { return Ok(false) };
    match calls_rule(db, &r.gryt_user_id)?.as_str() {
        _ if !may_message(db, sender, recipient)? => Ok(false),
        "everyone" => Ok(true),
        "nobody" => Ok(false),
        _ => Ok(is_friend_of(db, &r, &s)? || crate::message_requests::accepted(db, &r, &s)?),
    }
}

pub fn may_message(db: &Connection, sender: &str, recipient: &str) -> rusqlite::Result<bool> {
    Ok(crate::message_requests::gate(db, sender, recipient)? == Gate::Open)
}

type Row = [Option<String>; 8];

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?])
}

fn build_view(db: &Connection, server_user_id: &str, conversation_id: &str, [kind, name, icon, theme, changed_by, changed_at, created, last]: Row) -> rusqlite::Result<Option<Value>> {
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
    if members_out.is_empty() {
        return Ok(None);
    }
    let reiso = |s: Option<String>| s.filter(|s| !s.is_empty()).map(|s| crate::time::reiso(&s));
    let mut view = json!({
        "conversation_id": conversation_id,
        "kind": if group { "group" } else { "dm" },
        "name": if group { name } else { None },
        "icon_file_id": if group { icon } else { None },
        "theme": theme.as_deref().and_then(stored_theme),
        "theme_changed_by": changed_by,
        "theme_changed_at": reiso(changed_at),
        "created_at": reiso(created).unwrap_or_else(|| crate::time::iso(0)),
        "last_message_at": reiso(last),
        "members": members_out.clone(),
        "other": members_out[0],
    });
    if !group && let Some(peer) = members_out[0]["server_user_id"].as_str() {
        match crate::message_requests::gate(db, server_user_id, peer)? {
            Gate::Request | Gate::TooMany => view["request"] = "first".into(),
            Gate::Waiting => view["request"] = "waiting".into(),
            Gate::Open | Gate::Refused => {}
        }
    }
    Ok(Some(view))
}

const COLUMNS: &str = "c.kind, c.name, c.icon_file_id, c.theme, c.theme_changed_by, c.theme_changed_at, c.created_at, c.last_message_at";
const LISTED: &str = "(c.kind != 'dm' OR c.last_message_at IS NOT NULL OR c.created_by_server_user_id = ?)";

pub fn view_in_list(db: &Connection, server_user_id: &str, conversation_id: &str) -> rusqlite::Result<Option<Value>> {
    let sql = format!("SELECT {COLUMNS} FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id WHERE m.server_user_id = ? AND c.conversation_id = ? AND {LISTED}");
    let Some(r) = db.query_row(&sql, [server_user_id, conversation_id, server_user_id], row).optional()? else { return Ok(None) };
    if crate::message_requests::shown(db, conversation_id, server_user_id)? != Shown::All {
        return Ok(None);
    }
    build_view(db, server_user_id, conversation_id, r)
}

pub(crate) fn view_for(db: &Connection, server_user_id: &str, conversation_id: &str) -> rusqlite::Result<Option<Value>> {
    let sql = format!("SELECT {COLUMNS} FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id WHERE m.server_user_id = ? AND c.conversation_id = ?");
    let Some(r) = db.query_row(&sql, [server_user_id, conversation_id], row).optional()? else { return Ok(None) };
    build_view(db, server_user_id, conversation_id, r)
}

fn views(db: &Connection, server_user_id: &str) -> rusqlite::Result<Vec<Value>> {
    let sql = format!(
        "SELECT c.conversation_id, {COLUMNS} FROM conversations c JOIN conversation_members m ON m.conversation_id = c.conversation_id
         WHERE m.server_user_id = ? AND {LISTED} ORDER BY COALESCE(c.last_message_at, c.created_at) DESC"
    );
    let rows: Vec<(String, Row)> = db
        .prepare(&sql)?
        .query_map([server_user_id, server_user_id], |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?])))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, r) in rows {
        if crate::message_requests::shown(db, &id, server_user_id)? != Shown::All {
            continue;
        }
        out.extend(build_view(db, server_user_id, &id, r)?);
    }
    Ok(out)
}

pub fn touch(db: &Connection, conversation_id: &str, at: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE conversations SET last_message_at = ? WHERE conversation_id = ?", [at, conversation_id]).map(drop)
}

pub fn is_empty(db: &Connection, conversation_id: &str) -> rusqlite::Result<bool> {
    let last: Option<Option<String>> = db.query_row("SELECT last_message_at FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get(0)).optional()?;
    Ok(last.flatten().is_none_or(|l| l.is_empty()))
}

const MAX_CONVERSATION_MEMBERS: usize = 10;
const MESSAGES_REFUSED: &str = "They're not taking messages from you on this server.";

pub(crate) fn err(conn: &Conn, code: &str, message: &str) {
    conn.emit("dm:error", json!({ "error": code, "message": message }));
}

fn has_str(p: &Value, keys: &[&str]) -> bool {
    keys.iter().all(|k| p.get(*k).is_some_and(Value::is_string))
}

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

fn set_name(db: &Connection, conversation_id: &str, name: Option<&str>) -> rusqlite::Result<()> {
    let name = name.map(|n| crate::js::slice(crate::js::trim(n), 80)).filter(|n| !n.is_empty());
    db.execute("UPDATE conversations SET name = ? WHERE conversation_id = ? AND kind = 'group'", rusqlite::params![name, conversation_id]).map(drop)
}

fn set_icon(db: &Connection, conversation_id: &str, file_id: Option<&str>) -> rusqlite::Result<()> {
    db.execute("UPDATE conversations SET icon_file_id = ? WHERE conversation_id = ? AND kind = 'group'", rusqlite::params![file_id, conversation_id]).map(drop)
}

// gryt-core's dm_theme::MAX_BYTES, in UTF-16 units like the TS server's JSON.stringify(..).length.
const MAX_THEME_LEN: usize = 1024;
// gryt-core's dm_theme::KEYS: a stored theme carries nothing past its colours, pattern and picture.
const THEME_KEYS: [&str; 7] = ["id", "sent", "received", "background", "pattern", "image", "modes"];
// The card's ranges, as in member_card.
const PATTERN_INTS: [(&str, i64, i64); 5] = [("scale", 50, 300), ("rotate", 0, 359), ("opacity", 3, 40), ("stroke", 40, 300), ("seed", 0, 65535)];
const PATTERN_FADES: [&str; 6] = ["none", "top", "bottom", "left", "right", "radial"];

fn theme_id(v: &Value, max: usize) -> Option<&str> {
    v.as_str().filter(|id| (1..=max).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
}

// The card's emoji rule, plus one code point past ASCII: a server's custom emoji means nothing in a DM.
fn theme_emoji(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| (1..=96).contains(&s.chars().count()) && s.chars().all(|c| (c as u32) > 0x1f && ((c as u32) < 0x7f || (c as u32) > 0x9f)) && s.chars().any(|c| (c as u32) > 0x7f))
}

// Every field that's there has to be valid; the client drops a pattern id it can't draw.
fn theme_pattern(v: &Value) -> Option<Value> {
    let mut out = serde_json::Map::new();
    out.insert("id".into(), json!(theme_id(v.as_object()?.get("id")?, 32)?));
    for (k, x) in v.as_object()? {
        let value = match k.as_str() {
            "id" => continue,
            "fade" => json!(x.as_str().filter(|f| PATTERN_FADES.contains(f))?),
            "ink" => json!(theme_colour(x)?),
            "icon" => json!(theme_id(x, 48)?),
            "emoji" => json!(theme_emoji(x)?),
            _ => {
                let &(_, min, max) = PATTERN_INTS.iter().find(|(name, ..)| name == k)?;
                let n = x.as_f64().filter(|n| n.fract() == 0.0 && *n >= min as f64 && *n <= max as f64)?;
                json!(n as i64)
            }
        };
        out.insert(k.clone(), value);
    }
    Some(Value::Object(out))
}

fn theme_colour(v: &Value) -> Option<String> {
    v.as_str().filter(|s| s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_ascii_lowercase)
}

fn theme_fill(v: &Value) -> Option<Value> {
    match v.get("kind")?.as_str()? {
        "solid" => Some(json!({ "kind": "solid", "color": theme_colour(&v["color"])? })),
        "gradient" => Some(json!({ "kind": "gradient", "from": theme_colour(&v["from"])?, "to": theme_colour(&v["to"])? })),
        _ => None,
    }
}

// Shape only, as the TS server's utils/dmTheme: clients check contrast with gryt-core's dm_theme.
pub(crate) fn read_theme(v: &Value) -> Option<Value> {
    if serde_json::to_string(v).ok()?.encode_utf16().count() > MAX_THEME_LEN || v.as_object()?.keys().any(|k| !THEME_KEYS.contains(&k.as_str())) {
        return None;
    }
    let id = theme_id(&v["id"], 32)?;
    let background = if v["background"]["kind"] == "none" { json!({ "kind": "none" }) } else { theme_fill(&v["background"])? };
    let mut theme = json!({ "id": id, "sent": theme_fill(&v["sent"])?, "received": theme_colour(&v["received"])?, "background": background });
    if let Some(p) = v.get("pattern") {
        theme["pattern"] = theme_pattern(p)?;
    }
    if let Some(image) = v.get("image") {
        let file = |v: &Value| v.as_str().filter(|f| crate::card::is_file_id(f)).map(String::from);
        let o = image.as_object().filter(|o| o.keys().all(|k| k == "file" || k == "dark"))?;
        theme["image"] = json!({ "file": file(o.get("file")?)? });
        if let Some(dark) = o.get("dark") {
            theme["image"]["dark"] = json!(file(dark)?);
        }
    }
    if let Some(modes) = v.get("modes") {
        theme["modes"] = json!(gryt_core::dm_theme::modes(modes)?);
    }
    Some(theme)
}

// The pictures a stored theme shows, one or one per mode.
fn theme_files(raw: &str) -> Vec<String> {
    let image = stored_theme(raw).map(|t| t["image"].clone()).unwrap_or_default();
    ["file", "dark"].iter().filter_map(|k| image[k].as_str().map(String::from)).collect()
}

fn stored_theme(raw: &str) -> Option<Value> {
    read_theme(&serde_json::from_str(raw).ok()?)
}

// The system line for a change, or None when the theme is the one already stored.
fn theme_line(stored: Option<&str>, next: Option<&str>) -> Option<String> {
    let before = stored.and_then(stored_theme).map(|t| t.to_string());
    if before.as_deref() == next {
        return None;
    }
    let Some(next) = next else { return Some("removed the theme".into()) };
    // Only names Gryt ships, so nobody can put their own words in a system line.
    let name = serde_json::from_str::<Value>(next).ok().and_then(|t| gryt_core::dm_theme::preset(t["id"].as_str()?)).map(|p| format!(" to {}", p.name));
    Some(format!("changed the theme{}", name.unwrap_or_default()))
}

fn set_theme(db: &Connection, conversation_id: &str, theme: Option<&str>, changed_by: &str) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE conversations SET theme = ?, theme_changed_by = ?, theme_changed_at = ? WHERE conversation_id = ?",
        rusqlite::params![theme, changed_by, crate::time::iso_now(), conversation_id],
    )
    .map(drop)
}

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

pub(crate) fn drop_mls_group(db: &Connection, conversation_id: &str) -> rusqlite::Result<()> {
    let group: Option<String> = db.query_row("SELECT group_id FROM mls_groups WHERE conversation_id = ?", [conversation_id], |r| r.get(0)).optional()?;
    if let Some(g) = group {
        for table in ["mls_log", "mls_welcomes", "mls_groups"] {
            db.execute(&format!("DELETE FROM {table} WHERE group_id = ?"), [&g])?;
        }
    }
    Ok(())
}

pub(crate) fn purge_orphaned(state: &State, db: &Connection) -> rusqlite::Result<()> {
    let ids: Vec<String> = db
        .prepare(
            "SELECT c.conversation_id FROM conversations c WHERE NOT EXISTS (
               SELECT 1 FROM conversation_members m JOIN users u ON u.server_user_id = m.server_user_id WHERE m.conversation_id = c.conversation_id AND u.is_active = 1)",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in ids {
        drop_mls_group(db, &id)?;
        crate::message_cache::forget(state, &id);
        for table in ["messages", "conversation_members", "conversations"] {
            db.execute(&format!("DELETE FROM {table} WHERE conversation_id = ?"), [&id])?;
        }
    }
    Ok(())
}

pub(crate) fn run(state: &State, conn: &Conn, failed: &str, f: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let Some(db) = &state.db else { return err(conn, "failed", failed) };
    if let Err(e) = f(&db.lock().unwrap()) {
        eprintln!("{failed}: {e}");
        err(conn, "failed", failed);
    }
}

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
        if either_has_blocked(db, &a.gryt_user_id, &user.gryt_user_id)? {
            err(conn, "unknown_member", "That person is not a member of this server");
            return Ok(());
        }
        let id = direct_conversation_id(me, target);
        if kind(db, &id)?.is_none() {
            let gate = crate::message_requests::gate(db, me, target)?;
            if let Some(refusal) = gate.refusal(crate::message_requests::takes_requests(state, conn)) {
                conn.emit("dm:error", refusal);
                return Ok(());
            }
            let now = crate::time::iso_now();
            db.execute("INSERT INTO conversations (conversation_id, kind, created_by_server_user_id, created_at) VALUES (?, 'dm', ?, ?) ON CONFLICT(conversation_id) DO NOTHING", [&id, me, &now])?;
            add_member(db, &id, me, &now)?;
            add_member(db, &id, target, &now)?;
        }
        let audience = if is_empty(db, &id)? || crate::message_requests::shown(db, &id, target)? != Shown::All { vec![me] } else { vec![me, target] };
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

pub(crate) fn group_add(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId", "targetServerUserId"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    run(state, conn, "Could not add them", |db| {
        let Some(a) = auth(state, db, conn, p, &["send_direct_messages", "create_groups"])? else { return Ok(()) };
        if dms_off(db, conn) {
            return Ok(());
        }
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
        if added {
            let by = members::user_by_server_id(db, me)?.map_or("Somebody".to_string(), |u| u.nickname);
            let text = format!("[@{}](mention:{me}) added [@{}](mention:{target})", crate::system_messages::label(&by), crate::system_messages::label(&user.nickname));
            post_system_message(state, db, conversation_id, &everyone, &text);
        }
        Ok(())
    });
}

fn post_system_message(state: &State, db: &Connection, conversation_id: &str, member_ids: &[String], text: &str) {
    let sent = crate::system_messages::insert(state, db, conversation_id, text).and_then(|msg| Ok((msg, crate::send::dm_recipients(state, db, conversation_id, member_ids, None)?)));
    match sent {
        Ok((msg, to)) => {
            for c in to {
                c.emit("chat:new", msg.clone());
            }
        }
        Err(e) => eprintln!("[systemMessage] Failed to post a conversation system message: {e}"),
    }
}

pub(crate) fn group_leave(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId"]) {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    let left_call = std::cell::Cell::new(false);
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
            && let Err(e) = purge_orphaned(state, db)
        {
            eprintln!("purging the empty group failed {e}");
        }
        for c in sockets_of(state, me) {
            c.emit("dm:left", json!({ "conversation_id": conversation_id }));
        }
        crate::send::announce_conversation(state, db, conversation_id, &remaining);
        left_call.set(crate::voice::leave_call(state, me, conversation_id));
        Ok(())
    });
    if left_call.get() {
        crate::members::announce(state);
    }
}

pub(crate) fn group_update(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId"]) || p.get("name").is_some_and(|n| !n.is_string() && !n.is_null()) {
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

pub(crate) fn theme_set(state: &State, conn: &Conn, p: &Value) {
    if !has_str(p, &["accessToken", "conversationId"]) || p.get("theme").is_none() {
        return err(conn, "invalid_payload", "Invalid payload");
    }
    let theme = match &p["theme"] {
        Value::Null => None,
        t => match read_theme(t) {
            Some(t) => Some(t.to_string()),
            None => return err(conn, "invalid_theme", "That theme can't be used"),
        },
    };
    run(state, conn, "Could not change the theme", |db| {
        let Some(a) = auth(state, db, conn, p, &["send_direct_messages"])? else { return Ok(()) };
        let (me, conversation_id) = (a.server_user_id.as_str(), p["conversationId"].as_str().unwrap());
        let members = member_ids(db, conversation_id)?;
        let Some(k) = kind(db, conversation_id)?.filter(|_| members.iter().any(|m| m == me)) else {
            err(conn, "not_found", "No such conversation");
            return Ok(());
        };
        if let Some(peer) = members.iter().find(|m| *m != me).filter(|_| k == "dm")
            && !may_message(db, me, peer)?
        {
            err(conn, "contact_refused", MESSAGES_REFUSED);
            return Ok(());
        }
        let before: Option<String> = db.query_row("SELECT theme FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get(0))?;
        let before_files = before.as_deref().map(theme_files).unwrap_or_default();
        for file in theme.as_deref().map(theme_files).unwrap_or_default() {
            let kept = before_files.contains(&file);
            let mine: bool = db.query_row("SELECT EXISTS (SELECT 1 FROM files WHERE file_id = ? AND uploaded_by_server_user_id = ?)", [file.as_str(), me], |r| r.get(0))?;
            if !kept && !mine {
                err(conn, "invalid_theme", "That theme can't be used");
                return Ok(());
            }
        }
        set_theme(db, conversation_id, theme.as_deref(), me)?;
        crate::send::announce_conversation(state, db, conversation_id, &members);
        if let Some(what) = theme_line(before.as_deref(), theme.as_deref()) {
            let by = crate::db::members::user_by_server_id(db, me)?.map_or("Somebody".to_string(), |u| u.nickname);
            post_system_message(state, db, conversation_id, &members, &format!("[@{}](mention:{me}) {what}", crate::system_messages::label(&by)));
        }
        Ok(())
    });
}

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
        let targets: Vec<&str> = if p.get("own") == Some(&Value::Bool(true)) { vec![asker] } else { everyone.iter().map(String::as_str).filter(|m| *m != asker).collect() };
        let mut delivered = false;
        for m in targets {
            for c in crate::message_requests::audience(state, &db, conversation_id, sockets_of(state, m))?.into_iter().filter(|c| c.id != conn.id) {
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

    #[test]
    fn every_dm_id_shape_is_recognised() {
        assert!(super::is_conversation_id(&super::direct_conversation_id("a", "b")));
        assert!(super::is_conversation_id("dm_g0123"));
        assert!(super::is_conversation_id("DM_abc"));
        assert!(!super::is_conversation_id("chan_dm_x"));
        assert!(!super::is_conversation_id("dm"));
        assert!(!super::is_conversation_id("general"));
    }

    #[test]
    fn a_theme_is_checked_and_normalised_as_the_ts_server_does() {
        let corpus: Vec<serde_json::Value> = serde_json::from_str(include_str!("dm_theme_corpus.json")).unwrap();
        for case in corpus {
            assert_eq!(super::read_theme(&case["input"]).unwrap_or_default(), case["output"], "{}", case["input"]);
        }
    }

    #[test]
    fn only_a_real_change_gets_a_line() {
        let mono = r##"{"id":"mono","sent":{"kind":"solid","color":"#262626"},"received":"#e5e5e5","background":{"kind":"none"}}"##;
        assert_eq!(super::theme_line(None, Some(mono)), Some("changed the theme to Mono".into()));
        assert_eq!(super::theme_line(Some(mono), Some(mono)), None);
        assert_eq!(super::theme_line(Some(mono), None), Some("removed the theme".into()));
        assert_eq!(super::theme_line(None, None), None);
        assert_eq!(super::theme_line(Some("{not json"), None), None);
        let own = mono.replace("\"mono\"", "\"custom\"");
        assert_eq!(super::theme_line(Some(mono), Some(&own)), Some("changed the theme".into()));
    }

    #[test]
    fn a_stored_theme_rides_in_both_members_views() {
        let dir = std::env::temp_dir().join(format!("gryt-dm-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        db.execute_batch(
            "INSERT INTO conversations (conversation_id, kind, created_at) VALUES ('dm_x', 'dm', '2026-01-01T00:00:00.000Z');
             INSERT INTO conversation_members (conversation_id, server_user_id, created_at) VALUES ('dm_x', 'u1', ''), ('dm_x', 'u2', '');",
        )
        .unwrap();
        assert_eq!(super::view_for(&db, "u2", "dm_x").unwrap().unwrap()["theme"], serde_json::Value::Null);
        let theme = super::read_theme(&serde_json::json!({ "id": "mono", "sent": { "kind": "solid", "color": "#262626" }, "received": "#E5E5E5", "background": { "kind": "none" } })).unwrap();
        super::set_theme(&db, "dm_x", Some(&theme.to_string()), "u1").unwrap();
        for me in ["u1", "u2"] {
            let view = super::view_for(&db, me, "dm_x").unwrap().unwrap();
            assert_eq!((&view["theme"], &view["theme_changed_by"]), (&theme, &serde_json::json!("u1")));
            assert!(view["theme_changed_at"].as_str().is_some_and(|t| t.ends_with('Z')));
        }
        super::set_theme(&db, "dm_x", Some("{not json"), "u2").unwrap();
        assert_eq!(super::view_for(&db, "u1", "dm_x").unwrap().unwrap()["theme"], serde_json::Value::Null);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_theme_picture_is_kept_and_only_members_may_fetch_it() {
        use crate::files::{read_verdict, Verdict};
        let file = "0f8fad5b-d9cb-469f-a165-70867728950e";
        let dir = std::env::temp_dir().join(format!("gryt-dm-theme-picture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        db.execute_batch(&format!(
            "INSERT INTO conversations (conversation_id, kind, created_at) VALUES ('dm_x', 'dm', '2026-01-01T00:00:00.000Z');
             INSERT INTO conversation_members (conversation_id, server_user_id, created_at) VALUES ('dm_x', 'u1', ''), ('dm_x', 'u2', '');
             INSERT INTO files (file_id, s3_key, original_name, uploaded_by_server_user_id, created_at) VALUES ('{file}', 'k1', 'us.jpg', 'u1', 'x');"
        ))
        .unwrap();
        let base = serde_json::json!({ "id": "picture", "sent": { "kind": "solid", "color": "#262626" }, "received": "#333333", "background": { "kind": "none" } });
        let with = |image: serde_json::Value| super::read_theme(&serde_json::json!({ "image": image }).as_object().unwrap().iter().chain(base.as_object().unwrap()).map(|(k, v)| (k.clone(), v.clone())).collect());
        assert_eq!(with(serde_json::json!({ "file": "nope" })), None);
        assert_eq!(with(serde_json::json!({ "file": file, "x": 1 })), None);
        assert_eq!(with(serde_json::json!({ "file": file, "dark": "nope" })), None);
        let night = "1f8fad5b-d9cb-469f-a165-70867728950e";
        db.execute("INSERT INTO files (file_id, s3_key, original_name, uploaded_by_server_user_id, created_at) VALUES (?, 'k2', 'us.jpg', 'u1', 'x')", [night]).unwrap();
        let both = with(serde_json::json!({ "file": file, "dark": night })).unwrap().to_string();
        assert_eq!(super::theme_files(&both), [file, night]);
        super::set_theme(&db, "dm_x", Some(&both), "u1").unwrap();
        assert_eq!((read_verdict(&db, night, Some("u2"), None), read_verdict(&db, night, Some("u3"), None)), (Verdict::Allowed, Verdict::Denied));
        assert!(crate::db::messages::referenced_by_messages(&db).unwrap().contains(night));
        super::set_theme(&db, "dm_x", None, "u1").unwrap();
        let theme = with(serde_json::json!({ "file": file })).unwrap();
        assert_eq!(read_verdict(&db, file, Some("u2"), None), Verdict::Denied);
        super::set_theme(&db, "dm_x", Some(&theme.to_string()), "u1").unwrap();
        assert_eq!((read_verdict(&db, file, Some("u2"), None), read_verdict(&db, file, Some("u3"), None)), (Verdict::Allowed, Verdict::Denied));
        assert!(crate::db::messages::referenced_by_messages(&db).unwrap().contains(file));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
