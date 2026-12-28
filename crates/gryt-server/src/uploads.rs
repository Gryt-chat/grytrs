use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::header::{HeaderName, HeaderValue};
use hyper::{Response, StatusCode};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::http::{Body, State};

const EXTENSIONS: [(&str, &str); 14] = [
    ("avif", "image/avif"), ("webp", "image/webp"), ("jpeg", "image/jpeg"), ("jpg", "image/jpeg"), ("png", "image/png"), ("gif", "image/gif"),
    ("svg", "image/svg+xml"), ("mp4", "video/mp4"), ("webm", "video/webm"), ("qt", "video/quicktime"), ("mp3", "audio/mpeg"),
    ("pdf", "application/pdf"), ("txt", "text/plain"), ("zip", "application/zip"),
];

pub(crate) fn lookup(key: &str) -> Option<&'static str> {
    let ext = key.rsplit_once('.')?.1.to_ascii_lowercase();
    EXTENSIONS.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
}

fn extension(mime: &str) -> Option<&'static str> {
    let m = mime.split(';').next()?.trim().to_ascii_lowercase();
    match m.as_str() {
        "audio/mpeg" => Some("mpga"),
        _ => EXTENSIONS.iter().find(|(e, t)| *t == m && *e != "jpg").map(|(e, _)| *e),
    }
}

fn inline_safe(content_type: Option<&str>) -> bool {
    let Some(t) = content_type else { return false };
    let t = t.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    t.starts_with("image/") || t.starts_with("video/") || t.starts_with("audio/")
}

fn json(status: StatusCode, v: Value) -> Response<Body> {
    crate::http::json(status, &v)
}

fn set(r: &mut Response<Body>, name: &'static str, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        r.headers_mut().insert(HeaderName::from_static(name), v);
    }
}

// Header values are ASCII, so the real name goes in filename*; a header that failed to build would serve the file inline.
fn attachment(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
    let encoded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

pub(crate) fn query(raw: Option<&str>) -> HashMap<String, Option<String>> {
    let mut out: HashMap<String, Option<String>> = HashMap::new();
    for (k, v) in url::form_urlencoded::parse(raw.unwrap_or("").as_bytes()) {
        out.entry(k.into_owned()).and_modify(|e| *e = None).or_insert(Some(v.into_owned()));
    }
    out
}

struct Row {
    s3_key: String,
    mime: Option<String>,
    thumbnail_key: Option<String>,
    original_name: Option<String>,
    deleted: bool,
}

fn file(db: &Connection, id: &str) -> rusqlite::Result<Option<Row>> {
    db.query_row("SELECT s3_key, mime, thumbnail_key, original_name, deleted_at FROM files WHERE file_id = ?", [id], |r| {
        Ok(Row {
            s3_key: r.get(0)?,
            mime: r.get(1)?,
            thumbnail_key: r.get(2)?,
            original_name: r.get(3)?,
            deleted: r.get::<_, Option<String>>(4)?.is_some_and(|d| !d.is_empty()),
        })
    })
    .optional()
}

pub(crate) fn signed_reader(state: &State, db: &Connection, q: &HashMap<String, Option<String>>, file_id: &str, thumb: bool, host: &str) -> Option<Option<(String, String)>> {
    let get = |k: &str| q.get(k).cloned().flatten();
    let int = |s: &str| (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    let (Some(u), Some(k), Some(e), Some(s)) = (get("u"), get("k"), get("e"), get("s")) else { return None };
    if u.is_empty() || crate::js::len(&u) > 200 || !int(&k) || !int(&e) || s.len() != 43 || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return None;
    }
    let check = || {
        let config_version = crate::db::members::server_config(db).ok()?.map_or(0, |c| c.token_version);
        let member = crate::db::members::user_by_server_id(db, &u).ok()??;
        crate::db::members::check_session(db, &member.gryt_user_id, &member.server_user_id, crate::time::now_ms()).ok()?.ok()?;
        let signed = crate::auth::tokens::SignedUrl { user: u.clone(), until: k.parse().ok()?, expires: e.parse().ok()?, sig: s.clone() };
        let ok = crate::auth::tokens::check_signed_file_url(&state.cfg.jwt_secret, &signed, file_id, thumb, host, config_version, member.token_version, crate::time::now_ms());
        ok.then_some((member.server_user_id, member.gryt_user_id))
    };
    Some(check())
}

fn reader(state: &State, db: &Connection, q: &HashMap<String, Option<String>>, file_id: &str, host: &str) -> Option<(String, String)> {
    let get = |k: &str| q.get(k).cloned().flatten();
    let now = crate::time::now_ms();
    if let Some(signed) = signed_reader(state, db, q, file_id, get("thumb").as_deref() == Some("1"), host) {
        return signed;
    }
    let config_version = crate::db::members::server_config(db).ok()?.map_or(0, |c| c.token_version);
    let p = crate::auth::tokens::verify_file_token(&get("t")?, &state.cfg.jwt_secret, now / 1000)?;
    if p.server_host != host || p.token_version != config_version {
        return None;
    }
    let member = crate::db::members::check_session(db, &p.gryt_user_id, &p.server_user_id, now).ok()?.ok()?;
    (p.user_token_version.unwrap_or(0) == member.token_version).then_some((p.server_user_id, p.gryt_user_id))
}

async fn out_of_quarantine(state: &Arc<State>, id: &str, mut row: Row) -> rusqlite::Result<Option<Option<Row>>> {
    let wait = std::env::var("GRYT_QUARANTINE_WAIT_MS").ok().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v != 0.0).unwrap_or(15_000.0);
    let until = crate::time::now_ms() + wait as i64;
    while row.s3_key.starts_with("quarantine/") {
        let db_lock = state.db.as_ref().expect("checked by the caller");
        let status: Option<String> = db_lock.lock().unwrap().query_row("SELECT status FROM image_jobs WHERE file_id = ? ORDER BY created_at DESC LIMIT 1", [id], |r| r.get(0)).optional()?;
        if status.as_deref() == Some("error") {
            return Ok(Some(None));
        }
        if crate::time::now_ms() >= until {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
        match file(&db_lock.lock().unwrap(), id)? {
            Some(r) => row = r,
            None => return Ok(Some(None)),
        }
    }
    Ok(Some(Some(row)))
}

fn stream(f: tokio::fs::File, len: u64) -> Body {
    let chunks = futures_util::stream::unfold((f, len), |(mut file, left)| async move {
        if left == 0 {
            return None;
        }
        let mut buf = vec![0u8; left.min(64 * 1024) as usize];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok(hyper::body::Frame::data(Bytes::from(buf))), (file, left - n as u64)))
            }
            Err(e) => {
                eprintln!("[storage] read failed partway through, response cut short {e}");
                Some((Err(e), (file, 0)))
            }
        }
    });
    http_body_util::StreamBody::new(chunks).boxed()
}

