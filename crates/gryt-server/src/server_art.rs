use std::sync::Arc;

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Request, Response, StatusCode};
use rusqlite::Connection;
use serde_json::json;

use crate::db::members::{ServerConfig, server_config};
use crate::http::{Res, State, full, json};
use crate::server_icon::{INVALID, INVALID_VIDEO, max_bytes, refuse};
use crate::upload_media::VIDEO_TYPES;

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

    // Beside a video, for apps and people that don't play one.
    fn still_key(self) -> String {
        format!("{}-still", self.key())
    }

    fn is_video(self, data_dir: &std::path::Path) -> bool {
        crate::storage::content_type(&crate::storage::path(data_dir, self.key())).is_some_and(|m| m.starts_with("video/"))
    }

    fn remove(self, data_dir: &std::path::Path) -> std::io::Result<()> {
        crate::storage::remove(data_dir, self.key())?;
        crate::storage::remove(data_dir, &self.still_key())
    }

    // Changes with each upload, so it's what a cache goes by. A video's ends in "-video". None when there's no picture.
    pub(crate) fn version(self, data_dir: &std::path::Path) -> Option<String> {
        let m = std::fs::metadata(crate::storage::path(data_dir, self.key())).ok()?;
        let at = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(format!("{:x}-{:x}{}", at.as_millis(), m.len(), if self.is_video(data_dir) { "-video" } else { "" }))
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
    let video = VIDEO_TYPES.contains(&mime.as_str());
    if !video && !TYPES.contains(&mime.as_str()) {
        return refuse(StatusCode::BAD_REQUEST, "invalid_file", "Use a PNG, JPEG, WebP, GIF or AVIF picture, or an MP4 or WebM video.");
    }
    if video && !crate::upload_post::CHAT_VIDEO.load(std::sync::atomic::Ordering::Relaxed) {
        return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, "video_unsupported", "This server can't take a video here. Use a picture instead.");
    }
    if crate::storage::disabled() {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "s3_disabled", "File uploads are turned off on this server. Let whoever runs it know if you need them.");
    }
    let bytes = match std::fs::read(&file.path) {
        Ok(b) => b,
        Err(e) => return broken(e),
    };
    let dir = &state.cfg.data_dir;
    let mut still = None;
    let made = if video {
        // As a chat video goes through: the picture is kept as it is, with its metadata taken out.
        let done = crate::upload_post::reencode_with_thumbnail(state, &bytes, &mime, "uploads").await.ok();
        done.and_then(|(body, mime, _, thumb)| {
            still = thumb;
            still.is_some().then_some((body, mime))
        })
    } else if crate::upload_post::worker_clears() {
        crate::upload_post::reencode(state, &bytes, &mime, art.sized_as()).await.ok().map(|(body, mime, _)| (body, mime))
    } else {
        cut_here(bytes, mime).await
    };
    let Some((body, mime)) = made else { return refuse(StatusCode::BAD_REQUEST, "invalid_file", if video { INVALID_VIDEO } else { INVALID }) };
    let beside = match &still {
        Some(still) => crate::upload_post::put_bytes(dir, &art.still_key(), still, "image/jpeg"),
        None => crate::storage::remove(dir, &art.still_key()),
    };
    if let Err(e) = beside.and_then(|()| crate::upload_post::put_bytes(dir, art.key(), &body, &mime)) {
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
            if let Err(e) = art.remove(&state.cfg.data_dir) {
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

pub(crate) fn get(state: &State, if_none_match: Option<&str>, range: Option<&str>, art: Art, video: bool) -> Res {
    let none = || json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }));
    let dir = &state.cfg.data_dir;
    let Some(version) = art.version(dir) else { return none() };
    let moving = art.is_video(dir);
    if video && !moving {
        return none();
    }
    let path = crate::storage::path(dir, &if moving && !video { art.still_key() } else { art.key().into() });
    let Ok(body) = std::fs::read(&path) else { return none() };
    let etag = format!("\"{version}\"");
    let fresh = if_none_match == Some(etag.as_str());
    // Apple's player only plays from a server that answers ranges.
    let part = if fresh || !video { crate::storage::Range::Full } else { crate::storage::range(range, body.len() as u64) };
    let (status, body, content_range) = crate::server_icon::part_of(Bytes::from(body), part);
    let mut res = Response::new(full(if fresh { Bytes::new() } else { body }));
    *res.status_mut() = if fresh { StatusCode::NOT_MODIFIED } else { status };
    let mime = crate::storage::content_type(&path).filter(|m| TYPES.contains(&m.as_str()) || (video && m == "video/mp4")).unwrap_or("application/octet-stream".into());
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("no-cache"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    if video {
        h.insert("accept-ranges", HeaderValue::from_static("bytes"));
    }
    if let Some(v) = content_range.and_then(|r| HeaderValue::from_str(&r).ok()) {
        h.insert("content-range", v);
    }
    for (k, v) in [("etag", etag), ("content-type", mime)] {
        if let Ok(v) = HeaderValue::from_str(&v) {
            h.insert(k, v);
        }
    }
    res
}

