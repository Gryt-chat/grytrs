use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Method, Request, Response, StatusCode};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};

use crate::http::{Res, State, full, json};

fn valid_name(n: &str) -> bool {
    (2..=32).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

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

// Another server's proxy and link previews both fetch as GrytBot; a browser never does.
fn fetched_by_a_server(headers: &hyper::HeaderMap) -> bool {
    headers.get("user-agent").and_then(|v| v.to_str().ok()).is_some_and(|ua| ua.contains("GrytBot/"))
}

async fn image(state: &State, name: &str, headers: &hyper::HeaderMap) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    if fetched_by_a_server(headers) && crate::db::members::server_config(&db.lock().unwrap()).ok().flatten().is_some_and(|c| c.keep_emojis) {
        return json(StatusCode::FORBIDDEN, &json!({ "error": "emojis_kept", "message": "This server keeps its emojis to itself." }));
    }
    let key: Option<String> = match db.lock().unwrap().query_row("SELECT s3_key FROM emojis WHERE name = ?", [name], |r| r.get(0)) {
        Ok(k) => Some(k),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return failed(e),
    };
    let Some(key) = key else { return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })) };
    let Ok(body) = tokio::fs::read(crate::storage::path(&state.cfg.data_dir, &key)).await else { return crate::uploads::missing(&key) };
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
const REQUEST_MAX: u64 = 256 * 1024 * 1024;
const UNZIPPED_MAX: u64 = 256 * 1024 * 1024;
const UNZIPPED_ENTRIES_MAX: u64 = 1000;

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

fn takes_video() -> bool {
    crate::upload_post::EMOJI_VIDEO.load(std::sync::atomic::Ordering::Relaxed)
}

fn image_ext(name: &str) -> bool {
    let l = name.to_lowercase();
    ["png", "jpg", "jpeg", "webp", "gif", "avif"].iter().any(|e| l.ends_with(&format!(".{e}"))) || (takes_video() && (l.ends_with(".webm") || l.ends_with(".mp4")))
}

fn ext_to_mime(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

fn error(status: StatusCode, code: &str, message: &str) -> Res {
    json(status, &json!({ "error": code, "message": message }))
}

async fn stage_all(state: &State, p: &crate::auth::tokens::TokenPayload, form: &crate::upload_post::Form, max: i64) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    if let Err(res) = crate::api::may(&db.lock().unwrap(), p, "manage_emojis") {
        return res;
    }
    let (entries, _) = match collect_off_thread(form, max, true).await {
        Ok(v) => v,
        Err(res) => return res,
    };
    let mut deduped: Vec<(Vec<u8>, String, String)> = Vec::new();
    for e in entries {
        deduped.retain(|d| d.2 != e.2);
        deduped.push(e);
    }
    let mut jobs = Vec::new();
    for (data, mime, name) in deduped {
        if !valid_name(&name) {
            jobs.push(json!({ "ok": false, "name": name, "error": "invalid_name", "message": "Invalid emoji name." }));
            continue;
        }
        let id = crate::db::members::random_uuid();
        let key = format!("emoji_raw/{id}");
        let to = crate::storage::path(&state.cfg.data_dir, &key);
        let wrote = std::fs::create_dir_all(to.parent().expect("a key has a folder")).and_then(|()| std::fs::write(&to, &data)).and_then(|()| {
            let mut meta = to.clone().into_os_string();
            meta.push(".meta");
            std::fs::write(meta, json!({ "contentType": mime }).to_string())
        });
        let now = crate::time::iso_now();
        let inserted = wrote.map_err(|e| e.to_string()).and_then(|()| {
            db.lock()
                .unwrap()
                .execute(
                    "INSERT INTO emoji_jobs (job_id, name, status, raw_s3_key, raw_content_type, raw_bytes, uploaded_by_server_user_id, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?, ?)",
                    rusqlite::params![id, name, key, mime, data.len() as i64, p.server_user_id, now, now],
                )
                .map_err(|e| e.to_string())
        });
        match inserted {
            Ok(_) => jobs.push(json!({ "ok": true, "job_id": id, "name": name, "status": "queued" })),
            Err(e) => {
                eprintln!("[EmojiStage] Failed to stage emoji: {name} {e}");
                jobs.push(json!({ "ok": false, "name": name, "error": "stage_failed", "message": "Failed to stage emoji." }));
            }
        }
    }
    crate::emoji_queue::announce(state);
    json(StatusCode::ACCEPTED, &json!({ "jobs": jobs }))
}

