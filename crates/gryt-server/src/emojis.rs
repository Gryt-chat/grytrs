//! `routes/emojis.ts`: the server's custom emoji. The list and each picture are open to anyone;
//! adding, renaming and deleting take `manage_emojis`. shortcut: an emoji is processed only
//! through the image worker, and staging and the two imports aren't ported yet.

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

const DEFAULT_MAX: i64 = 2 * 1024 * 1024;

/// `deriveEmojiName`: the file's name without its extension or a leading number, made safe.
fn derive_name(filename: &str) -> String {
    let base = filename.rfind('.').filter(|&i| i + 1 < filename.len()).map_or(filename, |i| &filename[..i]);
    let digits = base.bytes().take_while(u8::is_ascii_digit).count();
    let base = if digits > 0 && matches!(base.as_bytes().get(digits), Some(b'-' | b'_')) { &base[digits + 1..] } else { base };
    let safe: String = base.chars().flat_map(|c| if c.is_ascii_alphanumeric() || c == '_' { vec![c] } else { vec!['_'; c.len_utf16()] }).collect();
    let mut out = String::new();
    for c in safe.trim_matches('_').chars() {
        if !(c == '_' && out.ends_with('_')) {
            out.push(c);
        }
    }
    if out.len() < 2 { format!("{out:_<2}") } else { out[..out.len().min(32)].to_string() }
}

fn image_ext(name: &str) -> bool {
    let l = name.to_lowercase();
    ["png", "jpg", "jpeg", "webp", "gif", "avif"].iter().any(|e| l.ends_with(&format!(".{e}")))
}

fn ext_to_mime(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Res {
    json(status, &json!({ "error": code, "message": message }))
}

/// `POST /api/emojis`: one `file` or many `files`, zips unpacked, each one processed and stored.
async fn upload(state: &State, req: Request<Incoming>) -> Res {
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let (auth, host) = (header("authorization"), header("host").unwrap_or("unknown".into()));
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let (p, max) = {
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, auth.as_deref(), &host) {
            Ok(p) => p,
            Err(res) => return res,
        };
        let cfg = crate::db::members::server_config(&db).ok().flatten();
        if let Some(res) = crate::upload_post::refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode)).unwrap_or(None) {
            return res;
        }
        let max: Option<i64> = db.query_row("SELECT emoji_max_bytes FROM server_config WHERE id = 'config'", [], |r| r.get(0)).ok().flatten();
        (p, max.unwrap_or(DEFAULT_MAX))
    };
    let form = match crate::upload_post::read_fields(req, max, &[("file", Some(1)), ("files", None)]).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    let res = store_all(state, &p, &form, max).await;
    form.discard().await;
    res
}