// The whole file, or the part a range asks for, read as it's sent.
pub(crate) fn served(path: &std::path::Path, range: Option<&str>) -> Option<Response<Body>> {
    use std::io::Seek;
    let mut f = std::fs::File::open(path).ok()?;
    let total = f.metadata().ok().filter(|m| m.is_file())?.len();
    let (status, start, len, part) = match crate::storage::range(range, total) {
        crate::storage::Range::Full => (StatusCode::OK, 0, total, None),
        crate::storage::Range::Part(a, b) => (StatusCode::PARTIAL_CONTENT, a, b - a + 1, Some(format!("bytes {a}-{b}/{total}"))),
        crate::storage::Range::Unsatisfiable => (StatusCode::RANGE_NOT_SATISFIABLE, 0, 0, Some(format!("bytes */{total}"))),
    };
    f.seek(std::io::SeekFrom::Start(start)).ok()?;
    let mut r = Response::new(stream(tokio::fs::File::from_std(f), len));
    *r.status_mut() = status;
    set(&mut r, "content-length", &len.to_string());
    if let Some(part) = part {
        set(&mut r, "content-range", &part);
    }
    Some(r)
}

pub(crate) async fn read(state: Arc<State>, file_id: String, raw_query: Option<String>, host: String, range_header: Option<String>, head: bool) -> Response<Body> {
    if crate::storage::disabled() {
        return json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "s3_disabled", "message": "File uploads are turned off on this server. Let whoever runs it know if you need them." }));
    }
    let Some(db) = &state.db else { return json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "unavailable" })) };
    let q = query(raw_query.as_deref());
    let found = {
        let db = db.lock().unwrap();
        let Some((sid, gryt)) = reader(&state, &db, &q, &file_id, &host) else {
            return json(StatusCode::UNAUTHORIZED, json!({ "error": "auth_required", "message": "A signed link or file token is required to read uploads." }));
        };
        match crate::files::read_verdict(&db, &file_id, Some(&sid), Some(&gryt)) {
            crate::files::Verdict::Undetermined => return json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "unavailable", "message": "Could not check that just now. Try again in a moment." })),
            crate::files::Verdict::Denied if crate::readme_draft::shares(&state, &file_id, &sid) => file(&db, &file_id).ok().flatten(),
            crate::files::Verdict::Denied => None,
            crate::files::Verdict::Allowed => file(&db, &file_id).ok().flatten(),
        }
    };
    let Some(found) = found else { return json(StatusCode::NOT_FOUND, json!({ "error": "File not found" })) };
    if found.deleted {
        return json(StatusCode::GONE, json!({ "error": "file_deleted", "message": "This file was deleted." }));
    }
    let thumb = q.get("thumb").cloned().flatten().as_deref() == Some("1");
    // A chat file the worker couldn't convert is still offered, but only ever as a download.
    let refused_chat = |db: &crate::lock::Mutex<Connection>| file(&db.lock().unwrap(), &file_id).ok().flatten().filter(|r| !thumb && !r.deleted && r.s3_key.starts_with("quarantine/uploads/"));
    let (meta, raw) = match out_of_quarantine(&state, &file_id, found).await {
        Ok(Some(Some(m))) => (m, false),
        Ok(Some(None)) if let Some(r) = refused_chat(db) => (r, true),
        Ok(waited) => {
            let mut r = match waited {
                Some(None) => json(StatusCode::NOT_FOUND, json!({ "error": "media_refused", "message": "This file could not be processed." })),
                _ => json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "media_not_ready", "message": "This file is still being processed." })),
            };
            set(&mut r, "cache-control", "no-store");
            return r;
        }
        Err(e) => return json(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "internal_error", "message": e.to_string() })),
    };
    let thumb_key = meta.thumbnail_key.clone().filter(|k| thumb && !k.is_empty());
    let key = thumb_key.clone().unwrap_or(meta.s3_key.clone());
    let path = crate::storage::path(&state.cfg.data_dir, &key);
    let opened = tokio::fs::File::open(&path).await;
    let (mut f, total) = match opened {
        Ok(f) => match f.metadata().await {
            Ok(m) if m.is_file() => (f, m.len()),
            _ => return missing(&key),
        },
        Err(_) => return missing(&key),
    };
    let (start, len, content_range) = match crate::storage::range(range_header.as_deref(), total) {
        crate::storage::Range::Unsatisfiable => {
            let mut r = Response::new(crate::http::full(Bytes::new()));
            *r.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            set(&mut r, "content-range", &format!("bytes */{total}"));
            set(&mut r, "content-length", "0");
            return r;
        }
        crate::storage::Range::Part(a, b) => (a, b - a + 1, Some(format!("bytes {a}-{b}/{total}"))),
        crate::storage::Range::Full => (0, total, None),
    };
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return missing(&key);
    }
    let content_type = match &thumb_key {
        _ if raw => Some("application/octet-stream".to_string()),
        Some(k) => Some(lookup(k).unwrap_or("image/avif").to_string()),
        None => meta.mime.clone().filter(|m| !m.is_empty()),
    };
    let mut r = Response::new(if head { crate::http::full(Bytes::new()) } else { stream(f, len) });
    if let Some(t) = &content_type {
        set(&mut r, "content-type", t);
    }
    set(&mut r, "cache-control", "private, max-age=60");
    set(&mut r, "accept-ranges", "bytes");
    set(&mut r, "x-content-type-options", "nosniff");
    set(&mut r, "content-security-policy", "default-src 'none'; sandbox");
    if q.get("download").cloned().flatten().as_deref() == Some("1") || !inline_safe(content_type.as_deref()) {
        let name = meta.original_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{file_id}.{}", meta.mime.as_deref().and_then(extension).unwrap_or("bin")));
        set(&mut r, "content-disposition", &attachment(&name));
    }
    if let Some(cr) = content_range {
        *r.status_mut() = StatusCode::PARTIAL_CONTENT;
        set(&mut r, "content-range", &cr);
    }
    set(&mut r, "content-length", &len.to_string());
    r
}

