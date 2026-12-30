use std::sync::atomic::Ordering;

use gryt_image_worker::reencode::{Use, reencode};
use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::http::{Res, State, json};
use crate::socket::Conn;

const MOST: usize = 100;
const IMAGE_MAX: u64 = 10 * 1024 * 1024;
const UPLOAD_MAX: i64 = 200 * 1024 * 1024;

fn list(db: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut st = db.prepare("SELECT b.id, b.file_id, b.name, b.grp, f.palette FROM browser_backgrounds b LEFT JOIN files f ON f.file_id = b.file_id ORDER BY b.position")?;
    st.query_map([], |r| {
        let palette = r.get::<_, Option<String>>(4)?.and_then(|p| serde_json::from_str::<Value>(&p).ok()).unwrap_or(Value::Null);
        Ok(json!({ "id": r.get::<_, String>(0)?, "fileId": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?, "group": r.get::<_, String>(3)?, "palette": palette }))
    })?
    .collect()
}

pub(crate) fn send(db: &Connection, conn: &Conn) {
    match list(db) {
        Ok(items) => conn.emit("browser:backgrounds", Value::Array(items)),
        Err(e) => eprintln!("[backgrounds] Could not list {e}"),
    }
}

fn announce(state: &State) {
    let Some(db) = &state.db else { return };
    let items = match list(&db.lock().unwrap()) {
        Ok(items) => Value::Array(items),
        Err(e) => return eprintln!("[backgrounds] Could not list {e}"),
    };
    crate::roles_admin::to_verified(state, "browser:backgrounds", items);
}

// "02-Spring" reads as "Spring" and "34-Mushroom-Walk" as "Mushroom Walk"; the number only sorts.
fn label(raw: &str) -> String {
    let rest = raw.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['-', '_', ' ', '.']);
    let words = if rest.is_empty() { raw } else { rest }.replace(['-', '_'], " ");
    words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(64).collect()
}

