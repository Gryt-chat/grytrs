use std::sync::Arc;
use std::sync::atomic::Ordering;

use gryt_image_worker::reencode::{Use, reencode};
use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::auth::tokens::TokenPayload;
use crate::http::{Res, State, json};
use crate::socket::Conn;

const MOST: usize = 500;
const IMAGE_MAX: u64 = 10 * 1024 * 1024;
const UPLOAD_MAX: i64 = 200 * 1024 * 1024;

struct Pack {
    id: &'static str,
    name: &'static str,
    model: &'static str,
    zips: &'static [(&'static str, &'static str, usize)],
}

// Only these are ever fetched, and each zip must match its pinned sha256 and size.
const PACKS: &[Pack] = &[
    Pack {
        id: "gryt-city",
        name: "Gryt City",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/gryt-city-01-city.zip", "215babdaefb61fa3d10638f3ecf1bb4960bf7563286e2c0ee198d8ee6d3169e0", 431_954),
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/gryt-city-02-spring.zip", "3e8590340569acf1e117972b6bc50ff8065f26f7f9d69a910889748eb140ec28", 1_306_636),
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/gryt-city-03-summer.zip", "4456675a0beb7db136624cb3214a1e627d55eaa809dba27ee7cf757fd0114209", 1_207_108),
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/gryt-city-04-autumn.zip", "c85dfc04ca3d3bf74e2b27ba01467e7cb0480f747b669d2565700df93696f1f0", 1_316_110),
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/gryt-city-05-winter.zip", "2674a92249345642ae53f9b868cae295438a8c8f00c6cde4accbf11bc13dfeac", 1_436_076),
        ],
    },
    Pack {
        id: "medieval-kingdom",
        name: "Medieval Kingdom",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/medieval-kingdom.zip", "378ba4c4e1b989acf2ce84f33535fd71088cfe8af13ce6243e437f6431781a4e", 1_910_248),
        ],
    },
    Pack {
        id: "nordic-fantasy",
        name: "Nordic Fantasy",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/nordic-fantasy.zip", "b63560790faf9bbede33f8a6d76751252d2eff9b59c3a6a95963e0cba8d9fed6", 2_647_508),
        ],
    },
    Pack {
        id: "magical-adventures",
        name: "Magical Adventures",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/magical-adventures.zip", "38103e8175a54fec4c8f40e93db0b6bb9cf9915e7318e333364961fe31ff13e6", 2_384_464),
        ],
    },
    Pack {
        id: "wizard-academy",
        name: "Wizard Academy",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/wizard-academy.zip", "2e029ac3481d04c5a920031674324c494d6892a3375506080f5ec85f640ad9e9", 2_392_608),
        ],
    },
    Pack {
        id: "pirates",
        name: "Pirates",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/pirates.zip", "8011e3febda7b1b12ad40c1e3f65abcca22319da8b39879c5be859d59998babc", 2_480_548),
        ],
    },
    Pack {
        id: "cyberpunk-gryt",
        name: "Cyberpunk Gryt",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/cyberpunk-gryt.zip", "c5a7ae32c196868849d7d1b5b1a2c12e56dc42e8645a5f6114ba43a8587bad16", 2_296_574),
        ],
    },
    Pack {
        id: "space-adventures",
        name: "Space Adventures",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/space-adventures.zip", "1cf0fae4088cf0b68d2f3d1c645eeeba07258929ffa905b36999b2940fd0e835", 1_412_570),
        ],
    },
    Pack {
        id: "around-the-world",
        name: "Around the World",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/around-the-world.zip", "1ca36b40e40075c8c33d23fee05f8ed9fc95173ba7e3af1991676fe24257f7f5", 3_099_844),
        ],
    },
    Pack {
        id: "celebrations",
        name: "Celebrations",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/celebrations.zip", "75f85b80933af4ae51129bd09bc85bc8bb8111004eaffa50861b20c18824d46b", 3_347_382),
        ],
    },
    Pack {
        id: "little-gryts",
        name: "Little Gryts",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/little-gryts.zip", "a787069b7048dd78b19224b5a0f191cb50800878bb9c1fb10ccd1def2e9440bd", 3_189_864),
        ],
    },
    Pack {
        id: "gryt-after-dark",
        name: "Gryt After Dark",
        model: "Astra 6.3 Medium",
        zips: &[
            ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/gryt-after-dark.zip", "94a065d896959067efd442a30f782b9838ba881fb31f86a48f5701ccf112cb15", 2_981_064),
        ],
    },
];
const PACKS_REPO: &str = "https://github.com/Gryt-chat/backgrounds";
// A small copy of every picture in them, by pack, group and name as in the packs, and one cover for each.
const PREVIEWS: (&str, &str, usize) = ("https://github.com/Gryt-chat/backgrounds/releases/download/gryt-worlds-1/previews.zip", "65fabe2dcfdbe534c8a4a1d8d0b07f0ed273ad3373e5aad3fe499271cfd87e13", 3_953_554);
const COVER: &str = "cover";

