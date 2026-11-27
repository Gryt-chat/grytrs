//! `GET /icon` from `index.ts`, and `POST` and `DELETE /api/server/icon` from `routes/server.ts`.

use std::sync::Arc;

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Request, Response, StatusCode};
use serde_json::json;

use crate::http::{Res, State, full, json};

const ICON_TYPES: [&str; 6] = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/avif", "image/svg+xml"];
/// Eight seconds at 60fps, `MAX_ICON_FRAMES`.
const MAX_ICON_FRAMES: u64 = 480;
const INVALID: &str = "Could not process image. Please upload a valid PNG/JPEG/WebP/GIF/AVIF under the size limit.";

/// `GRYT_SERVER_ICON_MAX_MB`, then `SERVER_ICON_MAX_MB`, at least 1 and 25 by default.
fn max_bytes() -> i64 {
    let raw = ["GRYT_SERVER_ICON_MAX_MB", "SERVER_ICON_MAX_MB"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or("25".into());
    let mb = crate::js::number(raw.trim());
    ((if mb.is_finite() { mb.max(1.0) } else { 25.0 }) * 1024.0 * 1024.0).floor() as i64
}

/// `sanitizeStoragePathSegment`.
fn safe_host(host: &str) -> String {
    crate::js::trim(host).to_lowercase().chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect()
}

/// The owner sets the icon: an SVG stored sanitised, anything else written out by the worker.
pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String) -> Res {
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let Some(db) = &state.db else { return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
    let checked = {
        let db = db.lock().unwrap();
        crate::api::bearer(&state, &db, auth.as_deref(), &host).and_then(|p| {
            let mode = crate::db::members::server_config(&db).ok().flatten().map_or("active", |c| c.plan_mode);
            match crate::upload_post::refused_for_storage(&db, mode) {
                Ok(Some(res)) => Err(res),
                _ => Ok(p),
            }
        })
    };
    let p = match checked {
        Ok(p) => p,
        Err(res) => return res,
    };
    let form = match crate::upload_post::read_form(req, max_bytes()).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    let res = store(&state, &p, &host, form.file()).await;
    form.discard().await;
    res
}

async fn store(state: &State, p: &crate::auth::tokens::TokenPayload, host: &str, file: Option<&crate::upload_post::Upload>) -> Res {
    if let Some(f) = file.filter(|f| !ICON_TYPES.contains(&f.mime.as_str())) {
        let shown = if f.mime.is_empty() { "unknown" } else { &f.mime };
        return refuse(StatusCode::BAD_REQUEST, "invalid_file", &format!("Unsupported icon format ({shown}). Allowed: PNG, JPEG, WebP, GIF, AVIF."));
    }
    let Some(db) = &state.db else { return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
    let cfg = {
        let db = db.lock().unwrap();
        crate::db::members::create_server_config_if_not_exists(&db, crate::time::now_ms())
    };
    let cfg = match cfg {
        Ok(c) => c,
        Err(e) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()),
    };
    if cfg.owner_gryt_user_id.as_deref().is_none_or(str::is_empty) {
        return refuse(StatusCode::CONFLICT, "no_owner", "Server has no owner configured");
    }
    if cfg.owner_gryt_user_id.as_deref() != Some(p.gryt_user_id.as_str()) {
        return refuse(StatusCode::FORBIDDEN, "forbidden", "Only the server owner can change the icon");
    }
    let Some(file) = file else { return refuse(StatusCode::BAD_REQUEST, "file_required", "file is required") };
    if crate::storage::disabled() {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "s3_disabled", "File uploads are turned off on this server. Let whoever runs it know if you need them.");
    }
    let bytes = match std::fs::read(&file.path) {
        Ok(b) => b,
        Err(e) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()),
    };
    let mime = file.mime.to_lowercase();
    let folder = format!("server-icons/{}/{}", safe_host(host), crate::db::members::random_uuid());
    let (key, body, stored_mime) = if mime == "image/svg+xml" {
        let svg = match crate::svg_sanitize::sanitize(&bytes) {
            crate::svg_sanitize::Svg::Clean { svg, .. } => svg,
            crate::svg_sanitize::Svg::Refused(reason) => return refuse(StatusCode::BAD_REQUEST, "invalid_file", &reason),
            crate::svg_sanitize::Svg::Broken(m) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", m),
        };
        (format!("{folder}.svg"), svg.into_bytes(), "image/svg+xml".to_string())
    } else if crate::upload_post::worker_clears() {
        match crate::upload_post::reencode(state, &bytes, &mime, "avatars").await {
            Ok((body, mime, ext)) => (format!("{folder}.{ext}"), body, mime),
            Err(_) => return refuse(StatusCode::BAD_REQUEST, "invalid_file", INVALID),
        }
    } else {
        let animated = matches!(mime.as_str(), "image/gif" | "image/webp" | "image/avif");
        let frames = match crate::image_check::validate(&bytes, animated) {
            Ok(c) => c.pages.unwrap_or(1),
            Err(reason) => return refuse(StatusCode::BAD_REQUEST, "invalid_file", reason),
        };
        if animated && frames > MAX_ICON_FRAMES {
            let message = format!("This icon has {frames} frames and the limit is {MAX_ICON_FRAMES} — about {} seconds at 60fps. Shorten it or lower its frame rate and upload it again.", MAX_ICON_FRAMES / 60);
            return refuse(StatusCode::BAD_REQUEST, "too_many_frames", &message);
        }
        let cut = tokio::task::spawn_blocking(move || crate::picture::server_icon(&bytes, animated)).await;
        let Ok(Ok(body)) = cut else { return refuse(StatusCode::BAD_REQUEST, "invalid_file", INVALID) };
        let (mime, ext) = if animated { ("image/webp", "webp") } else { ("image/avif", "avif") };
        (format!("{folder}.{ext}"), body, mime.to_string())
    };
    if let Err(e) = crate::upload_post::put_bytes(&state.cfg.data_dir, &key, &body, &stored_mime) {
        eprintln!("icon upload s3 error {key} {e}");
        let message = if mime == "image/svg+xml" { "Icon upload failed due to a storage error.".into() } else { format!("Icon upload failed: {e}") };
        return refuse(StatusCode::BAD_GATEWAY, "s3_error", &message);
    }
    {
        let db = db.lock().unwrap();
        let previous = crate::db::members::server_config(&db).ok().flatten().and_then(|c| c.icon_url);
        if let Err(e) = db.execute("UPDATE server_config SET updated_at = ?, icon_url = ?, is_configured = ? WHERE id = ?", rusqlite::params![crate::time::iso_now(), key, 1, crate::db::members::SERVER_CONFIG_ID]) {
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
        }
        if let Some(prev) = previous.filter(|k| !k.is_empty())
            && let Err(e) = crate::storage::remove(&state.cfg.data_dir, &prev)
        {
            eprintln!("previous icon delete failed {prev} {e}");
        }
        crate::moderation::audit(&db, Some(&p.server_user_id), "icon_update", Some(&key), None);
    }
    // TS sends every socket its info again for a raster icon only. GRYT-2368.
    if stored_mime != "image/svg+xml" {
        crate::details::broadcast_ui_update(state);
    }
    json(StatusCode::CREATED, &json!({ "ok": true, "iconKey": key, "iconUrl": key }))
}

