use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use rusqlite::Connection;
use serde_json::json;

use crate::http::{Res, State, json};
use crate::upload_post::{Verdict, error, megabytes, over_quota, read_form, refused_for_storage, settle_quarantine};

const DEFAULT_AVATAR_MAX: i64 = 8 * 1024 * 1024;
const DEFAULT_UPLOAD_MAX: i64 = 25 * 1024 * 1024;
pub(crate) const VIDEO_TYPES: [&str; 3] = ["video/mp4", "video/webm", "video/quicktime"];

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Purpose {
    Avatar,
    Banner,
    Group,
    Webhook,
}

impl Purpose {
    fn permission(self) -> &'static str {
        match self {
            Purpose::Avatar => "upload_avatar_image",
            Purpose::Banner => "upload_banner_image",
            Purpose::Group => "send_direct_messages",
            Purpose::Webhook => "manage_webhooks",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Purpose::Avatar => "Avatar",
            Purpose::Group => "Group picture",
            Purpose::Webhook => "Webhook avatar",
            Purpose::Banner => "Banner",
        }
    }

    fn word(self) -> &'static str {
        if self == Purpose::Avatar { "avatar" } else { "banner" }
    }
}

static PENDING: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn emit_to_member(state: &State, sid: &str, event: &str, payload: serde_json::Value) {
    let ids: Vec<String> = state.clients.lock().unwrap().iter().filter(|(_, c)| c.server_user_id.as_deref() == Some(sid)).map(|(id, _)| id.clone()).collect();
    let sockets: Vec<_> = ids.iter().filter_map(|id| state.sockets.lock().unwrap().get(id).cloned()).collect();
    for s in sockets {
        s.emit(event, payload.clone());
    }
}

fn remember_selection(purpose: Purpose, sid: &str, id: Option<&str>) {
    if !matches!(purpose, Purpose::Avatar | Purpose::Banner) {
        return;
    }
    let slot = format!("{}:{sid}", purpose.word());
    let mut guard = PENDING.lock().unwrap();
    let pending = guard.get_or_insert_default();
    if let Some(id) = id {
        pending.insert(slot, id.to_string());
    } else {
        pending.remove(&slot);
    }
}

async fn apply_when_settled(state: Arc<State>, purpose: Purpose, sid: String, id: String) {
    let slot = format!("{}:{sid}", purpose.word());
    let verdict = settle_quarantine(&state, &id).await;
    let Some(db) = &state.db else { return };
    let applied = {
        let db = db.lock().unwrap();
        let mut pending = PENDING.lock().unwrap();
        let pending = pending.get_or_insert_default();
        if pending.get(&slot) != Some(&id) {
            drop(crate::media::delete_unreferenced(&db, &state.cfg.data_dir, std::slice::from_ref(&id)));
            return;
        }
        pending.remove(&slot);
        apply(&state, &db, purpose, &sid, &id, verdict)
    };
    match applied {
        Ok(true) => crate::members::broadcast_member_list(&state),
        Ok(false) => {}
        Err(e) => eprintln!("[uploads] Could not apply {} {id} {e}", purpose.word()),
    }
}

fn apply(state: &State, db: &Connection, purpose: Purpose, sid: &str, id: &str, verdict: Verdict) -> rusqlite::Result<bool> {
    if verdict != Verdict::Ready {
        if verdict == Verdict::Refused {
            crate::media::delete_unreferenced(db, &state.cfg.data_dir, &[id.to_string()])?;
            emit_to_member(state, sid, "profile:media-refused", json!({ "purpose": purpose.word(), "fileId": id }));
        }
        eprintln!("[uploads] {} {id} not applied: {}", purpose.word(), if verdict == Verdict::Refused { "refused" } else { "timeout" });
        return Ok(false);
    }
    if purpose == Purpose::Avatar {
        db.execute("UPDATE users SET avatar_file_id = ? WHERE server_user_id = ?", [id, sid])?;
    } else {
        let previous = crate::db::members::user_by_server_id(db, sid)?.and_then(|u| u.banner_file_id);
        db.execute("UPDATE users SET banner_file_id = ? WHERE server_user_id = ?", [id, sid])?;
        if let Some(prev) = previous.filter(|p| p != id) {
            crate::media::delete_unreferenced(db, &state.cfg.data_dir, &[prev])?;
        }
    }
    Ok(true)
}