struct Preview {
    pack: String,
    // Empty for the cover.
    group: String,
    name: String,
    data: Vec<u8>,
}

static SMALL: tokio::sync::Mutex<Option<std::sync::Arc<Vec<Preview>>>> = tokio::sync::Mutex::const_new(None);
// Packs being added now, and whether somebody has stopped one.
static ADDING: std::sync::Mutex<Vec<(&'static str, bool)>> = std::sync::Mutex::new(vec![]);

fn read_previews(zip: &[u8]) -> Vec<Preview> {
    let mut list = crate::zip::unzip(zip).unwrap_or_default();
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let one = |(path, data): (String, Vec<u8>)| {
        let parts: Vec<&str> = path.split('/').collect();
        let (pack, group, file) = match parts[..] {
            [pack, file] if stem(file) == COVER => (pack, String::new(), file),
            [pack, group, file] => (pack, label(group), file),
            _ => return None,
        };
        (!data.is_empty() && image_mime(file).is_some()).then(|| Preview { pack: pack.into(), group, name: label(stem(file)), data })
    };
    list.into_iter().filter_map(one).collect()
}

async fn previews() -> std::sync::Arc<Vec<Preview>> {
    let mut kept = SMALL.lock().await;
    if let Some(p) = &*kept {
        return p.clone();
    }
    match fetch_zip(PREVIEWS.0, PREVIEWS.1, PREVIEWS.2).await {
        Ok(zip) => kept.insert(std::sync::Arc::new(read_previews(&zip))).clone(),
        Err(e) => {
            eprintln!("[backgrounds] No previews {e}");
            Default::default()
        }
    }
}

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
            if !std::fs::read(&**f.path).is_ok_and(|b| from_zip(&b, &f.name, &mut out)) {
                eprintln!("[backgrounds] Could not read zip {}", f.name);
            }
        } else if f.mime.starts_with("image/") && f.size > 0 && f.size <= IMAGE_MAX {
            let Ok(data) = std::fs::read(&**f.path) else { continue };
            out.push(Entry { name: label(stem(&f.name)), data, mime: f.mime.clone(), group: loose_group.clone() });
        }
    }
    out
}

fn from_zip(bytes: &[u8], zip_name: &str, out: &mut Vec<Entry>) -> bool {
    let Some(mut list) = crate::zip::unzip(bytes) else { return false };
    list.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, data) in list {
        if path.starts_with("__MACOSX/") || path.ends_with('/') || data.is_empty() || data.len() as u64 > IMAGE_MAX {
            continue;
        }
        let file = path.rsplit('/').next().unwrap_or(&path);
        let Some(mime) = image_mime(file) else { continue };
        let group = path.rsplit('/').nth(1).map_or_else(|| label(stem(zip_name)), label);
        out.push(Entry { name: label(stem(file)), data, mime: mime.into(), group });
    }
    true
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

