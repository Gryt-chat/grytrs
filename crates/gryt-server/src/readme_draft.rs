use std::collections::{HashMap, HashSet, VecDeque};

use gryt_core::collab::Op;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::http::State;
use crate::reports::auth_with;
use crate::socket::Conn;

const TEXT_MAX: usize = 40_000;
const TITLE_MAX: usize = 80;
// Older ops than this can't be caught up, and that editor loads the draft again.
const LOG_MAX: usize = 500;
const EDITORS_MAX: usize = 20;

#[derive(Default)]
pub(crate) struct Draft {
    channel_id: String,
    text: String,
    title: String,
    rev: u64,
    log: VecDeque<Op>,
    editors: HashMap<String, Editor>,
    // Uploads an editor shared here, which the others may read before the page is published.
    shared: HashSet<String>,
}

#[derive(Debug, PartialEq)]
enum Refused {
    Resync,
    TooLong,
}

#[derive(Clone)]
struct Editor {
    sid: String,
    name: String,
    cursor: Option<(usize, usize)>,
}

impl Draft {
    fn log_start(&self) -> u64 {
        self.rev - self.log.len() as u64
    }

    // An op made against `rev` goes after everything since, so every editor ends up with the same text.
    fn take(&mut self, rev: u64, op: Op) -> Result<Op, Refused> {
        if rev < self.log_start() || rev > self.rev {
            return Err(Refused::Resync);
        }
        let mut op = op;
        for seen in self.log.iter().skip((rev - self.log_start()) as usize) {
            op = op.transform(seen).ok_or(Refused::Resync)?.0;
        }
        let text = op.apply(&self.text).ok_or(Refused::Resync)?;
        if crate::js::len(&text) > TEXT_MAX {
            return Err(Refused::TooLong);
        }
        self.text = text;
        self.rev += 1;
        self.log.push_back(op.clone());
        if self.log.len() > LOG_MAX {
            self.log.pop_front();
        }
        for e in self.editors.values_mut() {
            e.cursor = e.cursor.map(|(a, h)| (op.move_index(a), op.move_index(h)));
        }
        Ok(op)
    }

    fn editor_list(&self) -> Vec<Value> {
        self.editors.iter().map(|(id, e)| json!({ "connId": id, "serverUserId": e.sid, "name": e.name, "cursor": e.cursor.map(|(a, h)| [a, h]) })).collect()
    }
}

pub(crate) fn attach(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS readme.drafts (page_id TEXT PRIMARY KEY, text TEXT NOT NULL, title TEXT NOT NULL, changed_at TEXT NOT NULL);")
}

fn page_of(p: &Value) -> String {
    p["pageId"].as_str().unwrap_or("").to_string()
}

fn sockets(state: &State, ids: impl Iterator<Item = String>) -> Vec<Conn> {
    let all = state.sockets.lock().unwrap();
    ids.filter_map(|id| all.get(&id).cloned()).collect()
}

fn tell_others(state: &State, page_id: &str, except: &str, event: &str, data: Value) {
    let ids: Vec<String> = state.drafts.lock().unwrap().get(page_id).map(|d| d.editors.keys().filter(|id| *id != except).cloned().collect()).unwrap_or_default();
    for c in sockets(state, ids.into_iter()) {
        c.emit(event, data.clone());
    }
}

