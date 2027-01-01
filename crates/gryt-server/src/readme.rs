use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};

use crate::db::messages as msgs;
use crate::http::State;
use crate::permissions::{Permission, Standing};
use crate::reports::auth_with;
use crate::socket::Conn;

const TEXT_MAX: usize = 40_000;
const TITLE_MAX: usize = 80;
const PAGES_MAX: i64 = 100;
const ATTACHMENTS_MAX: usize = 50;
// `cover` is the front page's banner, `pic` a page's.
const SWITCHES: [&str; 6] = ["front", "cover", "pic", "toc", "next", "by"];

// What somebody who hasn't agreed to the rules can't do yet.
pub(crate) const HELD_BACK: &[Permission] = &[
    "send_messages", "send_direct_messages", "create_groups", "attach_files", "add_reactions", "mention_everyone", "join_voice", "speak",
    "share_video", "share_screen", "open_private_browser", "open_public_browser", "join_browser", "use_browser", "navigate_browser", "manage_browser_tabs",
    "edit_browser_favorites", "clear_browser_data", "start_calls",
];

// A database of its own. A table in gryt.db would lock out the TypeScript server, which has to open the same file.
pub(crate) fn attach(db: &Connection, data_dir: &std::path::Path) -> rusqlite::Result<()> {
    db.execute("ATTACH DATABASE ? AS readme", [data_dir.join("readme.db").to_string_lossy()])?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS readme.books (channel_id TEXT PRIMARY KEY, shown INTEGER NOT NULL DEFAULT 1, defaults TEXT NOT NULL DEFAULT '{}', banner TEXT);
         CREATE TABLE IF NOT EXISTS readme.pages (page_id TEXT PRIMARY KEY, channel_id TEXT NOT NULL, position INTEGER NOT NULL, title TEXT NOT NULL,
           kind TEXT NOT NULL DEFAULT 'page', nested INTEGER NOT NULL DEFAULT 0, own TEXT NOT NULL DEFAULT '{}', banner TEXT, gate_since TEXT,
           changed_by TEXT, changed_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS readme.agreed (server_user_id TEXT NOT NULL, page_id TEXT NOT NULL, agreed_at TEXT NOT NULL, PRIMARY KEY (server_user_id, page_id));",
    )?;
    crate::readme_draft::attach(db)
}

// Tests open gryt.db's tables alone, and have no pages.
fn no_table(e: &rusqlite::Error) -> bool {
    e.to_string().contains("no such table: readme.")
}

fn or_none<T: Default>(r: rusqlite::Result<T>) -> rusqlite::Result<T> {
    match r {
        Err(e) if no_table(&e) => Ok(T::default()),
        r => r,
    }
}

pub(crate) fn is_book(db: &Connection, channel_id: &str) -> rusqlite::Result<bool> {
    or_none(db.query_row("SELECT count(*) > 0 FROM readme.books WHERE channel_id = ? AND shown = 1", [channel_id], |r| r.get(0)))
}

// A page's text is a message, but only the page's own events change it.
pub(crate) fn is_page(db: &Connection, channel_id: &str, message_id: &str) -> rusqlite::Result<bool> {
    or_none(db.query_row(
        "SELECT count(*) > 0 FROM readme.pages p JOIN readme.books b ON b.channel_id = p.channel_id AND b.shown = 1 WHERE p.channel_id = ? AND p.page_id = ?",
        [channel_id, message_id],
        |r| r.get(0),
    ))
}

// For a query over `messages` that takes everything somebody wrote: the pages belong to the server.
pub(crate) fn and_not_a_page(db: &Connection) -> rusqlite::Result<&'static str> {
    let any: bool = or_none(db.query_row("SELECT count(*) > 0 FROM readme.pages", [], |r| r.get(0)))?;
    Ok(if any { " AND message_id NOT IN (SELECT page_id FROM readme.pages)" } else { "" })
}