fn allowed(state: &State, req: &Request<Incoming>) -> Result<(TokenPayload, usize), Res> {
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let (auth, host) = (header("authorization"), header("host").unwrap_or("unknown".into()));
    let Some(db) = &state.db else { return Err(error(StatusCode::INTERNAL_SERVER_ERROR, "no_database", "No database.")) };
    let db = db.lock().unwrap();
    let p = crate::api::bearer(state, &db, auth.as_deref(), &host)?;
    crate::api::may(&db, &p, "manage_server")?;
    let cfg = crate::db::members::server_config(&db).ok().flatten();
    if let Some(res) = crate::upload_post::refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode), 0).unwrap_or(None) {
        return Err(res);
    }
    let have: i64 = db.query_row("SELECT count(*) FROM browser_backgrounds", [], |r| r.get(0)).unwrap_or(0);
    let room = MOST.saturating_sub(have as usize);
    if room == 0 {
        return Err(error(StatusCode::CONFLICT, "too_many", &format!("A server can have {MOST} backgrounds.")));
    }
    Ok((p, room))
}

async fn upload(state: &Arc<State>, req: Request<Incoming>) -> Res {
    let (p, room) = match allowed(state, &req) {
        Ok(v) => v,
        Err(res) => return crate::upload_post::unread(req, res),
    };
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
    import(state, entries, false, room, &p.server_user_id, None).await
}

// A pack's pictures are ready to show, and are the ones its pinned sha256 says.
fn as_it_is(data: Vec<u8>, mime: String) -> Result<Shrunk, String> {
    let (_, ext) = mime.split_once('/').ok_or("no kind")?;
    let picture = gryt_image_worker::decode::still(&data, gryt_image_worker::decode::format(&data)?, true)?.img;
    let palette = gryt_image_worker::colour::to_json(&gryt_image_worker::colour::palette(&picture)).to_string();
    let ext = ext.into();
    Ok(Shrunk { body: data, mime, ext, width: Some(picture.width().into()), height: Some(picture.height().into()), palette: Some(palette) })
}

// It goes on by itself: a proxy may give up on the request long before a slow server is done.
async fn import(state: &Arc<State>, entries: Vec<Entry>, ready: bool, room: usize, by: &str, busy: Option<Busy>) -> Res {
    let (state, by) = (state.clone(), by.to_string());
    let work = tokio::spawn(async move { import_all(&state, &entries, ready, room, &by, &|| busy.as_ref().is_some_and(|b| Busy::stopped(b.0))).await });
    work.await.unwrap_or_else(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "processing_failed", "The server couldn't keep the pictures."))
}

async fn import_all(state: &State, entries: &[Entry], ready: bool, room: usize, by: &str, stopped: &(dyn Fn() -> bool + Sync)) -> Res {
    let mut results = Vec::new();
    let mut told = std::time::Instant::now();
    for (i, e) in entries.iter().enumerate() {
        if stopped() {
            break;
        }
        if i >= room {
            results.push(json!({ "name": e.name, "group": e.group, "ok": false, "error": "too_many" }));
            continue;
        }
        let made = if ready {
            let (data, mime) = (e.data.clone(), e.mime.clone());
            tokio::task::spawn_blocking(move || as_it_is(data, mime)).await.unwrap_or_else(|e| Err(e.to_string()))
        } else { shrink(state, &e.data, &e.mime.to_lowercase()).await };
        let kept = match made {
            Ok(_) if stopped() => break,
            Ok(s) => keep(state, e, &s, by),
            Err(err) => Err(err),
        };
        match kept {
            Ok(id) => {
                results.push(json!({ "id": id, "name": e.name, "group": e.group, "ok": true }));
                // So everybody sees how far it has come.
                if told.elapsed().as_millis() > 900 {
                    told = std::time::Instant::now();
                    announce(state);
                }
            }
            Err(err) => {
                eprintln!("[backgrounds] Could not keep {} {err}", e.name);
                results.push(json!({ "name": e.name, "group": e.group, "ok": false, "error": "processing_failed" }));
            }
        }
    }
    if stopped() {
        let ids: Vec<&str> = results.iter().filter_map(|r| r["id"].as_str()).collect();
        if let Some(db) = &state.db {
            take_away(state, &db.lock().unwrap(), &ids);
        }
        announce(state);
        return json(StatusCode::OK, &json!({ "results": [] }));
    }
    let ok = results.iter().any(|r| r["ok"] == true);
    if ok {
        announce(state);
    }
    json(if ok { StatusCode::CREATED } else { StatusCode::BAD_REQUEST }, &json!({ "results": results }))
}

