use std::sync::Arc;

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Request, Response, StatusCode};
use rusqlite::Connection;
use serde_json::json;

use crate::db::members::{ServerConfig, server_config};
use crate::http::{Res, State, full, json};
use crate::server_icon::{INVALID, max_bytes, refuse};

const TYPES: [&str; 5] = ["image/png", "image/jpeg", "image/webp", "image/gif", "image/avif"];
const NOT_OWNER: &str = "Only the server owner can change this picture";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Art {
    Banner,
    InviteBackground,
}

impl Art {
    pub(crate) fn at(path: &str) -> Option<Art> {
        match path {
            "/banner" => Some(Art::Banner),
            "/invite-background" => Some(Art::InviteBackground),
            _ => None,
        }
    }

    // One fixed file each. A column would lock out the TypeScript server, which has to open the same database.
    fn key(self) -> &'static str {
        match self {
            Art::Banner => "server-art/banner",
            Art::InviteBackground => "server-art/invite-background",
        }
    }

    // The worker's sizes: a banner fits 960 wide, the background fills a browser window.
    fn sized_as(self) -> &'static str {
        match self {
            Art::Banner => "banners",
            Art::InviteBackground => "uploads",
        }
    }

    fn action(self, set: bool) -> &'static str {
        match (self, set) {
            (Art::Banner, true) => "banner_update",
            (Art::Banner, false) => "banner_clear",
            (Art::InviteBackground, true) => "invite_background_update",
            (Art::InviteBackground, false) => "invite_background_clear",
        }
    }

    // Changes with each upload, so it's what a cache goes by. None when there's no picture.
    pub(crate) fn version(self, data_dir: &std::path::Path) -> Option<String> {
        let m = std::fs::metadata(crate::storage::path(data_dir, self.key())).ok()?;
        let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(format!("{:x}-{:x}", at.as_millis(), m.len()))
    }
}

fn broken(e: impl ToString) -> Res {
    refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string())
}

fn owner(state: &State, db: &Connection, auth: Option<&str>, host: &str) -> Result<(crate::auth::tokens::TokenPayload, ServerConfig), Res> {
    let p = crate::api::bearer(state, db, auth, host)?;
    let cfg = server_config(db).map_err(broken)?.filter(|c| c.owner_gryt_user_id.as_deref().is_some_and(|o| !o.is_empty()));
    let Some(cfg) = cfg else { return Err(refuse(StatusCode::CONFLICT, "no_owner", "Server has no owner configured")) };
    if cfg.owner_gryt_user_id.as_deref() != Some(p.gryt_user_id.as_str()) {
        return Err(refuse(StatusCode::FORBIDDEN, "forbidden", NOT_OWNER));
    }
    Ok((p, cfg))
}

pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String, art: Art) -> Res {
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let Some(db) = &state.db else { return broken("Internal Server Error") };
    let checked = {
        let db = db.lock().unwrap();
        owner(&state, &db, auth.as_deref(), &host).and_then(|(p, cfg)| match crate::upload_post::refused_for_storage(&db, cfg.plan_mode, 0) {
            Ok(Some(res)) => Err(res),
            _ => Ok(p),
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
    let res = match crate::upload_post::over_quota(&state, &form) {
        Some(res) => res,
        None => store(&state, &p.server_user_id, form.file(), art).await,
    };
    form.discard().await;
    res
}

async fn store(state: &State, by: &str, file: Option<&crate::upload_post::Upload>, art: Art) -> Res {
    let Some(file) = file else { return refuse(StatusCode::BAD_REQUEST, "file_required", "file is required") };
    let mime = file.mime.to_lowercase();
    if !TYPES.contains(&mime.as_str()) {
        return refuse(StatusCode::BAD_REQUEST, "invalid_file", "Use a PNG, JPEG, WebP, GIF or AVIF picture.");
    }
    if crate::storage::disabled() {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "s3_disabled", "File uploads are turned off on this server. Let whoever runs it know if you need them.");
    }
    let bytes = match std::fs::read(&file.path) {
        Ok(b) => b,
        Err(e) => return broken(e),
    };
    let made = if crate::upload_post::worker_clears() {
        crate::upload_post::reencode(state, &bytes, &mime, art.sized_as()).await.ok().map(|(body, mime, _)| (body, mime))
    } else {
        cut_here(bytes, mime).await
    };
    let Some((body, mime)) = made else { return refuse(StatusCode::BAD_REQUEST, "invalid_file", INVALID) };
    if let Err(e) = crate::upload_post::put_bytes(&state.cfg.data_dir, art.key(), &body, &mime) {
        return refuse(StatusCode::BAD_GATEWAY, "s3_error", &format!("Upload failed: {e}"));
    }
    if let Some(db) = &state.db {
        crate::moderation::audit(&db.lock().unwrap(), Some(by), art.action(true), None, None);
    }
    crate::details::broadcast_ui_update(state);
    json(StatusCode::CREATED, &json!({ "ok": true, "version": art.version(&state.cfg.data_dir) }))
}

async fn cut_here(bytes: Vec<u8>, mime: String) -> Option<(Vec<u8>, String)> {
    let cut = tokio::task::spawn_blocking(move || crate::picture::cut_avatar(&bytes, &mime, crate::picture::BANNER_BOX, "banners", max_bytes())).await.ok()?.ok()?;
    Some((cut.body, cut.mime))
}

pub(crate) fn delete(state: &State, auth: Option<&str>, host: &str, art: Art) -> Res {
    let Some(db) = &state.db else { return broken("Internal Server Error") };
    let had = art.version(&state.cfg.data_dir).is_some();
    {
        let db = db.lock().unwrap();
        let by = match owner(state, &db, auth, host) {
            Ok((p, _)) => p.server_user_id,
            Err(res) => return res,
        };
        if had {
            if let Err(e) = crate::storage::remove(&state.cfg.data_dir, art.key()) {
                return broken(e);
            }
            crate::moderation::audit(&db, Some(&by), art.action(false), None, None);
        }
    }
    if had {
        crate::details::broadcast_ui_update(state);
    }
    json(StatusCode::OK, &json!({ "ok": true, "cleared": had }))
}

pub(crate) fn get(state: &State, if_none_match: Option<&str>, art: Art) -> Res {
    let none = || json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }));
    let Some(version) = art.version(&state.cfg.data_dir) else { return none() };
    let path = crate::storage::path(&state.cfg.data_dir, art.key());
    let Ok(body) = std::fs::read(&path) else { return none() };
    let etag = format!("\"{version}\"");
    let fresh = if_none_match == Some(etag.as_str());
    let mut res = Response::new(full(if fresh { Bytes::new() } else { Bytes::from(body) }));
    if fresh {
        *res.status_mut() = StatusCode::NOT_MODIFIED;
    }
    let mime = crate::storage::content_type(&path).filter(|m| TYPES.contains(&m.as_str())).unwrap_or("application/octet-stream".into());
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("no-cache"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    for (k, v) in [("etag", etag), ("content-type", mime)] {
        if let Ok(v) = HeaderValue::from_str(&v) {
            h.insert(k, v);
        }
    }
    res
}

const COLOUR: &str = "server-art/banner-colour";
const SCENE: &str = "server-art/invite-scene";

fn hex(v: &str) -> Option<String> {
    let v = v.trim().to_ascii_lowercase();
    v.strip_prefix('#').is_some_and(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit())).then_some(v)
}

// The banner colour the owner picked. An app takes one from the icon when there's none.
pub(crate) fn colour(data_dir: &std::path::Path) -> Option<String> {
    hex(&std::fs::read_to_string(crate::storage::path(data_dir, COLOUR)).ok()?)
}