// Turning it off keeps the pages, so turning it back on brings them back.
pub(crate) fn set_book(db: &Connection, channel_id: &str, on: bool) -> rusqlite::Result<()> {
    if on {
        db.execute("INSERT INTO readme.books (channel_id) VALUES (?) ON CONFLICT(channel_id) DO UPDATE SET shown = 1", [channel_id])?;
    } else {
        db.execute("UPDATE readme.books SET shown = 0 WHERE channel_id = ?", [channel_id])?;
    }
    Ok(())
}

pub(crate) fn forget(db: &Connection, channel_id: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM readme.agreed WHERE page_id IN (SELECT page_id FROM readme.pages WHERE channel_id = ?)", [channel_id])?;
    db.execute("DELETE FROM readme.pages WHERE channel_id = ?", [channel_id])?;
    db.execute("DELETE FROM readme.books WHERE channel_id = ?", [channel_id]).map(drop)
}

// The channels a banner file is used in, so whoever can read one can see it and the sweep leaves it.
pub(crate) fn banner_channels(db: &Connection, file_id: Option<&str>) -> rusqlite::Result<Vec<(String, String)>> {
    or_none((|| {
        let mut stmt = db.prepare("SELECT channel_id, banner FROM readme.books WHERE banner IS NOT NULL UNION SELECT channel_id, banner FROM readme.pages WHERE banner IS NOT NULL")?;
        let rows: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(c, b)| Some((c, serde_json::from_str::<Value>(&b).ok()?["file"].as_str()?.to_string())))
            .filter(|(_, f)| file_id.is_none_or(|want| f == want))
            .collect())
    })())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gate {
    pub channel_id: String,
    pub page_id: String,
}

// Only people who joined after the switch was turned on. Whoever can change channels wrote the rules.
pub(crate) fn gate(db: &Connection, sid: &str, st: &Standing) -> rusqlite::Result<Option<Gate>> {
    if st.is_owner || st.has("manage_channels") || st.role_id == crate::permissions::BOT_ROLE_ID {
        return Ok(None);
    }
    let found: Vec<Gate> = or_none((|| {
        let mut stmt = db.prepare(
            "SELECT p.channel_id, p.page_id FROM readme.pages p
             JOIN readme.books b ON b.channel_id = p.channel_id AND b.shown = 1
             JOIN main.messages m ON m.conversation_id = p.channel_id AND m.message_id = p.page_id
             JOIN main.users u ON u.server_user_id = ?1 AND u.created_at >= p.gate_since
             WHERE NOT EXISTS (SELECT 1 FROM readme.agreed a WHERE a.server_user_id = ?1 AND a.page_id = p.page_id)
             ORDER BY p.position",
        )?;
        stmt.query_map([sid], |r| Ok(Gate { channel_id: r.get(0)?, page_id: r.get(1)? }))?.collect()
    })())?;
    if found.is_empty() {
        return Ok(None);
    }
    // Rules somebody can't open can't hold them back.
    let rules = crate::permissions::Rules::read(db)?;
    Ok(found.into_iter().find(|g| rules.allows(&g.channel_id, st, "read_messages")))
}

pub(crate) fn refusal(db: &Connection, st: &Standing) -> Option<Value> {
    let g = st.gate.as_ref()?;
    let name = crate::db::channels::list_channels(db).ok()?.into_iter().find(|c| c.channel_id == g.channel_id)?.name;
    Some(json!({ "error": "agree_first", "message": format!("Agree to the rules in #{name} first. In an older app, add a reaction to them."), "channelId": g.channel_id, "pageId": g.page_id }))
}

// Whether that changed anything: it does once, and only for a page that asks for it.
pub(crate) fn agree(db: &Connection, sid: &str, page_id: &str) -> rusqlite::Result<bool> {
    db.execute(
        "INSERT OR IGNORE INTO readme.agreed (server_user_id, page_id, agreed_at) SELECT ?, page_id, ? FROM readme.pages WHERE page_id = ? AND gate_since IS NOT NULL",
        params![sid, crate::time::iso_now(), page_id],
    )
    .map(|n| n > 0)
}