fn manages(state: &State, req: &Request<Incoming>) -> Result<(), Res> {
    let header = |k: &str| req.headers().get(k).and_then(|v| v.to_str().ok());
    let Some(db) = &state.db else { return Err(error(StatusCode::INTERNAL_SERVER_ERROR, "no_database", "No database.")) };
    let db = db.lock().unwrap();
    let p = crate::api::bearer(state, &db, header("authorization"), header("host").unwrap_or("unknown"))?;
    crate::api::may(&db, &p, "manage_server")
}

fn packs(small: &[Preview]) -> Value {
    use base64::Engine as _;
    let written = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d);
    let list: Vec<Value> = PACKS
        .iter()
        .map(|p| {
            let of = || small.iter().filter(|s| s.pack == p.id);
            let pictures: Vec<Value> = of().filter(|s| !s.group.is_empty()).map(|s| json!([s.group, s.name])).collect();
            json!({ "id": p.id, "name": p.name, "model": p.model, "repo": PACKS_REPO, "bytes": p.zips.iter().map(|z| z.2).sum::<usize>(), "pictures": pictures, "cover": of().find(|s| s.group.is_empty()).map(|s| written(&s.data)) })
        })
        .collect();
    json!({ "packs": list })
}

// What's in one pack, small enough to look through before it's added.
fn looks(small: &[Preview], pack: &str) -> Value {
    use base64::Engine as _;
    let list: Vec<Value> = small.iter().filter(|s| s.pack == pack && !s.group.is_empty()).map(|s| json!({ "group": s.group, "name": s.name, "data": base64::engine::general_purpose::STANDARD.encode(&s.data) })).collect();
    json!({ "pictures": list })
}

async fn fetch_zip(url: &str, sha256: &str, size: usize) -> Result<Vec<u8>, String> {
    use sha2::{Digest, Sha256};
    let got = crate::safe_fetch::get(url, "application/zip", crate::safe_fetch::Limit::Refuse(size)).await.map_err(|f| match f {
        crate::safe_fetch::Failure::Blocked => "blocked".to_string(),
        crate::safe_fetch::Failure::TooLarge => "too large".to_string(),
        crate::safe_fetch::Failure::Failed(e) => e,
    })?;
    if got.status != 200 {
        return Err(format!("status {}", got.status));
    }
    let hash: String = Sha256::digest(&got.body).iter().map(|b| format!("{b:02x}")).collect();
    if got.body.len() != size || hash != sha256 {
        return Err("does not match the pinned sha256".into());
    }
    Ok(got.body)
}

async fn add_pack(state: &Arc<State>, req: Request<Incoming>, id: &str) -> Res {
    let (p, room) = match allowed(state, &req) {
        Ok(v) => v,
        Err(res) => return crate::upload_post::unread(req, res),
    };
    // Only one of its pictures, by its place in the pack.
    let only = req.uri().query().and_then(|q| q.strip_prefix("only=")).and_then(|n| n.parse::<usize>().ok());
    drop(req);
    let Some(pack) = PACKS.iter().find(|p| p.id == id) else { return error(StatusCode::NOT_FOUND, "no_such_pack", "There's no pack with that id.") };
    let busy = if only.is_none() { Busy::start(pack.id) } else { None };
    if only.is_none() && busy.is_none() {
        return error(StatusCode::CONFLICT, "already_adding", "That pack is being added already.");
    }
    let mut entries = Vec::new();
    for &(url, sha256, size) in pack.zips {
        let read = match fetch_zip(url, sha256, size).await {
            Ok(bytes) => from_zip(&bytes, url.rsplit('/').next().unwrap_or(url), &mut entries),
            Err(e) => return error(StatusCode::BAD_GATEWAY, "pack_failed", &format!("Could not download {}: {e}", pack.name)),
        };
        if !read {
            return error(StatusCode::BAD_GATEWAY, "pack_failed", &format!("Could not read {}.", pack.name));
        }
    }
    let have: Vec<(String, String)> = {
        let Some(db) = &state.db else { return error(StatusCode::INTERNAL_SERVER_ERROR, "no_database", "No database.") };
        let db = db.lock().unwrap();
        let mut st = match db.prepare("SELECT name, grp FROM browser_backgrounds") {
            Ok(st) => st,
            Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, "db_error", &e.to_string()),
        };
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map(|rows| rows.flatten().collect()).unwrap_or_default()
    };
    if let Some(n) = only {
        entries = entries.into_iter().nth(n).into_iter().collect();
    }
    entries.retain(|e| !have.iter().any(|(n, g)| *n == e.name && *g == e.group));
    if entries.is_empty() {
        return json(StatusCode::OK, &json!({ "results": [] }));
    }
    import(state, entries, true, room, &p.server_user_id, busy).await
}