pub(crate) fn quarantine(state: &State, db: &Connection, purpose: Purpose, bytes: &[u8], mime: &str, name: Option<&str>, sid: &str) -> std::io::Result<String> {
    let id = crate::db::members::random_uuid();
    let key = format!("quarantine/{}/{id}", if purpose == Purpose::Banner { "banners" } else { "avatars" });
    stage(&state.cfg.data_dir, &key, bytes, mime, || {
        insert_job(db, &id, &key, bytes.len(), mime, name, sid)
    })?;
    Ok(id)
}

fn stage(dir: &std::path::Path, key: &str, bytes: &[u8], mime: &str, record: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    let result = crate::upload_post::put_bytes(dir, key, bytes, mime).and_then(|_| record());
    if result.is_err() && let Err(e) = crate::storage::remove(dir, key) {
        eprintln!("Could not clean up failed upload: {e}");
    }
    result
}

fn insert_job(db: &Connection, id: &str, key: &str, size: usize, mime: &str, name: Option<&str>, sid: &str) -> std::io::Result<()> {
    let now = crate::time::iso_now();
    let sql = |e: rusqlite::Error| std::io::Error::other(e.to_string());
    let tx = db.unchecked_transaction().map_err(sql)?;
    tx.execute(
        "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, NULL, NULL, NULL, NULL, ?, NULL, ?, ?)",
        rusqlite::params![id, key, mime, size as i64, name, sid, now],
    )
    .map_err(sql)?;
    tx.execute(
        "INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)",
        rusqlite::params![crate::db::members::random_uuid(), id, key, mime, size as i64, now, now],
    )
    .map_err(sql)?;
    tx.commit().map_err(sql)
}

fn store_svg(state: &State, db: &crate::lock::Mutex<Connection>, purpose: Purpose, sid: &str, path: &std::path::Path, name: &str) -> Res {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()),
    };
    let (svg, width, height) = match crate::svg_sanitize::sanitize(&bytes) {
        crate::svg_sanitize::Svg::Clean { svg, width, height } => (svg, width, height),
        crate::svg_sanitize::Svg::Refused(reason) => return error(StatusCode::BAD_REQUEST, "invalid_file", &reason),
        crate::svg_sanitize::Svg::Broken(m) => return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &m),
    };
    let id = crate::db::members::random_uuid();
    let key = format!("avatars/{id}.svg");
    let stored = stage(&state.cfg.data_dir, &key, svg.as_bytes(), "image/svg+xml", || {
        let db = db.lock().unwrap();
        let tx = db.unchecked_transaction().map_err(std::io::Error::other)?;
        tx.execute(
            "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, 'image/svg+xml', ?, ?, ?, NULL, NULL, ?, NULL, ?, ?)",
            rusqlite::params![id, key, svg.len() as i64, width, height, Some(name).filter(|n| !n.is_empty()), sid, crate::time::iso_now()],
        )
        .and_then(|_| if purpose == Purpose::Avatar { tx.execute("UPDATE users SET avatar_file_id = ? WHERE server_user_id = ?", [&id, sid]) } else { Ok(0) }).map_err(std::io::Error::other)?;
        tx.commit().map_err(std::io::Error::other)?;
        remember_selection(purpose, sid, None);
        Ok(())
    });
    if let Err(e) = stored {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
    }
    json(StatusCode::OK, &json!({ "fileId": id, "processing": false }))
}