const COLOUR: &str = "server-art/banner-colour";
const INVITE_COLOUR: &str = "server-art/invite-colour";
const SCENE: &str = "server-art/invite-scene";

fn hex(v: &str) -> Option<String> {
    let v = v.trim().to_ascii_lowercase();
    v.strip_prefix('#').is_some_and(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit())).then_some(v)
}

// The banner colour the owner picked. An app takes one from the icon when there's none.
pub(crate) fn colour(data_dir: &std::path::Path) -> Option<String> {
    hex(&std::fs::read_to_string(crate::storage::path(data_dir, COLOUR)).ok()?)
}

// What the ready-made invite background is drawn in. Without one it takes the banner's.
pub(crate) fn invite_colour(data_dir: &std::path::Path) -> Option<String> {
    hex(&std::fs::read_to_string(crate::storage::path(data_dir, INVITE_COLOUR)).ok()?)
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
    InviteColour,
    Scene,
}

impl Pick {
    pub(crate) fn at(path: &str) -> Option<Pick> {
        match path {
            "/banner-colour" => Some(Pick::Colour),
            "/invite-colour" => Some(Pick::InviteColour),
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
        Pick::InviteColour => ("colour", INVITE_COLOUR, Art::InviteBackground, "invite_colour", "Send a colour like #8c3cfa."),
        Pick::Scene => ("scene", SCENE, Art::InviteBackground, "invite_scene", "Send the name of a background."),
    };
    let Ok(body) = http_body_util::Limited::new(req.into_body(), 1024).collect().await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "too_large", wrong);
    };
    let asked = serde_json::from_slice::<serde_json::Value>(&body.to_bytes()).unwrap_or_default();
    let read = if pick == Pick::Scene { scene_name } else { hex };
    let dir = &state.cfg.data_dir;
    let done = match (asked.get(field), asked[field].as_str().and_then(read)) {
        // One or the other, so picking one takes the uploaded picture away.
        (_, Some(v)) => crate::upload_post::put_bytes(dir, key, v.as_bytes(), "text/plain").and_then(|()| replaces.remove(dir)),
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
        assert!(Pick::at("/invite-colour") == Some(Pick::InviteColour));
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
        crate::upload_post::put_bytes(&dir, Art::Banner.key(), b"moving", "video/mp4").unwrap();
        crate::upload_post::put_bytes(&dir, &Art::Banner.still_key(), b"still", "image/jpeg").unwrap();
        assert!(Art::Banner.version(&dir).unwrap().ends_with("-video"));
        Art::Banner.remove(&dir).unwrap();
        assert_eq!(Art::Banner.version(&dir), None);
        assert!(!crate::storage::path(&dir, &Art::Banner.still_key()).exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