fn queue(state: &State, auth: Option<&str>, host: &str, query: Option<&str>) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let db = db.lock().unwrap();
    let p = match crate::api::bearer(state, &db, auth, host) {
        Ok(p) => p,
        Err(res) => return res,
    };
    if let Err(res) = crate::api::may(&db, &p, "manage_emojis") {
        return res;
    }
    let q = crate::uploads::query(query);
    let limit = match q.get("limit") {
        Some(Some(v)) => crate::polls::js_number(&Value::String(v.clone())),
        _ => 150.0,
    };
    let limit = if limit.is_finite() { limit } else { 150.0 };
    match crate::emoji_queue::jobs(&db, limit) {
        Ok(jobs) => {
            let mut res = json(StatusCode::OK, &json!({ "jobs": jobs }));
            res.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
            res.headers_mut().insert("pragma", HeaderValue::from_static("no-cache"));
            res
        }
        Err(e) => failed(e),
    }
}

async fn upload(state: &State, req: Request<Incoming>, stage: bool) -> Res {
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let (auth, host) = (header("authorization"), header("host").unwrap_or("unknown".into()));
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let checked = (|| {
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, auth.as_deref(), &host) {
            Ok(p) => p,
            Err(res) => return Err(res),
        };
        if let Err(res) = crate::api::may(&db, &p, "manage_emojis") {
            return Err(res);
        }
        let cfg = crate::db::members::server_config(&db).ok().flatten();
        if let Some(res) = crate::upload_post::refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode), 0).unwrap_or(None) {
            return Err(res);
        }
        let max: Option<i64> = db.query_row("SELECT emoji_max_bytes FROM server_config WHERE id = 'config'", [], |r| r.get(0)).ok().flatten();
        Ok((p, max.unwrap_or(DEFAULT_MAX)))
    })();
    let (p, max) = match checked {
        Ok(v) => v,
        Err(res) => return crate::upload_post::unread(req, res),
    };
    let form = match crate::upload_post::read_fields_within(req, max, Some(REQUEST_MAX), &[("file", Some(1)), ("files", None)]).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    if let Some(res) = crate::upload_post::over_quota(state, &form) {
        return res;
    }
    if stage { stage_all(state, &p, &form, max).await } else { store_all(state, &p, &form, max).await }
}

async fn collect_off_thread(form: &crate::upload_post::Form, max: i64, staging: bool) -> Result<(Vec<(Vec<u8>, String, String)>, bool), Res> {
    let form = crate::upload_post::Form { files: form.files.clone(), fields: form.fields.clone() };
    tokio::task::spawn_blocking(move || collect(&form, max, staging)).await.unwrap_or_else(|e| Err(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string())))
}