fn parsed(s: Option<String>) -> Value {
    s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

// An uploaded banner goes out with what a reader needs before it loads: its kind, shape and colours.
fn banner_out(db: &Connection, s: Option<String>) -> Value {
    let mut v = parsed(s);
    let Some(file) = v["file"].as_str().map(String::from) else { return v };
    let row = db.query_row("SELECT mime, width, height, palette FROM main.files WHERE file_id = ?", [&file], |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<String>>(3)?))
    });
    if let (Ok((mime, width, height, palette)), Some(out)) = (row, v.as_object_mut()) {
        out.insert("mime".into(), json!(mime));
        out.insert("width".into(), json!(width));
        out.insert("height".into(), json!(height));
        out.insert("palette".into(), parsed(palette));
    }
    v
}

// What the channel list needs, sent with the channel. The text comes with `readme:get`.
pub(crate) fn describe(db: &Connection, channel_id: &str) -> rusqlite::Result<Option<Value>> {
    if !is_book(db, channel_id)? {
        return Ok(None);
    }
    let (defaults, banner): (String, Option<String>) = db.query_row("SELECT defaults, banner FROM readme.books WHERE channel_id = ?", [channel_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut stmt = db.prepare(
        "SELECT p.page_id, p.title, p.kind, p.nested, p.own, p.banner, p.gate_since IS NOT NULL, p.changed_by, p.changed_at,
           EXISTS (SELECT 1 FROM readme.drafts d WHERE d.page_id = p.page_id) FROM readme.pages p
         JOIN main.messages m ON m.conversation_id = p.channel_id AND m.message_id = p.page_id WHERE p.channel_id = ? ORDER BY p.position",
    )?;
    let pages: Vec<Value> = stmt
        .query_map([channel_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?, "kind": r.get::<_, String>(2)?, "nested": r.get::<_, bool>(3)?,
                "own": parsed(r.get(4)?), "banner": banner_out(db, r.get(5)?), "gate": r.get::<_, bool>(6)?, "changedBy": r.get::<_, Option<String>>(7)?, "changedAt": r.get::<_, String>(8)?, "draft": r.get::<_, bool>(9)?,
            }))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(json!({ "defaults": parsed(Some(defaults)), "banner": banner_out(db, banner), "pages": pages })))
}

#[track_caller]
fn fail(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

fn run(state: &State, conn: &Conn, f: impl FnOnce(&Connection) -> rusqlite::Result<bool>) {
    let Some(db) = &state.db else { return };
    let done = f(&db.lock().unwrap());
    match done {
        Ok(true) => crate::channels_admin::broadcast_details(state),
        Ok(false) => {}
        Err(e) => {
            eprintln!("readme failed {e}");
            fail(conn, "readme_failed", "Couldn't save that. Try again.");
        }
    }
}

fn channel_of(p: &Value) -> String {
    p["channelId"].as_str().map(crate::js::trim).unwrap_or("").to_string()
}

pub(crate) fn get(state: &State, conn: &Conn, p: &Value) {
    let channel_id = channel_of(p);
    run(state, conn, |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, None)? else { return Ok(false) };
        let sid = auth.server_user_id.as_str();
        if let Err(refusal) = crate::chat::conversation_access(db, &channel_id, sid)? {
            conn.emit("server:error", refusal);
            return Ok(false);
        }
        let ids: Vec<String> = describe(db, &channel_id)?.and_then(|d| Some(d["pages"].as_array()?.iter().filter_map(|p| p["id"].as_str().map(String::from)).collect())).unwrap_or_default();
        let mut found = Vec::new();
        for id in &ids {
            found.extend(msgs::message_by_id(db, &channel_id, id)?);
        }
        let now = crate::time::now_ms();
        let found = crate::chat::enrich_senders(db, found)?.into_iter().map(|m| crate::chat::poll_for_viewer(m, Some(sid), now)).collect();
        let messages: Vec<Value> = crate::chat::enrich_attachments(state, db, found)?.into_iter().map(Value::Object).collect();
        conn.emit("readme:pages", json!({ "channelId": channel_id, "messages": messages }));
        Ok(false)
    });
}