// The ready-made background the owner picked. Only a name: the drawings are in the apps and on gryt.chat.
pub(crate) fn scene(data_dir: &std::path::Path) -> Option<String> {
    scene_name(&std::fs::read_to_string(crate::storage::path(data_dir, SCENE)).ok()?)
}

fn scene_name(v: &str) -> Option<String> {
    let v = v.trim();
    ((1..=32).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')).then(|| v.to_string())
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Pick {
    Colour,
    Scene,
}

impl Pick {
    pub(crate) fn at(path: &str) -> Option<Pick> {
        match path {
            "/banner-colour" => Some(Pick::Colour),
            "/invite-scene" => Some(Pick::Scene),
            _ => None,
        }
    }
}

pub(crate) async fn put(state: Arc<State>, req: Request<Incoming>, host: String, pick: Pick) -> Res {
    use http_body_util::BodyExt;
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let Some(db) = &state.db else { return broken("Internal Server Error") };
    let checked = owner(&state, &db.lock().unwrap(), auth.as_deref(), &host);
    let by = match checked {
        Ok((p, _)) => p.server_user_id,
        Err(res) => return crate::upload_post::unread(req, res),
    };
    let (field, key, replaces, action, wrong) = match pick {
        Pick::Colour => ("colour", COLOUR, Art::Banner, "banner_colour", "Send a colour like #8c3cfa."),
        Pick::Scene => ("scene", SCENE, Art::InviteBackground, "invite_scene", "Send the name of a background."),
    };
    let Ok(body) = http_body_util::Limited::new(req.into_body(), 1024).collect().await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "too_large", wrong);
    };
    let asked = serde_json::from_slice::<serde_json::Value>(&body.to_bytes()).unwrap_or_default();
    let read = if pick == Pick::Colour { hex } else { scene_name };
    let dir = &state.cfg.data_dir;
    let done = match (asked.get(field), asked[field].as_str().and_then(read)) {
        // One or the other, so picking one takes the uploaded picture away.
        (_, Some(v)) => crate::upload_post::put_bytes(dir, key, v.as_bytes(), "text/plain").and_then(|()| crate::storage::remove(dir, replaces.key())),
        (Some(serde_json::Value::Null), _) => crate::storage::remove(dir, key),
        _ => return refuse(StatusCode::BAD_REQUEST, "bad_value", wrong),
    };
    if let Err(e) = done {
        return broken(e);
    }
    crate::moderation::audit(&db.lock().unwrap(), Some(&by), action, asked[field].as_str(), None);
    crate::details::broadcast_ui_update(&state);
    json(StatusCode::OK, &json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_six_hex_digits_or_nothing() {
        assert_eq!(hex(" #8C3cFA "), Some("#8c3cfa".into()));
        for bad in ["8c3cfa", "#fff", "#8c3cfa00", "red", "#8c3cfg", ""] {
            assert_eq!(hex(bad), None, "{bad}");
        }
        assert_eq!(scene_name("hills\n"), Some("hills".into()));
        for bad in ["", "../x", "Hills", "a b", &"a".repeat(33)] {
            assert_eq!(scene_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_picture_has_a_version_until_it_is_removed() {
        let dir = std::env::temp_dir().join(format!("gryt-art-{}", crate::db::members::random_uuid()));
        assert_eq!(Art::Banner.version(&dir), None);
        crate::upload_post::put_bytes(&dir, Art::Banner.key(), b"one", "image/png").unwrap();
        let first = Art::Banner.version(&dir).unwrap();
        crate::upload_post::put_bytes(&dir, Art::Banner.key(), b"another", "image/avif").unwrap();
        assert_ne!(Art::Banner.version(&dir), Some(first));
        assert_eq!(crate::storage::content_type(&crate::storage::path(&dir, Art::Banner.key())).as_deref(), Some("image/avif"));
        assert_eq!(Art::InviteBackground.version(&dir), None);
        crate::storage::remove(&dir, Art::Banner.key()).unwrap();
        assert_eq!(Art::Banner.version(&dir), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