fn collect(form: &crate::upload_post::Form, max: i64, staging: bool) -> Result<(Vec<(Vec<u8>, String, String)>, bool), Res> {
    let files: Vec<&crate::upload_post::Upload> = form.files.iter().filter(|f| f.field == "file").chain(form.files.iter().filter(|f| f.field == "files")).collect();
    let batch = form.files.iter().any(|f| f.field == "files");
    if files.is_empty() {
        return Err(error(StatusCode::BAD_REQUEST, "file_required", "At least one image file is required."));
    }
    let mut names: Vec<String> = Vec::new();
    if let Some(raw) = form.text("names") {
        match serde_json::from_str::<Value>(raw) {
            Ok(Value::Array(list)) => names = list.iter().map(|n| n.as_str().map(|s| crate::js::trim(s).to_string()).unwrap_or_default()).collect(),
            Ok(_) => {}
            Err(_) => return Err(error(StatusCode::BAD_REQUEST, "invalid_names", "names must be a JSON array of strings.")),
        }
    } else if let Some(n) = form.text("name") {
        names = vec![crate::js::trim(n).to_string()];
    }
    let mut entries: Vec<(Vec<u8>, String, String)> = Vec::new();
    let mut index = 0;
    let (mut room, mut slots) = (UNZIPPED_MAX, UNZIPPED_ENTRIES_MAX);
    for f in files {
        let zip = matches!(f.mime.as_str(), "application/zip" | "application/x-zip" | "application/x-zip-compressed") || f.name.to_lowercase().ends_with(".zip");
        if zip {
            let unpacked = std::fs::read(&**f.path).ok().and_then(|b| crate::zip::unzip_capped(&b, room, slots));
            match unpacked {
                None => eprintln!("[EmojiUpload] Failed to extract zip: {}", f.name),
                Some(list) => {
                    slots = slots.saturating_sub(list.len() as u64);
                    room = room.saturating_sub(list.iter().map(|(_, d)| d.len() as u64).sum());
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
        } else if f.mime.starts_with("image/") || (takes_video() && matches!(f.mime.as_str(), "video/webm" | "video/mp4")) {
            if f.size as i64 > max || (staging && f.size == 0) {
                index += 1;
                continue;
            }
            let Ok(data) = std::fs::read(&**f.path) else { continue };
            let fallback = if f.name.is_empty() { format!("emoji_{index}") } else { f.name.clone() };
            let name = names.get(index).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| derive_name(&fallback));
            entries.push((data, if f.mime.is_empty() { "image/png".into() } else { f.mime.clone() }, name));
            index += 1;
        } else {
            index += 1;
        }
    }
    if entries.is_empty() {
        return Err(error(StatusCode::BAD_REQUEST, "no_valid_files", "No valid image files found."));
    }
    Ok((entries, batch))
}

pub(crate) async fn process(state: &State, bytes: &[u8], mime: &str) -> Result<(Vec<u8>, String, String), String> {
    if crate::upload_post::worker_clears() {
        return crate::upload_post::reencode(state, bytes, mime, "emojis").await;
    }
    let (bytes, mime) = (bytes.to_vec(), mime.to_string());
    tokio::task::spawn_blocking(move || crate::picture::cut_emoji(&bytes, &mime)).await.map_err(|e| e.to_string())?
}

// The picture it replaces goes last, so a new one that can't be kept leaves the old in place.
pub(crate) fn keep(state: &State, name: &str, by: &str, body: &[u8], mime: &str, ext: &str) -> Result<String, String> {
    let db = state.db.as_ref().ok_or("no database")?.lock().unwrap();
    let old: Option<String> = db.query_row("SELECT s3_key FROM emojis WHERE name = ?", [name], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    let id = crate::db::members::random_uuid();
    let key = format!("emojis/{name}.{ext}");
    crate::upload_post::put_bytes(&state.cfg.data_dir, &key, body, mime).map_err(|e| e.to_string())?;
    db.execute(
        "INSERT OR REPLACE INTO emojis (name, file_id, s3_key, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, ?)",
        rusqlite::params![name, id, key, by, crate::time::iso_now()],
    )
    .map_err(|e| e.to_string())?;
    // A renamed emoji keeps the key of its first name.
    if let Some(old) = old
        && db.query_row("SELECT 1 FROM emojis WHERE s3_key = ?", [&old], |_| Ok(())).optional().is_ok_and(|used| used.is_none())
        && let Err(e) = crate::storage::remove(&state.cfg.data_dir, &old)
    {
        eprintln!("S3 delete failed {e}");
    }
    Ok(id)
}

async fn store_all(state: &State, p: &crate::auth::tokens::TokenPayload, form: &crate::upload_post::Form, max: i64) -> Res {
    if let Some(db) = &state.db
        && let Err(res) = crate::api::may(&db.lock().unwrap(), p, "manage_emojis")
    {
        return res;
    }
    let (entries, batch) = match collect_off_thread(form, max, false).await {
        Ok(v) => v,
        Err(res) => return res,
    };
    let mut results: Vec<Value> = Vec::new();
    for (data, mime, name) in entries {
        if !valid_name(&name) {
            results.push(json!({ "name": name, "ok": false, "error": "invalid_name", "message": "Invalid emoji name." }));
            continue;
        }
        let processed = process(state, &data, &mime.to_lowercase()).await;
        let stored = processed.and_then(|(body, mime, ext)| keep(state, &name, &p.server_user_id, &body, &mime, &ext));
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

pub(crate) async fn route(state: &State, req: Request<Incoming>, rest: &str, ip: &str) -> Res {
    let trimmed = rest.trim_end_matches('/').to_ascii_lowercase();
    if req.method() == Method::POST && matches!(trimmed.as_str(), "" | "/stage") {
        return upload(state, req, trimmed == "/stage").await;
    }
    if matches!(*req.method(), Method::GET | Method::HEAD) && trimmed == "/queue" {
        let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok());
        return queue(state, header("authorization"), header("host").unwrap_or("unknown"), req.uri().query());
    }
    let (parts, body) = req.into_parts();
    let header = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let host = header("host").unwrap_or("unknown".into());
    let segments: Vec<String> = rest.trim_start_matches('/').trim_end_matches('/').split('/').filter(|s| !s.is_empty()).map(crate::http::percent_decode).collect();
    let cannot = || crate::http::cannot(&parts.method, &format!("/api/emojis{rest}"));
    let get = matches!(parts.method, Method::GET | Method::HEAD);
    if get && segments.len() >= 2 && matches!(segments[0].as_str(), "bttv" | "emojigg") {
        let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
        let allowed = {
            let db = db.lock().unwrap();
            crate::api::bearer(state, &db, header("authorization").as_deref(), &host).and_then(|p| crate::api::may(&db, &p, "manage_emojis"))
        };
        if let Err(res) = allowed {
            return res;
        }
        if let Some(res) = crate::emoji_imports::get(state, &segments, parts.uri.query()).await {
            return res;
        }
    }
    if parts.method == Method::POST && segments.len() == 2 && segments[0] == "bttv" && segments[1] == "import" {
        return crate::emoji_imports::bttv_import(state, &parts.headers, body).await;
    }
    match (get, &parts.method, segments.as_slice()) {
        (true, _, []) => return list(state),
        (true, _, [img, name]) if img.eq_ignore_ascii_case("img") => return image(state, name, &parts.headers).await,
        (true, _, [ext]) if ext.eq_ignore_ascii_case("external") => return crate::external_emoji::get(state, parts.uri.query(), &host, ip).await,
        (_, &Method::PATCH, [_]) | (_, &Method::DELETE, [_]) => {}
        _ => return cannot(),
    }
    let name = segments[0].clone();
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let allowed = {
        let db = db.lock().unwrap();
        crate::api::bearer(state, &db, header("authorization").as_deref(), &host).and_then(|p| crate::api::may(&db, &p, "manage_emojis"))
    };
    if let Err(res) = allowed {
        return crate::upload_post::unread(Request::from_parts(parts, body), res);
    }
    if parts.method == Method::PATCH {
        let body = match crate::json_body::read(&parts.headers, body, 100 * 1024).await {
            Ok(v) => v,
            Err(res) => return res,
        };
        let new = body.get("name").and_then(Value::as_str).map(|n| crate::js::trim(n).to_string()).unwrap_or_default();
        if new.is_empty() || !valid_name(&new) {
            return json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_name", "message": "Name must be 2-32 letters (case-sensitive), numbers, or underscores." }));
        }
        let db = db.lock().unwrap();
        let exists = |n: &str| db.query_row("SELECT 1 FROM emojis WHERE name = ?", [n], |_| Ok(())).map(|()| true).or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(false) } else { Err(e) });
        match (exists(&name), exists(&new)) {
            (Err(e), _) | (_, Err(e)) => return failed(e),
            (Ok(false), _) => return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found", "message": format!("Emoji :{name}: not found.") })),
            _ if new == name => return json(StatusCode::OK, &json!({ "ok": true, "name": new })),
            (Ok(true), Ok(true)) => return json(StatusCode::CONFLICT, &json!({ "error": "emoji_exists", "message": format!("\":{new}:\" already exists.") })),
            (Ok(true), Ok(false)) => {}
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_server_that_keeps_its_emojis_refuses_other_servers_but_not_browsers() {
        let dir = std::env::temp_dir().join(format!("gryt-server-keep-emojis-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        crate::db::members::create_server_config_if_not_exists(&db, crate::time::now_ms()).unwrap();
        db.execute("INSERT INTO emojis (name, file_id, s3_key, uploaded_by_server_user_id, created_at) VALUES ('kek', 'f1', 'emojis/kek.png', 'u1', '2026-12-23T00:00:00.000Z')", []).unwrap();
        let cfg = crate::Config::from_map(&[("JWT_SECRET".to_string(), "s".repeat(64))].into_iter().collect());
        let state = State::new(cfg, Some(db));
        let agent = |ua: &str| [(hyper::header::USER_AGENT, HeaderValue::from_str(ua).unwrap())].into_iter().collect::<hyper::HeaderMap>();
        let (bot, browser) = (agent("Mozilla/5.0 (compatible; GrytBot/1.0; +https://gryt.chat)"), agent("Mozilla/5.0 (Windows NT 10.0)"));
        assert_ne!(image(&state, "kek", &bot).await.status(), StatusCode::FORBIDDEN);
        state.db.as_ref().unwrap().lock().unwrap().execute("UPDATE server_config SET keep_emojis = 1", []).unwrap();
        assert_eq!(image(&state, "kek", &bot).await.status(), StatusCode::FORBIDDEN);
        assert_ne!(image(&state, "kek", &browser).await.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn a_replaced_picture_goes_only_once_the_new_one_is_kept() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let mut cfg = crate::Config::from_map(&Default::default());
        cfg.data_dir = dir.clone();
        let state = State::new(cfg, Some(crate::db::open(&dir).unwrap()));
        let there = |key: &str| crate::storage::path(&dir, key).exists();
        keep(&state, "kek", "u1", b"a", "image/png", "png").unwrap();
        std::fs::create_dir_all(crate::storage::path(&dir, "emojis/kek.avif")).unwrap();
        assert!(keep(&state, "kek", "u1", b"b", "image/avif", "avif").is_err());
        assert!(there("emojis/kek.png"));
        keep(&state, "kek", "u1", b"b", "image/webp", "webp").unwrap();
        assert!(!there("emojis/kek.png") && there("emojis/kek.webp"));
        keep(&state, "kek", "u1", b"c", "image/webp", "webp").unwrap();
        assert!(there("emojis/kek.webp"));
        drop(state);
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn stored_zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
        let (mut out, mut cd) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let (n, len, off) = (name.len() as u16, data.len() as u32, out.len() as u32);
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([0u8; 14]);
            out.extend([len.to_le_bytes(), len.to_le_bytes()].concat());
            out.extend(n.to_le_bytes());
            out.extend([0u8; 2]);
            out.extend(name.as_bytes());
            out.extend(data);
            cd.extend(0x0201_4b50u32.to_le_bytes());
            cd.extend([0u8; 16]);
            cd.extend([len.to_le_bytes(), len.to_le_bytes()].concat());
            cd.extend(n.to_le_bytes());
            cd.extend([0u8; 12]);
            cd.extend(off.to_le_bytes());
            cd.extend(name.as_bytes());
        }
        let (count, size, at) = (files.len() as u16, cd.len() as u32, out.len() as u32);
        out.extend(cd);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 4]);
        out.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
        out.extend([size.to_le_bytes(), at.to_le_bytes()].concat());
        out.extend([0u8; 2]);
        out
    }

    #[test]
    fn zips_in_one_upload_share_one_budget_of_entries() {
        let upload = |from: usize| {
            let files: Vec<(String, Vec<u8>)> = (from..from + 600).map(|i| (format!("e{i}.png"), b"x".to_vec())).collect();
            let path = std::sync::Arc::new(crate::upload_post::TempFile::new());
            std::fs::write(&**path, stored_zip(&files)).unwrap();
            crate::upload_post::Upload { field: "files".into(), path, size: 0, mime: "application/zip".into(), name: "pack.zip".into() }
        };
        let form = crate::upload_post::Form { files: vec![upload(0), upload(600)], fields: Vec::new() };
        let Ok((entries, _)) = collect(&form, DEFAULT_MAX, true) else { panic!("expected entries") };
        assert_eq!(entries.len(), 600);
        assert_eq!(entries[0].2, "e0");
    }
}
