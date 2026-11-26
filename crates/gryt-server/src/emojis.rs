//! `routes/emojis.ts`: the server's custom emoji. The list and each picture are open to anyone;
//! renaming and deleting take `manage_emojis`. shortcut: adding emoji (upload, staging and the
//! BetterTTV and emoji.gg imports) isn't ported yet.

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Method, Request, Response, StatusCode};
use serde_json::{Value, json};

use crate::http::{Res, State, full, json};

fn valid_name(n: &str) -> bool {
    (2..=32).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `broadcastCustomEmojisUpdate`: every verified socket hears there's a new list to fetch.
fn announce(state: &State) {
    for c in crate::roles_admin::verified(state) {
        c.emit_args("server:emojis:updated", vec![]);
    }
}

fn failed(e: rusqlite::Error) -> Res {
    eprintln!("{e}");
    json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ERR_SQLITE_ERROR", "message": e.to_string() }))
}

fn list(state: &State) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let rows = db.lock().unwrap().prepare("SELECT name, file_id FROM emojis").and_then(|mut st| st.query_map([], |r| Ok(json!({ "name": r.get::<_, String>(0)?, "file_id": r.get::<_, String>(1)? })))?.collect::<rusqlite::Result<Vec<Value>>>());
    match rows {
        Ok(items) => {
            let mut res = json(StatusCode::OK, &Value::Array(items));
            res.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
            res.headers_mut().insert("pragma", HeaderValue::from_static("no-cache"));
            res
        }
        Err(e) => failed(e),
    }
}

/// `GET /img/:name`: typed off the stored key, and sandboxed for the old SVGs still stored.
fn image(state: &State, name: &str) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let key: Option<String> = match db.lock().unwrap().query_row("SELECT s3_key FROM emojis WHERE name = ?", [name], |r| r.get(0)) {
        Ok(k) => Some(k),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return failed(e),
    };
    let Some(key) = key else { return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })) };
    let Ok(body) = std::fs::read(crate::storage::path(&state.cfg.data_dir, &key)) else { return crate::uploads::missing(&key) };
    let lower = key.to_lowercase();
    let ty = match &lower[lower.rfind('.').map_or(0, |i| i + 1)..] {
        "avif" => "image/avif",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "image/png",
    };
    let mut res = Response::new(full(Bytes::from(body)));
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("public, max-age=604800, immutable"));
    h.insert("content-type", HeaderValue::from_static(ty));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("content-security-policy", HeaderValue::from_static("default-src 'none'; sandbox"));
    res
}

/// `/api/emojis`, in the order Express matches its routes.
pub(crate) async fn route(state: &State, req: Request<Incoming>, rest: &str) -> Res {
    let (parts, body) = req.into_parts();
    let header = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let host = header("host").unwrap_or("unknown".into());
    let segments: Vec<String> = rest.trim_start_matches('/').trim_end_matches('/').split('/').filter(|s| !s.is_empty()).map(crate::http::percent_decode).collect();
    let cannot = || crate::http::cannot(&parts.method, &format!("/api/emojis{rest}"));
    let get = matches!(parts.method, Method::GET | Method::HEAD);
    match (get, &parts.method, segments.as_slice()) {
        (true, _, []) => return list(state),
        (true, _, [img, name]) if img.eq_ignore_ascii_case("img") => return image(state, name),
        (_, &Method::PATCH, [_]) | (_, &Method::DELETE, [_]) => {}
        _ => return cannot(),
    }
    let name = segments[0].clone();
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let p = match crate::api::bearer(state, &db.lock().unwrap(), header("authorization").as_deref(), &host) {
        Ok(p) => p,
        Err(res) => return res,
    };
    if parts.method == Method::PATCH {
        let body = match crate::json_body::read(&parts.headers, body, 100 * 1024).await {
            Ok(v) => v,
            Err(res) => return res,
        };
        let new = body.get("name").and_then(Value::as_str).map(|n| crate::js::trim(n).to_string()).unwrap_or_default();
        if new.is_empty() || !valid_name(&new) {
            return json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_name", "message": "Name must be 2-32 letters (case-sensitive), numbers, or underscores." }));
        }
        if new == name {
            return json(StatusCode::OK, &json!({ "ok": true, "name": new }));
        }
        let db = db.lock().unwrap();
        if let Err(res) = crate::api::may(&db, &p, "manage_emojis") {
            return res;
        }
        let exists = |n: &str| db.query_row("SELECT 1 FROM emojis WHERE name = ?", [n], |_| Ok(())).map(|()| true).or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(false) } else { Err(e) });
        match (exists(&name), exists(&new)) {
            (Err(e), _) | (_, Err(e)) => return failed(e),
            (Ok(false), _) => return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": format!("Emoji :{name}: not found.") })),
            (Ok(true), Ok(true)) => return json(StatusCode::CONFLICT, &json!({ "error": "emoji_exists", "message": format!("\":{new}:\" already exists.") })),
            (Ok(true), Ok(false)) => {}
        }
        // One statement pair in a transaction, so a stop between them can't leave both names.
        let renamed = db.execute_batch("BEGIN").and_then(|()| {
            db.execute("INSERT OR REPLACE INTO emojis (name, file_id, s3_key, uploaded_by_server_user_id, created_at) SELECT ?, file_id, s3_key, uploaded_by_server_user_id, created_at FROM emojis WHERE name = ?", [&new, &name])?;
            db.execute("DELETE FROM emojis WHERE name = ?", [&name])?;
            db.execute_batch("COMMIT")
        });
        if let Err(e) = renamed {
            let _ = db.execute_batch("ROLLBACK");
            return failed(e);
        }
        drop(db);
        announce(state);
        return json(StatusCode::OK, &json!({ "ok": true, "name": new }));
    }
    let db_lock = db.lock().unwrap();
    if let Err(res) = crate::api::may(&db_lock, &p, "manage_emojis") {
        return res;
    }
    let rows: Vec<(String, String)> = {
        let sql = if name == "all" { "SELECT name, s3_key FROM emojis" } else { "SELECT name, s3_key FROM emojis WHERE name = ?1" };
        let found = db_lock.prepare(sql).and_then(|mut st| {
            let map = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?));
            if name == "all" { st.query_map([], map)?.collect() } else { st.query_map([&name], map)?.collect() }
        });
        match found {
            Ok(r) => r,
            Err(e) => return failed(e),
        }
    };
    if name != "all" && rows.is_empty() {
        return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": format!("Emoji :{name}: not found.") }));
    }
    let mut deleted = 0;
    for (n, key) in &rows {
        if let Err(e) = crate::storage::remove(&state.cfg.data_dir, key) {
            eprintln!("S3 delete failed {e}");
        }
        match db_lock.execute("DELETE FROM emojis WHERE name = ?", [n]) {
            Ok(_) => deleted += 1,
            Err(e) if name == "all" => eprintln!("[EmojiDeleteAll] Failed to delete: {n} {e}"),
            Err(e) => return failed(e),
        }
    }
    drop(db_lock);
    if deleted > 0 {
        announce(state);
    }
    if name == "all" { json(StatusCode::OK, &json!({ "ok": true, "deleted": deleted })) } else { json(StatusCode::OK, &json!({ "ok": true })) }
}