fn no_icon() -> Res {
    json(StatusCode::NOT_FOUND, &json!({ "error": "no_icon", "message": "No server icon configured" }))
}

/// The stored icon, revalidated by its key: a fresh uuid per upload, so it's the ETag too.
pub(crate) fn get(state: &State, if_none_match: Option<&str>) -> Res {
    let key = state.db.as_ref().and_then(|db| crate::db::members::server_config(&db.lock().unwrap()).ok().flatten()).and_then(|c| c.icon_url).filter(|k| !k.is_empty());
    let Some(key) = key else { return no_icon() };
    let path = crate::storage::path(&state.cfg.data_dir, &key);
    let Ok(body) = std::fs::read(&path) else { return no_icon() };
    let mut meta = path.into_os_string();
    meta.push(".meta");
    let mime = std::fs::read_to_string(meta).ok().and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok()).and_then(|m| m["contentType"].as_str().map(String::from));
    let etag = format!("\"{key}\"");
    let fresh = if_none_match == Some(etag.as_str());
    let mut res = Response::new(full(if fresh { Bytes::new() } else { Bytes::from(body) }));
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("no-cache"));
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert("etag", v);
    }
    if fresh {
        *res.status_mut() = StatusCode::NOT_MODIFIED;
        return res;
    }
    if let Some(v) = mime.and_then(|m| HeaderValue::from_str(&m).ok()) {
        h.insert("content-type", v);
    }
    res
}

fn refuse(status: StatusCode, error: &str, message: &str) -> Res {
    json(status, &json!({ "error": error, "message": message }))
}

/// The owner clears the icon; the old file goes and every socket gets its info again.
pub(crate) fn delete(state: &State, auth: Option<&str>, host: &str) -> Res {
    let Some(db) = &state.db else { return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
    let cleared = {
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, auth, host) {
            Ok(p) => p,
            Err(res) => return res,
        };
        let cfg = crate::db::members::server_config(&db).ok().flatten();
        let Some(cfg) = cfg.filter(|c| c.owner_gryt_user_id.as_deref().is_some_and(|o| !o.is_empty())) else {
            return refuse(StatusCode::CONFLICT, "no_owner", "Server has no owner configured");
        };
        if cfg.owner_gryt_user_id.as_deref() != Some(p.gryt_user_id.as_str()) {
            return refuse(StatusCode::FORBIDDEN, "forbidden", "Only the server owner can change the icon");
        }
        let Some(prev) = cfg.icon_url.filter(|k| !k.is_empty()) else { return json(StatusCode::OK, &json!({ "ok": true, "cleared": false })) };
        if let Err(e) = db.execute("UPDATE server_config SET updated_at = ?, icon_url = ?, is_configured = ? WHERE id = ?", rusqlite::params![crate::time::iso_now(), None::<String>, 1, crate::db::members::SERVER_CONFIG_ID]) {
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
        }
        if let Err(e) = crate::storage::remove(&state.cfg.data_dir, &prev) {
            eprintln!("previous icon delete failed {prev} {e}");
        }
        crate::moderation::audit(&db, Some(&p.server_user_id), "icon_clear", Some(&prev), None);
        true
    };
    if cleared {
        crate::details::broadcast_ui_update(state);
    }
    json(StatusCode::OK, &json!({ "ok": true, "cleared": true }))
}
