//! Reading uploads: `GET /api/uploads/files/:fileId` from `routes/uploads.ts`, streamed from disk.
//! shortcut: no HTTP rate limit until those are ported, and a small MIME table where TS has the
//! `mime-types` database, so a type it doesn't list is named `.bin` in a download.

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

/// `mime.lookup`, by the key's extension.
pub(crate) fn lookup(key: &str) -> Option<&'static str> {
    let ext = key.rsplit_once('.')?.1.to_ascii_lowercase();
    EXTENSIONS.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
}

/// `mime.extension`: the first extension `mime-types` lists for a type.
fn extension(mime: &str) -> Option<&'static str> {
    let m = mime.split(';').next()?.trim().to_ascii_lowercase();
    match m.as_str() {
        "audio/mpeg" => Some("mpga"),
        _ => EXTENSIONS.iter().find(|(e, t)| *t == m && *e != "jpg").map(|(e, _)| *e),
    }
}

/// SVG is here only because it has been sanitised, is drawn through `<img>`, and the CSP sandboxes it.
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

/// Express's `req.query`: a key given twice is an array, which reads as no string at all.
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

/// `fileReader`: a signed URL, or the old `?t=` file token, checked against the member's counters.
/// `readSignedFileUrl` and `signedFileReader`: Some(reader) when the link is signed and holds,
/// Some(None) when it's signed and doesn't, None when it isn't a signed link at all.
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
    // A file token lives twelve hours, so an ended session would keep reading all day without these.
    if p.server_host != host || p.token_version != config_version {
        return None;
    }
    let member = crate::db::members::user_by_server_id(db, &p.server_user_id).ok()??;
    (p.user_token_version.unwrap_or(0) == member.token_version).then_some((p.server_user_id, p.gryt_user_id))
}

/// A file just uploaded is usually written out within a second or two, so a read waits for it.
/// Some(None) is the worker giving up on it, None is still waiting at the deadline.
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

/// The file, chunk by chunk, so a large video is never held in memory.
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

pub(crate) async fn read(state: Arc<State>, file_id: String, raw_query: Option<String>, host: String, range_header: Option<String>, head: bool) -> Response<Body> {
    if crate::storage::disabled() {
        return json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "s3_disabled", "message": "File uploads are turned off on this server. Let whoever runs it know if you need them." }));
    }
    let Some(db) = &state.db else { return json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "unavailable" })) };
    let q = query(raw_query.as_deref());
    let found = {
        let db = db.lock().unwrap();
        // Before the lookup, so an unauthenticated caller can't use the 404 to learn which ids exist.
        let Some((sid, gryt)) = reader(&state, &db, &q, &file_id, &host) else {
            return json(StatusCode::UNAUTHORIZED, json!({ "error": "auth_required", "message": "A signed link or file token is required to read uploads." }));
        };
        // Somebody else's file answers exactly like no file.
        match crate::files::read_verdict(&db, &file_id, Some(&sid), Some(&gryt)) {
            crate::files::Verdict::Undetermined => return json(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "unavailable", "message": "Could not check that just now. Try again in a moment." })),
            crate::files::Verdict::Denied => None,
            crate::files::Verdict::Allowed => file(&db, &file_id).ok().flatten(),
        }
    };
    let Some(found) = found else { return json(StatusCode::NOT_FOUND, json!({ "error": "File not found" })) };
    if found.deleted {
        return json(StatusCode::GONE, json!({ "error": "file_deleted", "message": "This file was deleted." }));
    }
    let meta = match out_of_quarantine(&state, &file_id, found).await {
        Ok(Some(Some(m))) => m,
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
    let thumb = q.get("thumb").cloned().flatten().as_deref() == Some("1");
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
        Some(k) => Some(lookup(k).unwrap_or("image/avif").to_string()),
        None => meta.mime.clone().filter(|m| !m.is_empty()),
    };
    let mut r = Response::new(if head { crate::http::full(Bytes::new()) } else { stream(f, len) });
    if let Some(t) = &content_type {
        set(&mut r, "content-type", t);
    }
    // `private`: the URL carries a credential, and a shared cache would hand the file to whoever asked next.
    set(&mut r, "cache-control", "private, max-age=60");
    set(&mut r, "accept-ranges", "bytes");
    // Uploads share the API's origin, so a document that ran here would run with the session.
    set(&mut r, "x-content-type-options", "nosniff");
    set(&mut r, "content-security-policy", "default-src 'none'; sandbox");
    if q.get("download").cloned().flatten().as_deref() == Some("1") || !inline_safe(content_type.as_deref()) {
        let name = meta.original_name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{file_id}.{}", meta.mime.as_deref().and_then(extension).unwrap_or("bin")));
        set(&mut r, "content-disposition", &format!("attachment; filename=\"{}\"", name.replace('"', "\\\"")));
    }
    if let Some(cr) = content_range {
        *r.status_mut() = StatusCode::PARTIAL_CONTENT;
        set(&mut r, "content-range", &cr);
    }
    set(&mut r, "content-length", &len.to_string());
    r
}

/// What TS's error handler makes of the storage's `NoSuchKey`.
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
}

fn with_db(state: &State, f: impl FnOnce(&rusqlite::Connection) -> Result<Response<Body>, Response<Body>>) -> Response<Body> {
    let Some(db) = &state.db else { return crate::http::json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" })) };
    f(&db.lock().unwrap()).unwrap_or_else(|res| res)
}

fn failed(e: rusqlite::Error) -> Response<Body> {
    eprintln!("{e}");
    crate::http::json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": e.to_string() }))
}

/// Same permission as setting one, or "reset to default" walks around the gate. The old file stays.
pub(crate) fn delete_avatar(state: &State, auth: Option<&str>, host: &str) -> Response<Body> {
    with_db(state, |db| {
        let p = crate::api::bearer(state, db, auth, host)?;
        crate::api::may(db, &p, "change_avatar")?;
        db.execute("UPDATE users SET avatar_file_id = ? WHERE server_user_id = ?", rusqlite::params![None::<String>, p.server_user_id]).map_err(failed)?;
        Ok(crate::http::json(StatusCode::OK, &json!({ "ok": true })))
    })
}

/// Ungated, unlike the avatar: losing the upload permission mustn't strand a banner.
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