fn stem(file: &str) -> &str {
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

fn image_mime(file: &str) -> Option<&'static str> {
    match file.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

struct Entry {
    data: Vec<u8>,
    mime: String,
    name: String,
    group: String,
}

fn collect(form: &crate::upload_post::Form) -> Vec<Entry> {
    let loose_group = form.text("group").map(|g| label(g.trim())).unwrap_or_default();
    let mut out = Vec::new();
    for f in &form.files {
        let zip = matches!(f.mime.as_str(), "application/zip" | "application/x-zip" | "application/x-zip-compressed") || f.name.to_lowercase().ends_with(".zip");
        if zip {
            let Some(mut list) = std::fs::read(&**f.path).ok().and_then(|b| crate::zip::unzip(&b)) else {
                eprintln!("[backgrounds] Could not read zip {}", f.name);
                continue;
            };
            list.sort_by(|a, b| a.0.cmp(&b.0));
            for (path, data) in list {
                if path.starts_with("__MACOSX/") || path.ends_with('/') || data.is_empty() || data.len() as u64 > IMAGE_MAX {
                    continue;
                }
                let file = path.rsplit('/').next().unwrap_or(&path);
                let Some(mime) = image_mime(file) else { continue };
                let group = path.rsplit('/').nth(1).map_or_else(|| label(stem(&f.name)), label);
                out.push(Entry { name: label(stem(file)), data, mime: mime.into(), group });
            }
        } else if f.mime.starts_with("image/") && f.size > 0 && f.size <= IMAGE_MAX {
            let Ok(data) = std::fs::read(&**f.path) else { continue };
            out.push(Entry { name: label(stem(&f.name)), data, mime: f.mime.clone(), group: loose_group.clone() });
        }
    }
    out
}

struct Shrunk {
    body: Vec<u8>,
    mime: String,
    ext: String,
    width: Option<i64>,
    height: Option<i64>,
    palette: Option<String>,
}

async fn shrink(state: &State, bytes: &[u8], mime: &str) -> Result<Shrunk, String> {
    if crate::upload_post::BACKGROUNDS.load(Ordering::Relaxed) {
        let w = crate::upload_post::through_worker(state, bytes, mime, "backgrounds").await?;
        return Ok(Shrunk { body: w.body, mime: w.mime, ext: w.ext, width: w.width, height: w.height, palette: w.palette });
    }
    crate::image_check::in_process().map_err(String::from)?;
    let bytes = bytes.to_vec();
    let out = tokio::task::spawn_blocking(move || {
        crate::image_check::validate(&bytes, false).map_err(String::from)?;
        std::panic::catch_unwind(|| reencode(&bytes, Use::Background)).unwrap_or_else(|_| Err("could not decode".into()))
    })
    .await
    .map_err(|e| e.to_string())??;
    let palette = out.palette.as_deref().map(|p| gryt_image_worker::colour::to_json(p).to_string());
    Ok(Shrunk { body: out.body, mime: out.mime.into(), ext: out.ext.into(), width: Some(out.width.into()), height: Some(out.height.into()), palette })
}

fn keep(state: &State, e: &Entry, s: &Shrunk, by: &str) -> Result<String, String> {
    let file_id = crate::db::members::random_uuid();
    let key = format!("backgrounds/{file_id}.{}", s.ext);
    crate::upload_post::put_bytes(&state.cfg.data_dir, &key, &s.body, &s.mime).map_err(|e| e.to_string())?;
    let db = state.db.as_ref().ok_or("no database")?.lock().unwrap();
    let now = crate::time::iso_now();
    let id = crate::db::members::random_uuid();
    let stored = db
        .execute(
            "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at, palette) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, ?, NULL, ?, ?, ?)",
            rusqlite::params![file_id, key, s.mime, s.body.len() as i64, s.width, s.height, e.name, by, now, s.palette],
        )
        .and_then(|_| {
            db.execute(
                "INSERT INTO browser_backgrounds (id, file_id, name, grp, added_by, added_at, position) VALUES (?, ?, ?, ?, ?, ?, (SELECT COALESCE(MAX(position), 0) + 1 FROM browser_backgrounds))",
                rusqlite::params![id, file_id, e.name, e.group, by, now],
            )
        });
    if let Err(err) = stored {
        let _ = crate::storage::remove(&state.cfg.data_dir, &key);
        return Err(err.to_string());
    }
    Ok(id)
}

fn error(status: StatusCode, code: &str, message: &str) -> Res {
    json(status, &json!({ "error": code, "message": message }))
}

async fn upload(state: &State, req: Request<Incoming>) -> Res {
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let (auth, host) = (header("authorization"), header("host").unwrap_or("unknown".into()));
    let Some(db) = &state.db else { return error(StatusCode::INTERNAL_SERVER_ERROR, "no_database", "No database.") };
    let checked = (|| {
        let db = db.lock().unwrap();
        let p = crate::api::bearer(state, &db, auth.as_deref(), &host)?;
        crate::api::may(&db, &p, "manage_server")?;
        let cfg = crate::db::members::server_config(&db).ok().flatten();
        if let Some(res) = crate::upload_post::refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode), 0).unwrap_or(None) {
            return Err(res);
        }
        let have: i64 = db.query_row("SELECT count(*) FROM browser_backgrounds", [], |r| r.get(0)).unwrap_or(0);
        Ok((p, MOST.saturating_sub(have as usize)))
    })();
    let (p, room) = match checked {
        Ok(v) => v,
        Err(res) => return crate::upload_post::unread(req, res),
    };
    if room == 0 {
        return crate::upload_post::unread(req, error(StatusCode::CONFLICT, "too_many", &format!("A server can have {MOST} backgrounds.")));
    }
    let form = match crate::upload_post::read_fields(req, UPLOAD_MAX, &[("file", None), ("files", None)]).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    if let Some(res) = crate::upload_post::over_quota(state, &form) {
        return res;
    }
    let entries = collect(&form);
    if entries.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no_valid_files", "No pictures found. Backgrounds can be PNG, JPEG, WebP or AVIF, up to 10 MB each.");
    }
    let mut results = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if i >= room {
            results.push(json!({ "name": e.name, "group": e.group, "ok": false, "error": "too_many" }));
            continue;
        }
        let kept = match shrink(state, &e.data, &e.mime.to_lowercase()).await {
            Ok(s) => keep(state, e, &s, &p.server_user_id),
            Err(err) => Err(err),
        };
        match kept {
            Ok(id) => results.push(json!({ "id": id, "name": e.name, "group": e.group, "ok": true })),
            Err(err) => {
                eprintln!("[backgrounds] Could not keep {} {err}", e.name);
                results.push(json!({ "name": e.name, "group": e.group, "ok": false, "error": "processing_failed" }));
            }
        }
    }
    let ok = results.iter().any(|r| r["ok"] == true);
    if ok {
        announce(state);
    }
    json(if ok { StatusCode::CREATED } else { StatusCode::BAD_REQUEST }, &json!({ "results": results }))
}