struct Busy(&'static str);

impl Busy {
    fn start(id: &'static str) -> Option<Busy> {
        let mut all = ADDING.lock().unwrap();
        let free = !all.iter().any(|(p, _)| *p == id);
        free.then(|| {
            all.push((id, false));
            Busy(id)
        })
    }

    fn stopped(id: &str) -> bool {
        ADDING.lock().unwrap().iter().any(|(p, stop)| *p == id && *stop)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        ADDING.lock().unwrap().retain(|(p, _)| *p != self.0);
    }
}

pub(crate) async fn route(state: &Arc<State>, req: Request<Incoming>, rest: &str) -> Res {
    let rest = rest.trim_end_matches('/');
    if req.method() == Method::POST && rest.is_empty() {
        return upload(state, req).await;
    }
    if req.method() == Method::GET && (rest == "/packs" || rest.starts_with("/packs/")) {
        return match manages(state, &req) {
            Ok(()) => {
                let small = previews().await;
                json(StatusCode::OK, &rest.strip_prefix("/packs/").map_or_else(|| packs(&small), |id| looks(&small, id)))
            }
            Err(res) => res,
        };
    }
    if req.method() == Method::POST
        && let Some(id) = rest.strip_prefix("/packs/")
    {
        let id = id.to_string();
        return add_pack(state, req, &id).await;
    }
    let res = crate::http::cannot(req.method(), &format!("/api/browser/backgrounds{rest}"));
    crate::upload_post::unread(req, res)
}

fn take_away(state: &State, db: &Connection, ids: &[&str]) -> bool {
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
    if let Err(e) = crate::media::delete_unreferenced(db, &state.cfg.data_dir, &files) {
        eprintln!("[backgrounds] Could not free files {e}");
    }
    !files.is_empty()
}

pub(crate) fn remove(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let removed = {
        let db = db.lock().unwrap();
        if !crate::presence::socket_may(state, &db, conn, "manage_server") {
            return conn.emit("browser:error", json!({ "error": "forbidden", "message": "You need Manage server to change the browser backgrounds." }));
        }
        // Whoever adds it takes away what has come.
        if let Some(pack) = p["stop"].as_str() {
            ADDING.lock().unwrap().iter_mut().filter(|(id, _)| *id == pack).for_each(|(_, stop)| *stop = true);
        }
        let ids = p["ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).take(MOST).collect::<Vec<_>>()).unwrap_or_default();
        take_away(state, &db, &ids)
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
    fn a_packs_picture_is_kept_byte_for_byte() {
        let mut png = Vec::new();
        image::RgbImage::from_pixel(32, 18, image::Rgb([200, 30, 30])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let kept = as_it_is(png.clone(), "image/png".into()).unwrap();
        assert_eq!((kept.body == png, kept.ext.as_str(), kept.width, kept.height), (true, "png", Some(32), Some(18)));
        assert!(kept.palette.unwrap().contains("#c81e1e") && as_it_is(b"junk".to_vec(), "image/png".into()).is_err());
    }

    #[test]
    fn a_pack_zip_reads_as_named_pictures_in_its_folder_group() {
        let mut out = Vec::new();
        let zip: &[u8] = &[80, 75, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 158, 93, 131, 22, 220, 140, 1, 0, 0, 0, 1, 0, 0, 0, 33, 0, 0, 0, 48, 53, 45, 87, 105, 110, 116, 101, 114, 47, 52, 52, 45, 78, 111, 114, 116, 104, 101, 114, 110, 45, 76, 105, 103, 104, 116, 115, 46, 119, 101, 98, 112, 120, 80, 75, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 158, 93, 21, 38, 219, 251, 1, 0, 0, 0, 1, 0, 0, 0, 20, 0, 0, 0, 48, 53, 45, 87, 105, 110, 116, 101, 114, 47, 114, 101, 97, 100, 109, 101, 46, 116, 120, 116, 121, 80, 75, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 158, 93, 175, 119, 210, 98, 1, 0, 0, 0, 1, 0, 0, 0, 28, 0, 0, 0, 95, 95, 77, 65, 67, 79, 83, 88, 47, 48, 53, 45, 87, 105, 110, 116, 101, 114, 47, 46, 95, 52, 52, 46, 119, 101, 98, 112, 122, 80, 75, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 158, 93, 131, 22, 220, 140, 1, 0, 0, 0, 1, 0, 0, 0, 33, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 0, 0, 0, 0, 48, 53, 45, 87, 105, 110, 116, 101, 114, 47, 52, 52, 45, 78, 111, 114, 116, 104, 101, 114, 110, 45, 76, 105, 103, 104, 116, 115, 46, 119, 101, 98, 112, 80, 75, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 158, 93, 21, 38, 219, 251, 1, 0, 0, 0, 1, 0, 0, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 64, 0, 0, 0, 48, 53, 45, 87, 105, 110, 116, 101, 114, 47, 114, 101, 97, 100, 109, 101, 46, 116, 120, 116, 80, 75, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 158, 93, 175, 119, 210, 98, 1, 0, 0, 0, 1, 0, 0, 0, 28, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 1, 115, 0, 0, 0, 95, 95, 77, 65, 67, 79, 83, 88, 47, 48, 53, 45, 87, 105, 110, 116, 101, 114, 47, 46, 95, 52, 52, 46, 119, 101, 98, 112, 80, 75, 5, 6, 0, 0, 0, 0, 3, 0, 3, 0, 219, 0, 0, 0, 174, 0, 0, 0, 0, 0];
        assert!(from_zip(zip, "gryt-city-05-winter.zip", &mut out));
        assert_eq!(out.iter().map(|e| (e.name.as_str(), e.group.as_str(), e.mime.as_str())).collect::<Vec<_>>(), [("Northern Lights", "Winter", "image/webp")]);
        assert!(!from_zip(b"not a zip", "x.zip", &mut out));
        assert!(PACKS.iter().flat_map(|p| p.zips).chain([&PREVIEWS]).all(|z| z.0.starts_with(PACKS_REPO) && z.1.len() == 64 && z.2 > 0));
    }

    #[test]
    fn previews_are_told_by_pack_with_their_cover_first() {
        let one = |pack: &str, group: &str, name: &str| Preview { pack: pack.into(), group: group.into(), name: name.into(), data: vec![1] };
        let small = [one("gryt-city", "", "cover"), one("gryt-city", "Winter", "Northern Lights"), one("other", "Winter", "Not this")];
        let got = packs(&small);
        assert_eq!((&got["packs"][0]["pictures"], &got["packs"][0]["cover"]), (&json!([["Winter", "Northern Lights"]]), &json!("AQ==")));
        assert_eq!(looks(&small, "gryt-city"), json!({ "pictures": [{ "group": "Winter", "name": "Northern Lights", "data": "AQ==" }] }));
    }

    #[test]
    fn a_pack_is_added_once_at_a_time_and_can_be_stopped() {
        let busy = Busy::start("test-pack").unwrap();
        assert!(Busy::start("test-pack").is_none() && !Busy::stopped("test-pack"));
        ADDING.lock().unwrap().iter_mut().filter(|(id, _)| *id == "test-pack").for_each(|(_, stop)| *stop = true);
        assert!(Busy::stopped("test-pack"));
        drop(busy);
        assert!(!Busy::stopped("test-pack") && Busy::start("test-pack").is_some());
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
