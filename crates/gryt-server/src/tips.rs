use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::friends::{run_server, server_error};
use crate::http::State;
use crate::socket::Conn;

// What somebody has been shown once on this server, so their next device doesn't show it again.
const TIPS: [&str; 1] = ["owner_tour"];

fn send(db: &Connection, conn: &Conn, gryt: &str) -> rusqlite::Result<()> {
    let seen: Vec<String> = db.prepare("SELECT tip FROM tips_seen WHERE gryt_user_id = ? ORDER BY tip")?.query_map([gryt], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    conn.emit("tips:seen", json!({ "seen": seen }));
    Ok(())
}

pub(crate) fn get(state: &State, conn: &Conn, p: &Value) {
    run_server(state, conn, "tips_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        send(db, conn, &auth.gryt_user_id)
    });
}

pub(crate) fn set(state: &State, conn: &Conn, p: &Value) {
    let Some(tip) = p["tip"].as_str().filter(|t| TIPS.contains(t)) else { return server_error(conn, json!({ "error": "invalid_payload" })) };
    run_server(state, conn, "tips_failed", |db| {
        let Some(auth) = crate::send::require_auth(db, state, conn, p, crate::time::now_ms())? else { return Ok(()) };
        db.execute("INSERT OR IGNORE INTO tips_seen (gryt_user_id, tip, seen_at) VALUES (?, ?, ?)", params![auth.gryt_user_id, tip, crate::time::iso_now()])?;
        send(db, conn, &auth.gryt_user_id)
    });
}
