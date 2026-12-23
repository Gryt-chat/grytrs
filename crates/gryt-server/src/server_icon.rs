use std::sync::Arc;
use std::sync::atomic::Ordering;

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Request, Response, StatusCode};
use serde_json::json;

use crate::http::{Res, State, full, json};
use crate::upload_media::VIDEO_TYPES;

const ICON_TYPES: [&str; 6] = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/avif", "image/svg+xml"];
const MAX_ICON_FRAMES: u64 = 480;
const INVALID: &str = "Could not process image. Please upload a valid PNG/JPEG/WebP/GIF/AVIF under the size limit.";
const INVALID_VIDEO: &str = "Could not process video. Please upload a valid MP4 or WebM under the size limit.";

const NOT_OWNER: &str = "Only the server owner can change the icon";

fn max_bytes() -> i64 {
    let raw = ["GRYT_SERVER_ICON_MAX_MB", "SERVER_ICON_MAX_MB"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or("25".into());
    let mb = crate::js::number(raw.trim());
    ((if mb.is_finite() { mb.max(1.0) } else { 25.0 }) * 1024.0 * 1024.0).floor() as i64
}

fn safe_host(host: &str) -> String {
    crate::js::trim(host).to_lowercase().chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect()
}

pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String) -> Res {
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let Some(db) = &state.db else { return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
    let checked = {
        let db = db.lock().unwrap();
        crate::api::bearer(&state, &db, auth.as_deref(), &host).and_then(|p| {
            let cfg = crate::db::members::server_config(&db).ok().flatten();
            if cfg.as_ref().and_then(|c| c.owner_gryt_user_id.as_deref()).is_some_and(|o| !o.is_empty() && o != p.gryt_user_id) {
                return Err(refuse(StatusCode::FORBIDDEN, "forbidden", NOT_OWNER));
            }
            let mode = cfg.map_or("active", |c| c.plan_mode);
            match crate::upload_post::refused_for_storage(&db, mode, 0) {
                Ok(Some(res)) => Err(res),
                _ => Ok(p),
            }
        })
    };
    let p = match checked {
        Ok(p) => p,
        Err(res) => return crate::upload_post::unread(req, res),
    };
    let form = match crate::upload_post::read_form(req, max_bytes()).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    if let Some(res) = crate::upload_post::over_quota(&state, &form) {
        form.discard().await;
        return res;
    }
    let res = store(&state, &p, &host, form.file()).await;
    form.discard().await;
    res
}

async fn store(state: &State, p: &crate::auth::tokens::TokenPayload, host: &str, file: Option<&crate::upload_post::Upload>) -> Res {
    if let Some(f) = file.filter(|f| !ICON_TYPES.contains(&f.mime.as_str()) && !VIDEO_TYPES.contains(&f.mime.as_str())) {
        let shown = if f.mime.is_empty() { "unknown" } else { &f.mime };
        return refuse(StatusCode::BAD_REQUEST, "invalid_file", &format!("Unsupported icon format ({shown}). Allowed: PNG, JPEG, WebP, GIF, AVIF, MP4, WebM."));
    }
    if file.is_some_and(|f| VIDEO_TYPES.contains(&f.mime.as_str())) && !crate::upload_post::VIDEO.load(Ordering::Relaxed) {
        return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, "video_unsupported", "This server can't take a video here. Use a picture instead.");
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
        return refuse(StatusCode::FORBIDDEN, "forbidden", NOT_OWNER);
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
    let (key, body, stored_mime) = if VIDEO_TYPES.contains(&mime.as_str()) {
        let Ok((body, mime, ext, Some(still))) = crate::upload_post::reencode_with_thumbnail(state, &bytes, &mime, "avatars").await else {
            return refuse(StatusCode::BAD_REQUEST, "invalid_file", INVALID_VIDEO);
        };
        let key = format!("{folder}.{ext}");
        if let Err(e) = crate::upload_post::put_bytes(&state.cfg.data_dir, &still_key(&key), &still, "image/jpeg") {
            return refuse(StatusCode::BAD_GATEWAY, "s3_error", &format!("Icon upload failed: {e}"));
        }
        (key, body, mime)
    } else if mime == "image/svg+xml" {
        let svg = match crate::svg_sanitize::sanitize(&bytes) {
            crate::svg_sanitize::Svg::Clean { svg, .. } => svg,
            crate::svg_sanitize::Svg::Refused(reason) => return refuse(StatusCode::BAD_REQUEST, "invalid_file", &reason),
            crate::svg_sanitize::Svg::Broken(m) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &m),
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
        drop(remove(&state.cfg.data_dir, &key));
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
            && let Err(e) = remove(&state.cfg.data_dir, &prev)
        {
            eprintln!("previous icon delete failed {prev} {e}");
        }
        crate::moderation::audit(&db, Some(&p.server_user_id), "icon_update", Some(&key), None);
    }
    if stored_mime != "image/svg+xml" {
        crate::details::broadcast_ui_update(state);
    }
    json(StatusCode::CREATED, &json!({ "ok": true, "iconKey": key, "iconUrl": key }))
}

fn no_icon() -> Res {
    json(StatusCode::NOT_FOUND, &json!({ "error": "no_icon", "message": "No server icon configured" }))
}

fn is_video(key: &str) -> bool {
    key.ends_with(".mp4")
}

fn still_key(key: &str) -> String {
    format!("{}.jpg", key.strip_suffix(".mp4").unwrap_or(key))
}

pub(crate) fn remove(data_dir: &std::path::Path, key: &str) -> std::io::Result<()> {
    if is_video(key) {
        crate::storage::remove(data_dir, &still_key(key))?;
    }
    crate::storage::remove(data_dir, key)
}

pub(crate) fn get(state: &State, if_none_match: Option<&str>, range: Option<&str>, video: bool) -> Res {
    let key = state.db.as_ref().and_then(|db| crate::db::members::server_config(&db.lock().unwrap()).ok().flatten()).and_then(|c| c.icon_url).filter(|k| !k.is_empty());
    let Some(key) = key.filter(|k| !video || is_video(k)) else { return no_icon() };
    let key = if is_video(&key) && !video { still_key(&key) } else { key };
    let path = crate::storage::path(&state.cfg.data_dir, &key);
    let Ok(body) = std::fs::read(&path) else { return no_icon() };
    let mut meta = path.into_os_string();
    meta.push(".meta");
    let mime = std::fs::read_to_string(meta).ok().and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok()).and_then(|m| m["contentType"].as_str().map(String::from));
    let etag = format!("\"{key}\"");
    let fresh = if_none_match == Some(etag.as_str());
    let total = body.len() as u64;
    // Apple's player only plays from a server that answers ranges.
    let part = if fresh || !video { crate::storage::Range::Full } else { crate::storage::range(range, total) };
    let (status, body, content_range) = part_of(Bytes::from(body), part);
    let mut res = Response::new(full(if fresh { Bytes::new() } else { body }));
    *res.status_mut() = status;
    let h = res.headers_mut();
    if video {
        h.insert("accept-ranges", HeaderValue::from_static("bytes"));
    }
    if let Some(v) = content_range.and_then(|r| HeaderValue::from_str(&r).ok()) {
        h.insert("content-range", v);
    }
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

fn part_of(body: Bytes, part: crate::storage::Range) -> (StatusCode, Bytes, Option<String>) {
    let total = body.len();
    match part {
        crate::storage::Range::Full => (StatusCode::OK, body, None),
        crate::storage::Range::Part(a, b) => (StatusCode::PARTIAL_CONTENT, body.slice(a as usize..=b as usize), Some(format!("bytes {a}-{b}/{total}"))),
        crate::storage::Range::Unsatisfiable => (StatusCode::RANGE_NOT_SATISFIABLE, Bytes::new(), Some(format!("bytes */{total}"))),
    }
}

#[test]
fn a_video_icon_answers_ranges() {
    let get = |h: Option<&str>| part_of(Bytes::from_static(b"0123456789"), crate::storage::range(h, 10));
    assert_eq!(get(None), (StatusCode::OK, Bytes::from_static(b"0123456789"), None));
    assert_eq!(get(Some("bytes=0-1")), (StatusCode::PARTIAL_CONTENT, Bytes::from_static(b"01"), Some("bytes 0-1/10".into())));
    assert_eq!(get(Some("bytes=8-")), (StatusCode::PARTIAL_CONTENT, Bytes::from_static(b"89"), Some("bytes 8-9/10".into())));
    assert_eq!(get(Some("bytes=10-")), (StatusCode::RANGE_NOT_SATISFIABLE, Bytes::new(), Some("bytes */10".into())));
}

fn refuse(status: StatusCode, error: &str, message: &str) -> Res {
    json(status, &json!({ "error": error, "message": message }))
}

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
            return refuse(StatusCode::FORBIDDEN, "forbidden", NOT_OWNER);
        }
        let Some(prev) = cfg.icon_url.filter(|k| !k.is_empty()) else { return json(StatusCode::OK, &json!({ "ok": true, "cleared": false })) };
        if let Err(e) = db.execute("UPDATE server_config SET updated_at = ?, icon_url = ?, is_configured = ? WHERE id = ?", rusqlite::params![crate::time::iso_now(), None::<String>, 1, crate::db::members::SERVER_CONFIG_ID]) {
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string());
        }
        if let Err(e) = remove(&state.cfg.data_dir, &prev) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_icon_has_a_still_beside_it_and_both_are_removed_together() {
        let dir = std::env::temp_dir().join(format!("gryt-icon-{}", crate::db::members::random_uuid()));
        let key = "server-icons/host/a.mp4";
        assert_eq!(still_key(key), "server-icons/host/a.jpg");
        assert!(is_video(key) && !is_video("server-icons/host/a.webp"));
        crate::upload_post::put_bytes(&dir, key, b"v", "video/mp4").unwrap();
        crate::upload_post::put_bytes(&dir, &still_key(key), b"s", "image/jpeg").unwrap();
        remove(&dir, key).unwrap();
        assert!(!crate::storage::path(&dir, key).exists());
        assert!(!crate::storage::path(&dir, &still_key(key)).exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