pub(crate) fn missing(key: &str) -> Response<Body> {
    eprintln!("Object not found: {key}");
    json(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "NoSuchKey", "message": format!("Object not found: {key}") }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn types_and_extensions() {
        assert_eq!(super::lookup("thumbs/a.AVIF"), Some("image/avif"));
        assert_eq!(super::extension("image/jpeg"), Some("jpeg"));
        assert_eq!(super::extension("application/x-unknown"), None);
        assert!(super::inline_safe(Some("image/png; charset=x")) && !super::inline_safe(Some("text/html")) && !super::inline_safe(None));
    }

    #[tokio::test]
    async fn a_kicked_banned_or_replaced_member_stops_reading_files() {
        use crate::auth::jws::{b64url, b64url_decode};
        use hmac::Mac;
        const HOST: &str = "127.0.0.1:5001";
        let dir = std::env::temp_dir().join(format!("gryt-server-file-reader-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let now = crate::time::now_ms();
        crate::db::members::create_server_config_if_not_exists(&db, now).unwrap();
        let sid = crate::db::members::upsert_user(&db, "acct-reader", "reader", None, now).unwrap().server_user_id;
        db.execute("INSERT INTO files (file_id, s3_key, mime, size, uploaded_by_server_user_id, created_at) VALUES ('f1', 'uploads/f1.png', 'image/png', 1, ?, ?)", [&sid, &crate::time::iso(now)]).unwrap();
        let cfg = crate::Config::from_map(&[("JWT_SECRET".to_string(), "s".repeat(64))].into_iter().collect());
        let state = std::sync::Arc::new(crate::http::State::new(cfg, Some(db)));
        let payload = crate::auth::tokens::TokenPayload { gryt_user_id: "acct-reader".into(), server_user_id: sid.clone(), nickname: "reader".into(), server_host: HOST.into(), token_version: 0, user_token_version: Some(0) };
        let token = format!("t={}", crate::auth::tokens::file_token(&payload, &state.cfg.jwt_secret, now / 1000));
        let fk = crate::auth::tokens::file_url_key(&payload, &state.cfg.jwt_secret, now);
        let expires = now / 1000 + 300;
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(&b64url_decode(fk["key"].as_str().unwrap()).unwrap()).unwrap();
        mac.update(format!("file-url\nf1\nfull\n{expires}").as_bytes());
        let signed = format!("u={sid}&k={}&e={expires}&s={}", fk["until"], b64url(&mac.finalize().into_bytes()));
        let status = async |q: &str| super::read(state.clone(), "f1".into(), Some(q.into()), HOST.into(), None, true).await.status();
        let sql = |s: &str| state.db.as_ref().unwrap().lock().unwrap().execute_batch(s).unwrap();
        assert_ne!(status(&token).await, hyper::StatusCode::UNAUTHORIZED);
        assert_ne!(status(&signed).await, hyper::StatusCode::UNAUTHORIZED);
        sql("UPDATE users SET is_active = 0");
        assert_eq!(status(&token).await, hyper::StatusCode::UNAUTHORIZED);
        assert_eq!(status(&signed).await, hyper::StatusCode::UNAUTHORIZED);
        sql("UPDATE users SET is_active = 1; INSERT INTO bans (gryt_user_id, banned_by_server_user_id, created_at) VALUES ('acct-reader', 'x', '2026-01-01T00:00:00.000Z')");
        assert_eq!(status(&token).await, hyper::StatusCode::UNAUTHORIZED);
        assert_eq!(status(&signed).await, hyper::StatusCode::UNAUTHORIZED);
        sql("DELETE FROM bans");
        assert_ne!(status(&signed).await, hyper::StatusCode::UNAUTHORIZED);
        let replaced = crate::admin::replace_identity(&state.db.as_ref().unwrap().lock().unwrap(), &sid, "acct-other").unwrap();
        assert!(replaced.is_ok());
        assert_eq!(status(&token).await, hyper::StatusCode::UNAUTHORIZED);
        assert_eq!(status(&signed).await, hyper::StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn a_download_keeps_a_name_that_is_not_ascii() {
        let h = super::attachment("søknad \"v2\".pdf");
        assert!(hyper::header::HeaderValue::from_str(&h).is_ok());
        assert_eq!(h, "attachment; filename=\"s_knad _v2_.pdf\"; filename*=UTF-8''s%C3%B8knad%20%22v2%22.pdf");
    }
}

fn with_db(state: &State, f: impl FnOnce(&rusqlite::Connection) -> Result<Response<Body>, Response<Body>>) -> Response<Body> {
    let Some(db) = &state.db else { return crate::http::json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" })) };
    f(&db.lock().unwrap()).unwrap_or_else(|res| res)
}

fn failed(e: rusqlite::Error) -> Response<Body> {
    eprintln!("{e}");
    crate::http::json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": e.to_string() }))
}

pub(crate) fn delete_avatar(state: &State, auth: Option<&str>, host: &str) -> Response<Body> {
    with_db(state, |db| {
        let p = crate::api::bearer(state, db, auth, host)?;
        crate::api::may(db, &p, "change_avatar")?;
        db.execute("UPDATE users SET avatar_file_id = ? WHERE server_user_id = ?", rusqlite::params![None::<String>, p.server_user_id]).map_err(failed)?;
        Ok(crate::http::json(StatusCode::OK, &json!({ "ok": true })))
    })
}

pub(crate) fn delete_banner(state: &State, auth: Option<&str>, host: &str) -> Response<Body> {
    with_db(state, |db| {
        let p = crate::api::bearer(state, db, auth, host)?;
        let previous = crate::db::members::user_by_server_id(db, &p.server_user_id).map_err(failed)?.and_then(|u| u.banner_file_id);
        db.execute("UPDATE users SET banner_file_id = ? WHERE server_user_id = ?", rusqlite::params![None::<String>, p.server_user_id]).map_err(failed)?;
        if let Some(prev) = previous {
            crate::media::delete_unreferenced(db, &state.cfg.data_dir, &[prev]).map_err(failed)?;
        }
        Ok(crate::http::json(StatusCode::OK, &json!({ "ok": true })))
    })
}