pub(crate) fn join(state: &State, conn: &Conn, p: &Value) {
    let (channel_id, page_id) = (p["channelId"].as_str().unwrap_or("").to_string(), page_of(p));
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let Ok(Some((auth, _))) = auth_with(state, &db, conn, p, Some("manage_channels")) else { return };
    let known: bool = db.query_row("SELECT count(*) > 0 FROM readme.pages WHERE page_id = ? AND channel_id = ?", [&page_id, &channel_id], |r| r.get(0)).unwrap_or(false);
    if !known {
        return conn.emit("server:error", json!({ "error": "page_not_found", "message": "Somebody deleted that page." }));
    }
    let name = crate::db::members::user_by_server_id(&db, &auth.server_user_id).ok().flatten().map(|u| u.nickname).unwrap_or_default();
    let mut drafts = state.drafts.lock().unwrap();
    if !drafts.contains_key(&page_id) {
        let stored: Option<(String, String)> = db.query_row("SELECT text, title FROM readme.drafts WHERE page_id = ?", [&page_id], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten();
        let (text, title) = match stored {
            Some(s) => s,
            None => {
                let text = crate::db::messages::message_by_id(&db, &channel_id, &page_id).ok().flatten().and_then(|m| m.get("text").and_then(Value::as_str).map(String::from)).unwrap_or_default();
                let title = db.query_row("SELECT title FROM readme.pages WHERE page_id = ?", [&page_id], |r| r.get(0)).unwrap_or_default();
                (text, title)
            }
        };
        drafts.insert(page_id.clone(), Draft { channel_id: channel_id.clone(), text, title, ..Default::default() });
    }
    let d = drafts.get_mut(&page_id).expect("inserted above");
    if d.editors.len() >= EDITORS_MAX && !d.editors.contains_key(&conn.id) {
        return conn.emit("server:error", json!({ "error": "too_many_editors", "message": "Too many people are editing this page. Try again later." }));
    }
    d.editors.insert(conn.id.clone(), Editor { sid: auth.server_user_id.clone(), name: name.clone(), cursor: None });
    conn.emit("readme:draft:state", json!({ "pageId": page_id, "text": d.text, "title": d.title, "rev": d.rev, "editors": d.editor_list(), "you": conn.id }));
    drop(drafts);
    tell_others(state, &page_id, &conn.id, "readme:draft:joined", json!({ "pageId": page_id, "connId": conn.id, "serverUserId": auth.server_user_id, "name": name }));
}

fn resync(conn: &Conn, page_id: &str) {
    conn.emit("readme:draft:resync", json!({ "pageId": page_id }));
}

pub(crate) fn op(state: &State, conn: &Conn, p: &Value) {
    let page_id = page_of(p);
    let (Some(incoming), Some(rev)) = (Op::from_json(&p["op"]), p["rev"].as_u64()) else { return };
    let mut drafts = state.drafts.lock().unwrap();
    let Some(d) = drafts.get_mut(&page_id).filter(|d| d.editors.contains_key(&conn.id)) else { return };
    let op = match d.take(rev, incoming) {
        Ok(op) => op,
        Err(why) => {
            drop(drafts);
            if why == Refused::TooLong {
                conn.emit("server:error", json!({ "error": "page_too_long", "message": "That page is too long. Split it in two." }));
            }
            return resync(conn, &page_id);
        }
    };
    let rev = d.rev;
    let others: Vec<String> = d.editors.keys().filter(|id| **id != conn.id).cloned().collect();
    drop(drafts);
    conn.emit("readme:draft:ack", json!({ "pageId": page_id, "rev": rev }));
    let data = json!({ "pageId": page_id, "rev": rev, "op": op.to_json(), "connId": conn.id });
    for c in sockets(state, others.into_iter()) {
        c.emit("readme:draft:op", data.clone());
    }
}

// Only sent while the editor has nothing unconfirmed, so `rev` is exact.
pub(crate) fn cursor(state: &State, conn: &Conn, p: &Value) {
    let page_id = page_of(p);
    let (Some(rev), Some(a), Some(h)) = (p["rev"].as_u64(), p["anchor"].as_u64(), p["head"].as_u64()) else { return };
    let mut drafts = state.drafts.lock().unwrap();
    let Some(d) = drafts.get_mut(&page_id).filter(|d| d.editors.contains_key(&conn.id)) else { return };
    if rev < d.log_start() || rev > d.rev {
        return;
    }
    let (mut a, mut h) = (a as usize, h as usize);
    for seen in d.log.iter().skip((rev - d.log_start()) as usize) {
        (a, h) = (seen.move_index(a), seen.move_index(h));
    }
    let len = d.text.chars().count();
    let (a, h) = (a.min(len), h.min(len));
    if let Some(e) = d.editors.get_mut(&conn.id) {
        e.cursor = Some((a, h));
    }
    let rev = d.rev;
    drop(drafts);
    tell_others(state, &page_id, &conn.id, "readme:draft:cursor", json!({ "pageId": page_id, "connId": conn.id, "rev": rev, "anchor": a, "head": h }));
}

pub(crate) fn title(state: &State, conn: &Conn, p: &Value) {
    let page_id = page_of(p);
    let title = p["title"].as_str().unwrap_or("").to_string();
    if crate::js::len(&title) > TITLE_MAX {
        return;
    }
    let mut drafts = state.drafts.lock().unwrap();
    let Some(d) = drafts.get_mut(&page_id).filter(|d| d.editors.contains_key(&conn.id)) else { return };
    d.title = title.clone();
    drop(drafts);
    tell_others(state, &page_id, &conn.id, "readme:draft:title", json!({ "pageId": page_id, "title": title }));
}

// Uploads somebody added, so everybody's preview can show them. Only their own count.
pub(crate) fn files(state: &State, conn: &Conn, p: &Value) {
    let page_id = page_of(p);
    let Some(files) = p["files"].as_array().filter(|f| f.len() <= 50) else { return };
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let mut drafts = state.drafts.lock().unwrap();
    let Some(d) = drafts.get_mut(&page_id) else { return };
    let Some(sid) = d.editors.get(&conn.id).map(|e| e.sid.clone()) else { return };
    let own: Vec<Value> = files
        .iter()
        .filter(|f| {
            let id = f["fileId"].as_str().unwrap_or("");
            db.query_row("SELECT uploaded_by_server_user_id FROM files WHERE file_id = ?", [id], |r| r.get::<_, Option<String>>(0)).ok().flatten().as_deref() == Some(sid.as_str())
        })
        .cloned()
        .collect();
    d.shared.extend(own.iter().filter_map(|f| f["fileId"].as_str().map(String::from)));
    drop((drafts, db));
    tell_others(state, &page_id, &conn.id, "readme:draft:files", json!({ "pageId": page_id, "files": own }));
}

// Whether somebody editing a page alongside the uploader may read this file.
pub(crate) fn shares(state: &State, file_id: &str, sid: &str) -> bool {
    state.drafts.lock().unwrap().values().any(|d| d.shared.contains(file_id) && d.editors.values().any(|e| e.sid == sid))
}

pub(crate) fn leave(state: &State, conn: &Conn, p: &Value) {
    leave_page(state, &conn.id, &page_of(p));
}

pub(crate) fn gone(state: &State, conn_id: &str) {
    let pages: Vec<String> = state.drafts.lock().unwrap().iter().filter(|(_, d)| d.editors.contains_key(conn_id)).map(|(id, _)| id.clone()).collect();
    for page in pages {
        leave_page(state, conn_id, &page);
    }
}

// Whoever may no longer change pages stops editing the ones they have open. The last one out leaves the draft for later.
pub(crate) fn drop_editors(state: &State, db: &Connection, may_not: impl Fn(&str) -> bool) {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut emptied: Vec<(String, Draft)> = Vec::new();
    {
        let mut drafts = state.drafts.lock().unwrap();
        for (page, d) in drafts.iter_mut() {
            let gone: Vec<String> = d.editors.iter().filter(|(_, e)| may_not(&e.sid)).map(|(id, _)| id.clone()).collect();
            for id in gone {
                d.editors.remove(&id);
                out.push((page.clone(), id));
            }
        }
        let empty: Vec<String> = drafts.iter().filter(|(_, d)| d.editors.is_empty()).map(|(page, _)| page.clone()).collect();
        emptied.extend(empty.into_iter().filter_map(|page| drafts.remove(&page).map(|d| (page, d))));
    }
    for (page, d) in &emptied {
        write(db, page, d);
    }
    for (page, id) in out {
        tell_others(state, &page, &id, "readme:draft:left", json!({ "pageId": page, "connId": id }));
        for c in sockets(state, std::iter::once(id)) {
            c.emit("server:error", json!({ "error": "forbidden", "message": "You can't edit pages here any more.", "permission": "manage_channels" }));
        }
    }
}

// The last one out writes the draft down, so it's there the next time somebody edits.
fn leave_page(state: &State, conn_id: &str, page_id: &str) {
    let last = {
        let mut drafts = state.drafts.lock().unwrap();
        let Some(d) = drafts.get_mut(page_id) else { return };
        if d.editors.remove(conn_id).is_none() {
            return;
        }
        if d.editors.is_empty() { drafts.remove(page_id) } else { None }
    };
    match last {
        Some(d) => store(state, page_id, &d),
        None => tell_others(state, page_id, conn_id, "readme:draft:left", json!({ "pageId": page_id, "connId": conn_id })),
    }
}

fn store(state: &State, page_id: &str, d: &Draft) {
    let Some(db) = &state.db else { return };
    {
        let db = db.lock().unwrap();
        write(&db, page_id, d);
    }
    crate::channels_admin::broadcast_details(state);
}

fn write(db: &Connection, page_id: &str, d: &Draft) {
    let published = crate::db::messages::message_by_id(db, &d.channel_id, page_id).ok().flatten();
    let same_text = published.as_ref().is_some_and(|m| m.get("text").and_then(Value::as_str).unwrap_or("") == d.text);
    let same_title = db.query_row("SELECT title FROM readme.pages WHERE page_id = ?", [page_id], |r| r.get::<_, String>(0)).is_ok_and(|t| t == d.title);
    let done = if published.is_none() || (same_text && same_title) {
        db.execute("DELETE FROM readme.drafts WHERE page_id = ?", [page_id])
    } else {
        db.execute(
            "INSERT INTO readme.drafts (page_id, text, title, changed_at) VALUES (?, ?, ?, ?) ON CONFLICT(page_id) DO UPDATE SET text = excluded.text, title = excluded.title, changed_at = excluded.changed_at",
            params![page_id, d.text, d.title, crate::time::iso_now()],
        )
    };
    if let Err(e) = done {
        eprintln!("readme draft store failed {e}");
    }
}

// What Publish writes: whatever the draft says right now.
pub(crate) fn current(state: &State, page_id: &str) -> Option<(String, String)> {
    state.drafts.lock().unwrap().get(page_id).map(|d| (d.text.clone(), d.title.clone()))
}

pub(crate) fn published(state: &State, db: &Connection, page_id: &str, by: &str) {
    if let Err(e) = db.execute("DELETE FROM readme.drafts WHERE page_id = ?", [page_id]) {
        eprintln!("readme draft clear failed {e}");
    }
    tell_others(state, page_id, by, "readme:draft:published", json!({ "pageId": page_id, "connId": by }));
}

pub(crate) fn deleted(state: &State, db: &Connection, page_id: &str) {
    let _ = db.execute("DELETE FROM readme.drafts WHERE page_id = ?", [page_id]);
    tell_others(state, page_id, "", "readme:draft:closed", json!({ "pageId": page_id }));
    state.drafts.lock().unwrap().remove(page_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editor_who_may_not_edit_is_dropped_and_the_draft_is_kept() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let db = crate::db::open(&dir).unwrap();
        let state = State::new(crate::Config::from_map(&Default::default()), None);
        crate::message_cache::reset(&state);
        db.execute_batch("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, created_at) VALUES ('c', 'p', 'u1', 'old', 'x'), ('c', 'm', 'u1', 'hi', 'x')").unwrap();
        db.execute_batch("INSERT INTO readme.books (channel_id) VALUES ('c'); INSERT INTO readme.pages (page_id, channel_id, position, title, changed_at) VALUES ('p', 'c', 10, 'Page', 'x')").unwrap();
        let editor = |sid: &str| Editor { sid: sid.into(), name: String::new(), cursor: None };
        let editors = [("a".to_string(), editor("u1")), ("b".to_string(), editor("u2"))].into_iter().collect();
        state.drafts.lock().unwrap().insert("p".into(), Draft { channel_id: "c".into(), text: "new".into(), title: "Page".into(), editors, ..Default::default() });
        drop_editors(&state, &db, |sid| sid == "u1");
        assert_eq!(state.drafts.lock().unwrap()["p"].editors.keys().collect::<Vec<_>>(), ["b"]);
        drop_editors(&state, &db, |sid| sid == "u2");
        assert!(state.drafts.lock().unwrap().is_empty());
        assert_eq!(db.query_row("SELECT text FROM readme.drafts WHERE page_id = 'p'", [], |r| r.get::<_, String>(0)).unwrap(), "new");

        let (deleted, _) = crate::db::messages::purge_user_content(&db, "u1").unwrap();
        assert_eq!(deleted, [("c".to_string(), "m".to_string())]);
        assert!(crate::readme::is_page(&db, "c", "p").unwrap() && !crate::readme::is_page(&db, "c", "m").unwrap());
        assert!(!crate::readme::agree(&db, "u2", "p").unwrap() && !crate::readme::agree(&db, "u2", "nope").unwrap());
        db.execute("UPDATE readme.pages SET gate_since = 'x'", []).unwrap();
        assert!(crate::readme::agree(&db, "u2", "p").unwrap() && !crate::readme::agree(&db, "u2", "p").unwrap());
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_edits_on_one_rev_both_land() {
        let mut d = Draft { text: "hello".into(), ..Default::default() };
        d.take(0, Op::diff("hello", "hello world")).unwrap();
        let late = d.take(0, Op::diff("hello", "oh hello")).unwrap();
        assert_eq!((d.text.as_str(), d.rev), ("oh hello world", 2));
        assert_eq!(late.apply("hello world").as_deref(), Some("oh hello world"));
    }

    #[test]
    fn a_rev_from_the_future_or_too_old_asks_for_a_resync() {
        let mut d = Draft { text: "a".into(), ..Default::default() };
        assert_eq!(d.take(1, Op::diff("a", "ab")), Err(Refused::Resync));
        for i in 0..=LOG_MAX {
            let t = d.text.clone();
            d.take(i as u64, Op::diff(&t, &format!("{t}x"))).unwrap();
        }
        assert_eq!(d.take(0, Op::diff("a", "ab")), Err(Refused::Resync));
        let long = "x".repeat(TEXT_MAX + 1);
        let t = d.text.clone();
        assert_eq!(d.take(d.rev, Op::diff(&t, &long)), Err(Refused::TooLong));
    }
}
