//! `GET /icon` from `index.ts` and `DELETE /api/server/icon` from `routes/server.ts`.
//! shortcut: uploading an icon waits for the SVG sanitiser and the resize (GRYT-2313).

use bytes::Bytes;
use hyper::header::HeaderValue;
use hyper::{Response, StatusCode};
use serde_json::json;

use crate::http::{Res, State, full, json};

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