fn files_of(message: &msgs::Message) -> Vec<String> {
    message.get("attachments").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

fn readable(state: &State, db: &Connection, file: &str, sid: &str, gryt: &str) -> rusqlite::Result<bool> {
    let allowed = crate::files::read_verdict(db, file, Some(sid), Some(gryt)) == crate::files::Verdict::Allowed || crate::readme_draft::shares(state, file, sid);
    Ok(msgs::file_row(db, file)?.is_some() && allowed)
}

// `poll` left out keeps the poll, null removes it, an object replaces it. A shared draft wins over `text`.
pub(crate) fn save(state: &State, conn: &Conn, p: &Value) {
    let channel_id = channel_of(p);
    let draft = p["id"].as_str().and_then(|id| crate::readme_draft::current(state, id));
    let title = draft.as_ref().map_or(p["title"].as_str().unwrap_or(""), |d| d.1.as_str());
    let title = crate::js::trim(title).to_string();
    let text = draft.as_ref().map_or(p["text"].as_str().unwrap_or(""), |d| d.0.as_str());
    let text = crate::js::trim(text);
    if title.is_empty() || crate::js::len(&title) > TITLE_MAX {
        return fail(conn, "page_title", &format!("Give the page a title of up to {TITLE_MAX} characters."));
    }
    if crate::js::len(text) > TEXT_MAX {
        return fail(conn, "page_too_long", "That page is too long. Split it in two.");
    }
    let files: Vec<String> = p["attachments"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    if files.len() > ATTACHMENTS_MAX {
        return fail(conn, "too_many_attachments", &format!("A page can hold up to {ATTACHMENTS_MAX} files."));
    }
    let now = crate::time::now_ms();
    let poll = match p.get("poll") {
        Some(v) if !v.is_null() => match crate::polls::parse(v, now) {
            Ok(poll) => Some(Some(poll)),
            Err(code) => return fail(conn, code, &crate::polls::refusal(code)),
        },
        Some(_) => Some(None),
        None => None,
    };
    let kind = if p["kind"] == "rules" { "rules" } else { "page" };
    run(state, conn, |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, Some("manage_channels"))? else { return Ok(false) };
        let (sid, gryt) = (auth.server_user_id.as_str(), auth.gryt_user_id.as_str());
        if !is_book(db, &channel_id)? {
            fail(conn, "channel_not_found", "That channel doesn't exist.");
            return Ok(false);
        }
        let at = crate::time::iso(now);
        let old = match p["id"].as_str() {
            Some(id) => {
                let known: bool = db.query_row("SELECT count(*) > 0 FROM readme.pages WHERE page_id = ? AND channel_id = ?", [id, &channel_id], |r| r.get(0))?;
                match msgs::message_by_id(db, &channel_id, id)?.filter(|_| known) {
                    Some(m) => Some((id.to_string(), m)),
                    None => {
                        fail(conn, "page_not_found", "Somebody deleted that page.");
                        return Ok(false);
                    }
                }
            }
            None => None,
        };
        let had = old.as_ref().map(|(_, m)| files_of(m)).unwrap_or_default();
        for f in files.iter().filter(|f| !had.contains(f)) {
            if !readable(state, db, f, sid, gryt)? {
                fail(conn, "attachment_not_found", "One of the files is gone. Add it again.");
                return Ok(false);
            }
        }
        let rights = crate::send::mention_rights(db, &channel_id, sid, gryt, false, text)?;
        let text = crate::mentions::canonicalize(text, &rights).text;
        let stored = (!text.is_empty()).then_some(&text);
        let attached = (!files.is_empty()).then(|| json!(files).to_string());
        let tx = db.unchecked_transaction()?;
        let id = match &old {
            Some((id, _)) => {
                tx.execute("UPDATE messages SET text = ?, attachments = ?, edited_at = ? WHERE conversation_id = ? AND message_id = ?", params![stored, attached, at, channel_id, id])?;
                if let Some(poll) = &poll {
                    tx.execute("UPDATE messages SET poll = ? WHERE conversation_id = ? AND message_id = ?", params![poll.as_ref().map(Value::to_string), channel_id, id])?;
                }
                crate::message_cache::changed(state, &tx, &channel_id, id);
                tx.execute("UPDATE readme.pages SET title = ?, kind = ?, changed_by = ?, changed_at = ? WHERE page_id = ?", params![title, kind, sid, at, id])?;
                tx.execute("DELETE FROM message_attachments WHERE conversation_id = ? AND message_id = ?", [&channel_id, id])?;
                id.clone()
            }
            None => {
                let (count, last): (i64, i64) = tx.query_row("SELECT count(*), coalesce(max(position), 0) FROM readme.pages WHERE channel_id = ?", [&channel_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                if count >= PAGES_MAX {
                    fail(conn, "too_many_pages", &format!("A channel can hold up to {PAGES_MAX} pages."));
                    return Ok(false);
                }
                let id = crate::db::members::random_uuid();
                tx.execute(
                    "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, attachments, poll, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                    params![channel_id, id, sid, stored, attached, poll.as_ref().and_then(|p| p.as_ref()).map(Value::to_string), at],
                )?;
                crate::message_cache::appended(state, &tx, &channel_id, &id);
                tx.execute(
                    "INSERT INTO readme.pages (page_id, channel_id, position, title, kind, changed_by, changed_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                    params![id, channel_id, last + 10, title, kind, sid, at],
                )?;
                id
            }
        };
        for f in &files {
            tx.execute("INSERT OR IGNORE INTO message_attachments (file_id, conversation_id, message_id) VALUES (?, ?, ?)", [f, &channel_id, &id])?;
        }
        tx.commit()?;
        let gone: Vec<String> = had.into_iter().filter(|f| !files.contains(f)).collect();
        if let Err(e) = crate::media::delete_unreferenced(db, &state.cfg.data_dir, &gone) {
            eprintln!("attachment cleanup after a page change failed {e}");
        }
        crate::link_preview::warm(state, db, &auth, &text);
        crate::moderation::audit(db, Some(sid), if old.is_some() { "readme_edit" } else { "readme_add" }, Some(&channel_id), Some(json!({ "page": title })));
        if old.is_some() {
            crate::readme_draft::published(state, db, &id, &conn.id);
        }
        conn.emit("readme:saved", json!({ "channelId": channel_id, "pageId": id }));
        Ok(true)
    });
}

pub(crate) fn delete(state: &State, conn: &Conn, p: &Value) {
    let (channel_id, page_id) = (channel_of(p), p["pageId"].as_str().unwrap_or("").to_string());
    run(state, conn, |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, Some("manage_channels"))? else { return Ok(false) };
        let row: Option<(String, Option<String>)> =
            db.query_row("SELECT title, banner FROM readme.pages WHERE page_id = ? AND channel_id = ?", [&page_id, &channel_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let Some((title, banner)) = row else { return Ok(false) };
        db.execute("DELETE FROM readme.agreed WHERE page_id = ?", [&page_id])?;
        db.execute("DELETE FROM readme.pages WHERE page_id = ?", [&page_id])?;
        crate::readme_draft::deleted(state, db, &page_id);
        if let Some(m) = msgs::message_by_id(db, &channel_id, &page_id)? {
            crate::edits::delete_everywhere(state, db, &channel_id, &page_id, &m, false)?;
        }
        drop_banner(state, db, &parsed(banner));
        crate::moderation::audit(db, Some(&auth.server_user_id), "readme_delete", Some(&channel_id), Some(json!({ "page": title })));
        Ok(true)
    });
}

fn drop_banner(state: &State, db: &Connection, banner: &Value) {
    let Some(file) = banner["file"].as_str() else { return };
    if let Err(e) = crate::media::delete_unreferenced(db, &state.cfg.data_dir, &[file.to_string()]) {
        eprintln!("banner cleanup failed {e}");
    }
}

fn switches(v: &Value) -> Map<String, Value> {
    SWITCHES.iter().filter_map(|k| v.get(*k).filter(|v| v.is_boolean()).map(|v| (k.to_string(), v.clone()))).collect()
}

// One of our drawings by name, or a picture that was uploaded. None when it's neither.
fn banner_value(v: &Value) -> Option<Value> {
    let name = |s: &&str| (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    ["scene", "file"].iter().find_map(|k| v[*k].as_str().filter(name).map(|s| json!({ *k: s })))
}

// Any of: defaults, own {page: switches}, banner {pageId?, value}, gate {pageId, on}, order [{id, nested}].
pub(crate) fn set(state: &State, conn: &Conn, p: &Value) {
    let channel_id = channel_of(p);
    run(state, conn, |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, Some("manage_channels"))? else { return Ok(false) };
        if !is_book(db, &channel_id)? {
            fail(conn, "channel_not_found", "That channel doesn't exist.");
            return Ok(false);
        }
        let mut old_banner = Value::Null;
        if let Some(b) = p.get("banner").filter(|b| b.is_object()) {
            let value = &b["value"];
            let next = banner_value(value);
            let file_ok = match next.as_ref().and_then(|n| n["file"].as_str()) {
                Some(f) => readable(state, db, f, &auth.server_user_id, &auth.gryt_user_id)?,
                None => next.is_some() || value.is_null(),
            };
            if !file_ok {
                fail(conn, "invalid_banner", "Couldn't use that picture. Try another one.");
                return Ok(false);
            }
            let (table, key, id) = match b["pageId"].as_str() {
                Some(page) => ("pages", "page_id", page),
                None => ("books", "channel_id", channel_id.as_str()),
            };
            old_banner = parsed(db.query_row(&format!("SELECT banner FROM readme.{table} WHERE {key} = ? AND channel_id = ?"), [id, &channel_id], |r| r.get(0)).optional()?.flatten());
            db.execute(&format!("UPDATE readme.{table} SET banner = ? WHERE {key} = ? AND channel_id = ?"), params![next.map(|n| n.to_string()), id, channel_id])?;
        }
        let tx = db.unchecked_transaction()?;
        if let Some(d) = p.get("defaults").filter(|d| d.is_object()) {
            tx.execute("UPDATE readme.books SET defaults = ? WHERE channel_id = ?", [Value::Object(switches(d)).to_string(), channel_id.clone()])?;
        }
        for (page, own) in p["own"].as_object().into_iter().flatten() {
            tx.execute("UPDATE readme.pages SET own = ? WHERE page_id = ? AND channel_id = ?", [&Value::Object(switches(own)).to_string(), page, &channel_id])?;
        }
        if let Some(page) = p["gate"]["pageId"].as_str() {
            let since = (p["gate"]["on"] == true).then(crate::time::iso_now);
            tx.execute("UPDATE readme.pages SET gate_since = ? WHERE page_id = ? AND channel_id = ?", params![since, page, channel_id])?;
            crate::moderation::audit(&tx, Some(&auth.server_user_id), if since.is_some() { "readme_gate_on" } else { "readme_gate_off" }, Some(&channel_id), None);
        }
        for (i, it) in p["order"].as_array().into_iter().flatten().enumerate() {
            // The first page has nothing to sit under.
            tx.execute("UPDATE readme.pages SET position = ?, nested = ? WHERE page_id = ? AND channel_id = ?", params![(i as i64 + 1) * 10, i > 0 && it["nested"] == true, it["id"].as_str(), channel_id])?;
        }
        tx.commit()?;
        drop_banner(state, db, &old_banner);
        Ok(true)
    });
}

pub(crate) fn agree_event(state: &State, conn: &Conn, p: &Value) {
    let agreed = std::cell::Cell::new(false);
    run(state, conn, |db| {
        let Some((auth, _)) = auth_with(state, db, conn, p, None)? else { return Ok(false) };
        agreed.set(agree(db, &auth.server_user_id, p["pageId"].as_str().unwrap_or(""))?);
        Ok(false)
    });
    if agreed.get() {
        let_in(state);
    }
}

// The lists and voice rights were worked out before they agreed.
pub(crate) fn let_in(state: &State) {
    crate::channels_admin::refresh_access(state);
    crate::channels_admin::broadcast_details(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_switches_and_plain_names_are_kept() {
        assert_eq!(Value::Object(switches(&json!({ "toc": false, "next": "yes", "x": true }))), json!({ "toc": false }));
        assert_eq!(banner_value(&json!({ "scene": "city" })), Some(json!({ "scene": "city" })));
        assert_eq!(banner_value(&json!({ "file": "../x" })), None);
        assert_eq!(banner_value(&Value::Null), None);
    }
}