fn store(state: &Arc<State>, purpose: Purpose, sid: &str, file: &crate::upload_post::Upload) -> Result<Res, (Vec<u8>, i64)> {
    let crate::upload_post::Upload { path, size, mime, name, .. } = file;
    let lower = mime.to_lowercase();
    let video = VIDEO_TYPES.contains(&lower.as_str()) && matches!(purpose, Purpose::Avatar | Purpose::Banner);
    if video && !crate::upload_post::VIDEO.load(Ordering::Relaxed) {
        return Ok(error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "video_unsupported", "This server can't take a video here. Use a picture instead."));
    }
    if !video && !mime.starts_with("image/") {
        return Ok(error(StatusCode::BAD_REQUEST, "invalid_file", "Only image files are allowed"));
    }
    if crate::storage::disabled() {
        return Ok(error(StatusCode::SERVICE_UNAVAILABLE, "s3_disabled", "File uploads are turned off on this server. Let whoever runs it know if you need them."));
    }
    let Some(db) = &state.db else { return Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error")) };
    let cfg = crate::db::members::server_config(&db.lock().unwrap()).ok().flatten();
    if video && cfg.as_ref().is_some_and(|c| !c.video_profiles_enabled) {
        return Ok(error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "video_disabled", "This server's owner has turned off video avatars and banners. Use a picture instead."));
    }
    let max = if video { cfg.as_ref().and_then(|c| c.upload_max_bytes).unwrap_or(DEFAULT_UPLOAD_MAX) } else { cfg.as_ref().and_then(|c| c.avatar_max_bytes).unwrap_or(DEFAULT_AVATAR_MAX) };
    if max > 0 && *size as i64 > max {
        return Ok(error(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large", &format!("{} too large. Max {}MB.", purpose.what(), megabytes(max))));
    }
    if lower == "image/svg+xml" {
        if purpose == Purpose::Banner {
            return Ok(error(StatusCode::BAD_REQUEST, "invalid_file", "A banner can't be an SVG."));
        }
        return Ok(store_svg(state, db, purpose, sid, path, name));
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string())),
    };
    if !video && !crate::upload_post::worker_clears() {
        return Err((bytes, max));
    }
    let stored_mime = if mime.is_empty() { "application/octet-stream".to_string() } else { lower };
    let id = crate::db::members::random_uuid();
    let key = format!("quarantine/{}/{id}", if purpose == Purpose::Banner { "banners" } else { "avatars" });
    let staged = stage(&state.cfg.data_dir, &key, &bytes, &stored_mime, || {
        let db = db.lock().unwrap();
        insert_job(&db, &id, &key, bytes.len(), &stored_mime, Some(name.as_str()).filter(|n| !n.is_empty()), sid)?;
        remember_selection(purpose, sid, Some(&id));
        Ok(())
    });
    if let Err(e) = staged {
        return Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()));
    }
    Ok(match purpose {
        Purpose::Avatar | Purpose::Banner => {
            tokio::spawn(apply_when_settled(state.clone(), purpose, sid.to_string(), id.clone()));
            let field = if purpose == Purpose::Avatar { "avatarFileId" } else { "bannerFileId" };
            json(StatusCode::CREATED, &json!({ field: id, "processing": true }))
        }
        _ => json(StatusCode::CREATED, &json!({ "fileId": id, "processing": true })),
    })
}

async fn store_here(state: &Arc<State>, purpose: Purpose, sid: &str, bytes: Vec<u8>, mime: String, name: Option<&str>, max: i64) -> Res {
    let (bx, prefix) = if purpose == Purpose::Banner { (crate::picture::BANNER_BOX, "banners") } else { (crate::picture::AVATAR_BOX, "avatars") };
    let (bytes, cut) = match tokio::task::spawn_blocking(move || {
        let cut = crate::picture::cut_avatar(&bytes, &mime, bx, prefix, max);
        (bytes, cut)
    })
    .await
    {
        Ok((b, Ok(cut))) => (b, cut),
        Ok((_, Err(message))) => return error(StatusCode::BAD_REQUEST, "invalid_file", &message),
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()),
    };
    let processing = cut.processing.is_some();
    let Some(db) = &state.db else { return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
    let id = {
        let db = db.lock().unwrap();
        let id = match crate::picture::save_avatar(state, &db, cut, bx, prefix, name, sid, purpose.what(), &bytes) {
            Ok(id) => id,
            Err(message) => return error(StatusCode::BAD_GATEWAY, "s3_error", &message),
        };
        let applied = match purpose {
            _ if processing && matches!(purpose, Purpose::Avatar | Purpose::Banner) => Ok(()),
            Purpose::Avatar => db.execute("UPDATE users SET avatar_file_id = ? WHERE server_user_id = ?", [&id, sid]).map(drop),
            Purpose::Banner => (|| {
                let previous = crate::db::members::user_by_server_id(&db, sid)?.and_then(|u| u.banner_file_id);
                db.execute("UPDATE users SET banner_file_id = ? WHERE server_user_id = ?", [&id, sid])?;
                match previous.filter(|p| *p != id) {
                    Some(prev) => crate::media::delete_unreferenced(&db, &state.cfg.data_dir, &[prev]).map(drop),
                    None => Ok(()),
                }
            })(),
            _ => Ok(()),
        };
        if let Err(e) = applied {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
        }
        remember_selection(purpose, sid, processing.then_some(id.as_str()));
        id
    };
    match purpose {
        Purpose::Avatar | Purpose::Banner if processing => {
            tokio::spawn(apply_when_settled(state.clone(), purpose, sid.to_string(), id.clone()));
            let field = if purpose == Purpose::Avatar { "avatarFileId" } else { "bannerFileId" };
            json(StatusCode::CREATED, &json!({ field: id, "processing": true }))
        }
        Purpose::Avatar => json(StatusCode::CREATED, &json!({ "avatarFileId": id, "processing": false })),
        Purpose::Banner => json(StatusCode::CREATED, &json!({ "bannerFileId": id, "processing": false })),
        _ => json(StatusCode::CREATED, &json!({ "fileId": id, "processing": processing })),
    }
}

pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String, purpose: Purpose) -> Res {
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let checked = {
        let Some(db) = &state.db else { return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
        let db = db.lock().unwrap();
        (|| {
            let p = crate::api::bearer(&state, &db, auth.as_deref(), &host)?;
            crate::api::may(&db, &p, purpose.permission())?;
            let cfg = crate::db::members::server_config(&db).ok().flatten();
            if let Some(res) = refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode), 0).unwrap_or(None) {
                return Err(res);
            }
            let avatar = cfg.as_ref().and_then(|c| c.avatar_max_bytes).unwrap_or(DEFAULT_AVATAR_MAX);
            let upload = cfg.as_ref().and_then(|c| c.upload_max_bytes).unwrap_or(DEFAULT_UPLOAD_MAX);
            let max = if crate::upload_post::VIDEO.load(Ordering::Relaxed) && avatar > 0 && upload > 0 { avatar.max(upload) } else { avatar };
            Ok((p, max))
        })()
    };
    let (p, max) = match checked {
        Ok(v) => v,
        Err(res) => return crate::upload_post::unread(req, res),
    };
    let form = match read_form(req, max).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    let Some(file) = form.file() else { return error(StatusCode::BAD_REQUEST, "file_required", "file is required") };
    if let Some(res) = over_quota(&state, &form) {
        form.discard().await;
        return res;
    }
    let work = state.clone();
    let sid = p.server_user_id.clone();
    let upload = file.clone();
    let stored = tokio::task::spawn_blocking(move || store(&work, purpose, &sid, &upload)).await;
    let res = match stored.unwrap_or_else(|e| Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()))) {
        Ok(res) => res,
        Err((bytes, max)) => store_here(&state, purpose, &p.server_user_id, bytes, file.mime.clone(), Some(file.name.as_str()).filter(|n| !n.is_empty()), max).await,
    };
    form.discard().await;
    res
}

#[test]
fn a_refused_job_removes_the_file_metadata_and_database_row() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("db/schema.sql")).unwrap();
    db.execute_batch("CREATE TRIGGER refuse BEFORE INSERT ON image_jobs BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
    let key = "quarantine/avatars/test";
    let result = stage(&dir, key, b"test", "image/png", || {
        insert_job(&db, "id", key, 4, "image/png", None, "member")
    });
    assert!(result.unwrap_err().to_string().contains("refused"));
    assert_eq!(db.query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    let path = crate::storage::path(&dir, key);
    assert!(!path.exists());
    assert!(!path.with_extension("meta").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn direct_avatar_invalidates_an_older_job_without_affecting_the_banner() {
    let sid = crate::db::members::random_uuid();
    remember_selection(Purpose::Avatar, &sid, Some("old"));
    remember_selection(Purpose::Banner, &sid, Some("banner"));
    remember_selection(Purpose::Avatar, &sid, None);
    {
        let guard = PENDING.lock().unwrap();
        let pending = guard.as_ref().unwrap();
        assert!(!pending.contains_key(&format!("avatar:{sid}")));
        assert_eq!(pending[&format!("banner:{sid}")], "banner");
    }
    remember_selection(Purpose::Banner, &sid, None);
}