async fn store_all(state: &State, p: &crate::auth::tokens::TokenPayload, form: &crate::upload_post::Form, max: i64) -> Res {
    if let Some(db) = &state.db
        && let Err(res) = crate::api::may(&db.lock().unwrap(), p, "manage_emojis")
    {
        return res;
    }
    let files: Vec<&crate::upload_post::Upload> = form.files.iter().filter(|f| f.field == "file").chain(form.files.iter().filter(|f| f.field == "files")).collect();
    let batch = form.files.iter().any(|f| f.field == "files");
    if files.is_empty() {
        return error(StatusCode::BAD_REQUEST, "file_required", "At least one image file is required.");
    }
    let mut names: Vec<String> = Vec::new();
    if let Some(raw) = form.text("names") {
        match serde_json::from_str::<Value>(raw) {
            Ok(Value::Array(list)) => names = list.iter().map(|n| n.as_str().map(|s| crate::js::trim(s).to_string()).unwrap_or_default()).collect(),
            Ok(_) => {}
            Err(_) => return error(StatusCode::BAD_REQUEST, "invalid_names", "names must be a JSON array of strings."),
        }
    } else if let Some(n) = form.text("name") {
        names = vec![crate::js::trim(n).to_string()];
    }
    let mut entries: Vec<(Vec<u8>, String, String)> = Vec::new();
    let mut index = 0;
    for f in files {
        let zip = matches!(f.mime.as_str(), "application/zip" | "application/x-zip" | "application/x-zip-compressed") || f.name.to_lowercase().ends_with(".zip");
        if zip {
            let unpacked = std::fs::read(&f.path).ok().and_then(|b| crate::zip::unzip(&b));
            match unpacked {
                None => eprintln!("[EmojiUpload] Failed to extract zip: {}", f.name),
                Some(list) => {
                    for (path, data) in list {
                        if path.starts_with("__MACOSX/") || path.ends_with('/') {
                            continue;
                        }
                        let filename = path.rsplit('/').next().unwrap_or(&path).to_string();
                        if !image_ext(&filename) || data.is_empty() || data.len() as i64 > max {
                            continue;
                        }
                        let ext = filename.rsplit('.').next().unwrap_or("png").to_lowercase();
                        entries.push((data, ext_to_mime(&ext).into(), derive_name(&filename)));
                    }
                }
            }
        } else if f.mime.starts_with("image/") {
            if f.size as i64 > max {
                index += 1;
                continue;
            }
            let Ok(data) = std::fs::read(&f.path) else { continue };
            let fallback = if f.name.is_empty() { format!("emoji_{index}") } else { f.name.clone() };
            let name = names.get(index).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| derive_name(&fallback));
            entries.push((data, if f.mime.is_empty() { "image/png".into() } else { f.mime.clone() }, name));
            index += 1;
        } else {
            index += 1;
        }
    }
    if entries.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no_valid_files", "No valid image files found.");
    }
    let mut results: Vec<Value> = Vec::new();
    for (data, mime, name) in entries {
        if !valid_name(&name) {
            results.push(json!({ "name": name, "ok": false, "error": "invalid_name", "message": "Invalid emoji name." }));
            continue;
        }
        let old: Option<String> = state.db.as_ref().and_then(|db| db.lock().unwrap().query_row("SELECT s3_key FROM emojis WHERE name = ?", [&name], |r| r.get(0)).ok());
        if let Some(old) = old
            && let Err(e) = crate::storage::remove(&state.cfg.data_dir, &old)
        {
            eprintln!("S3 delete failed {e}");
        }
        let processed = if crate::upload_post::worker_clears() { crate::upload_post::reencode(state, &data, &mime.to_lowercase(), "emojis").await } else { Err("This server can't process emoji yet.".into()) };
        let stored = processed.and_then(|(body, out_mime, ext)| {
            let id = crate::db::members::random_uuid();
            let key = format!("emojis/{name}.{ext}");
            let to = crate::storage::path(&state.cfg.data_dir, &key);
            std::fs::create_dir_all(to.parent().expect("a key has a folder")).and_then(|()| std::fs::write(&to, &body)).map_err(|e| e.to_string())?;
            let mut meta = to.into_os_string();
            meta.push(".meta");
            std::fs::write(meta, json!({ "contentType": out_mime }).to_string()).map_err(|e| e.to_string())?;
            let db = state.db.as_ref().ok_or("no database")?.lock().unwrap();
            db.execute(
                "INSERT OR REPLACE INTO emojis (name, file_id, s3_key, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, ?)",
                rusqlite::params![name, id, key, p.server_user_id, crate::time::iso_now()],
            )
            .map_err(|e| e.to_string())?;
            Ok(id)
        });
        match stored {
            Ok(id) => results.push(json!({ "name": name, "file_id": id, "ok": true })),
            Err(e) => {
                eprintln!("[EmojiUpload] Failed to process/upload emoji: {name} {e}");
                results.push(json!({ "name": name, "ok": false, "error": "processing_failed", "message": "Failed to process image." }));
            }
        }
    }
    if !batch && results.len() == 1 {
        let r = &results[0];
        if r["ok"] == true {
            announce(state);
            return json(StatusCode::CREATED, &json!({ "name": r["name"], "file_id": r["file_id"] }));
        }
        return json(StatusCode::BAD_REQUEST, &json!({ "error": r["error"], "message": r["message"] }));
    }
    let ok = results.iter().filter(|r| r["ok"] == true).count();
    if ok > 0 {
        announce(state);
    }
    json(if ok > 0 { StatusCode::CREATED } else { StatusCode::BAD_REQUEST }, &json!({ "results": results }))
}

/// `/api/emojis`, in the order Express matches its routes.
pub(crate) async fn route(state: &State, req: Request<Incoming>, rest: &str) -> Res {
    if req.method() == Method::POST && matches!(rest, "" | "/") {
        return upload(state, req).await;
    }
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
