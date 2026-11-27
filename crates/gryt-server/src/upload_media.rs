//! The picture routes in `routes/uploads.ts`: avatar, banner, group picture and webhook avatar.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use rusqlite::Connection;
use serde_json::json;

use crate::http::{Res, State, json};
use crate::upload_post::{Verdict, error, megabytes, read_form, refused_for_storage, settle_quarantine};

const DEFAULT_AVATAR_MAX: i64 = 8 * 1024 * 1024;
const DEFAULT_UPLOAD_MAX: i64 = 25 * 1024 * 1024;
const VIDEO_TYPES: [&str; 3] = ["video/mp4", "video/webm", "video/quicktime"];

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

/// The newest pending avatar and banner per member, so an older one settling late is dropped.
static PENDING: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn emit_to_member(state: &State, sid: &str, event: &str, payload: serde_json::Value) {
    let ids: Vec<String> = state.clients.lock().unwrap().iter().filter(|(_, c)| c.server_user_id.as_deref() == Some(sid)).map(|(id, _)| id.clone()).collect();
    let sockets: Vec<_> = ids.iter().filter_map(|id| state.sockets.lock().unwrap().get(id).cloned()).collect();
    for s in sockets {
        s.emit(event, payload.clone());
    }
}

/// `applyWhenSettled`: the picture becomes theirs only once the worker has written it out.
async fn apply_when_settled(state: Arc<State>, purpose: Purpose, sid: String, id: String) {
    let slot = format!("{}:{sid}", purpose.word());
    PENDING.lock().unwrap().get_or_insert_default().insert(slot.clone(), id.clone());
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

/// `quarantineUpload`: stored as sent, out of reach of every route, for the worker to write out.
pub(crate) fn quarantine(state: &State, db: &Connection, purpose: Purpose, bytes: &[u8], mime: &str, name: Option<&str>, sid: &str) -> std::io::Result<String> {
    let id = crate::db::members::random_uuid();
    let key = format!("quarantine/{}/{id}", if purpose == Purpose::Banner { "banners" } else { "avatars" });
    let to = crate::storage::path(&state.cfg.data_dir, &key);
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&to, bytes)?;
    let mut meta = to.into_os_string();
    meta.push(".meta");
    std::fs::write(meta, json!({ "contentType": mime }).to_string())?;
    let now = crate::time::iso_now();
    let sql = |e: rusqlite::Error| std::io::Error::other(e.to_string());
    db.execute(
        "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, NULL, NULL, NULL, NULL, ?, NULL, ?, ?)",
        rusqlite::params![id, key, mime, bytes.len() as i64, name, sid, now],
    )
    .map_err(sql)?;
    db.execute(
        "INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)",
        rusqlite::params![crate::db::members::random_uuid(), id, key, mime, bytes.len() as i64, now, now],
    )
    .map_err(sql)?;
    Ok(id)
}

/// SVG never reaches the worker: stored as the sanitised vector, with no thumbnail.
fn store_svg(state: &State, db: &Connection, purpose: Purpose, sid: &str, path: &std::path::Path, name: &str) -> Res {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()),
    };
    let (svg, width, height) = match crate::svg_sanitize::sanitize(&bytes) {
        crate::svg_sanitize::Svg::Clean { svg, width, height } => (svg, width, height),
        crate::svg_sanitize::Svg::Refused(reason) => return error(StatusCode::BAD_REQUEST, "invalid_file", &reason),
        crate::svg_sanitize::Svg::Broken(m) => return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", m),
    };
    let id = crate::db::members::random_uuid();
    let key = format!("avatars/{id}.svg");
    if let Err(e) = crate::upload_post::put_bytes(&state.cfg.data_dir, &key, svg.as_bytes(), "image/svg+xml") {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
    }
    let stored = db
        .execute(
            "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, 'image/svg+xml', ?, ?, ?, NULL, NULL, ?, NULL, ?, ?)",
            rusqlite::params![id, key, svg.len() as i64, width, height, Some(name).filter(|n| !n.is_empty()), sid, crate::time::iso_now()],
        )
        .and_then(|_| if purpose == Purpose::Avatar { db.execute("UPDATE users SET avatar_file_id = ? WHERE server_user_id = ?", [&id, sid]) } else { Ok(0) });
    if let Err(e) = stored {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
    }
    // TS answers 200 and `fileId` here, where a raster avatar gets 201 and `avatarFileId`. GRYT-2365.
    json(StatusCode::OK, &json!({ "fileId": id, "processing": false }))
}

/// `storeAvatarImage`, after the form is read. Err is a raster picture with no worker, and its limit.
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
    let db = db.lock().unwrap();
    let cfg = crate::db::members::server_config(&db).ok().flatten();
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
        return Ok(store_svg(state, &db, purpose, sid, path, name));
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string())),
    };
    if !video && !crate::upload_post::worker_clears() {
        return Err((bytes, max));
    }
    let stored_mime = if mime.is_empty() { "application/octet-stream".to_string() } else { lower };
    let id = match quarantine(state, &db, purpose, &bytes, &stored_mime, Some(name.as_str()).filter(|n| !n.is_empty()), sid) {
        Ok(id) => id,
        Err(e) => return Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string())),
    };
    Ok(match purpose {
        Purpose::Avatar | Purpose::Banner => {
            tokio::spawn(apply_when_settled(state.clone(), purpose, sid.to_string(), id.clone()));
            let field = if purpose == Purpose::Avatar { "avatarFileId" } else { "bannerFileId" };
            json(StatusCode::CREATED, &json!({ field: id, "processing": true }))
        }
        _ => json(StatusCode::CREATED, &json!({ "fileId": id, "processing": true })),
    })
}

/// `storeAvatarPicture` and what the route does after it, for a server with no worker.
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

/// The route: token and permission, the storage check, the form held to the picture limit.
pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String, purpose: Purpose) -> Res {
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let checked = {
        let Some(db) = &state.db else { return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
        let db = db.lock().unwrap();
        (|| {
            let p = crate::api::bearer(&state, &db, auth.as_deref(), &host)?;
            crate::api::may(&db, &p, purpose.permission())?;
            let cfg = crate::db::members::server_config(&db).ok().flatten();
            if let Some(res) = refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode)).unwrap_or(None) {
                return Err(res);
            }
            let avatar = cfg.as_ref().and_then(|c| c.avatar_max_bytes).unwrap_or(DEFAULT_AVATAR_MAX);
            let upload = cfg.as_ref().and_then(|c| c.upload_max_bytes).unwrap_or(DEFAULT_UPLOAD_MAX);
            // A video follows the upload limit; a picture is held to the avatar one later.
            let max = if crate::upload_post::VIDEO.load(Ordering::Relaxed) && avatar > 0 && upload > 0 { avatar.max(upload) } else { avatar };
            Ok((p, max))
        })()
    };
    let (p, max) = match checked {
        Ok(v) => v,
        Err(res) => return res,
    };
    let form = match read_form(req, max).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    let Some(file) = form.file() else { return error(StatusCode::BAD_REQUEST, "file_required", "file is required") };
    let res = match store(&state, purpose, &p.server_user_id, file) {
        Ok(res) => res,
        Err((bytes, max)) => store_here(&state, purpose, &p.server_user_id, bytes, file.mime.clone(), Some(file.name.as_str()).filter(|n| !n.is_empty()), max).await,
    };
    form.discard().await;
    res
}