pub(crate) async fn route(state: &State, req: Request<Incoming>, rest: &str) -> Res {
    if req.method() == Method::POST && rest.trim_end_matches('/').is_empty() {
        return upload(state, req).await;
    }
    let res = crate::http::cannot(req.method(), &format!("/api/browser/backgrounds{rest}"));
    crate::upload_post::unread(req, res)
}

pub(crate) fn remove(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let removed = {
        let db = db.lock().unwrap();
        if !crate::presence::socket_may(state, &db, conn, "manage_server") {
            return conn.emit("browser:error", json!({ "error": "forbidden", "message": "You need Manage server to change the browser backgrounds." }));
        }
        let ids = p["ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).take(MOST).collect::<Vec<_>>()).unwrap_or_default();
        let mut files = Vec::new();
        for id in ids {
            let gone = db.query_row("SELECT file_id FROM browser_backgrounds WHERE id = ?", [id], |r| r.get::<_, String>(0)).optional().and_then(|f| {
                db.execute("DELETE FROM browser_backgrounds WHERE id = ?", [id])?;
                Ok(f)
            });
            match gone {
                Ok(Some(f)) => files.push(f),
                Ok(None) => {}
                Err(e) => eprintln!("[backgrounds] Could not remove {id} {e}"),
            }
        }
        if let Err(e) = crate::media::delete_unreferenced(&db, &state.cfg.data_dir, &files) {
            eprintln!("[backgrounds] Could not free files {e}");
        }
        !files.is_empty()
    };
    if removed {
        announce(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_kept_background_is_listed_and_outlives_the_sweep_until_removed() {
        let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
        let mut cfg = crate::Config::from_map(&Default::default());
        cfg.data_dir = dir.clone();
        let state = State::new(cfg, Some(crate::db::open(&dir).unwrap()));
        let mut png = Vec::new();
        image::RgbImage::from_pixel(3000, 1000, image::Rgb([20, 120, 200])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let e = Entry { data: png, mime: "image/png".into(), name: "Blue".into(), group: "Sky".into() };
        let s = shrink(&state, &e.data, &e.mime).await.unwrap();
        assert_eq!((s.width, s.height), (Some(2560), Some(853)));
        let id = keep(&state, &e, &s, "u1").unwrap();
        let db = state.db.as_ref().unwrap().lock().unwrap();
        let got = list(&db).unwrap();
        assert_eq!((got[0]["id"].as_str(), got[0]["name"].as_str(), got[0]["group"].as_str()), (Some(id.as_str()), Some("Blue"), Some("Sky")));
        assert!(got[0]["palette"].as_array().is_some_and(|p| !p.is_empty()));
        let file = got[0]["fileId"].as_str().unwrap().to_string();
        crate::media::sweep(&db, &dir, crate::time::now_ms() + 86_400_000, 0).unwrap();
        assert!(crate::db::messages::file_row(&db, &file).unwrap().is_some());
        db.execute("DELETE FROM browser_backgrounds", []).unwrap();
        assert_eq!(crate::media::delete_unreferenced(&db, &dir, std::slice::from_ref(&file)).unwrap().0, 1);
        drop(db);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn names_and_groups_drop_the_number_and_the_dashes() {
        assert_eq!(label("02-Spring"), "Spring");
        assert_eq!(label(stem("34-Mushroom-Walk.webp")), "Mushroom Walk");
        assert_eq!(label("Gryt_City  night"), "Gryt City night");
        assert_eq!(label("2049"), "2049");
        assert_eq!(image_mime("a.WEBP"), Some("image/webp"));
        assert_eq!(image_mime("a.svg"), None);
    }
}
