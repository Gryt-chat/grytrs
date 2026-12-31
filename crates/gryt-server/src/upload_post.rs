use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::http::{Res, State, json};
use crate::lock::Mutex;
use crate::multipart::{Event, Parser};

const DEFAULT_UPLOAD_MAX: i64 = 25 * 1024 * 1024;
const MAX_PARTS: usize = 100;
const MAX_FIELD_BYTES: usize = 1024 * 1024;
// What a file may be when the owner set no size limit and the plan has none either.
const NO_LIMIT_MAX: i64 = 4 * 1024 * 1024 * 1024;

static CLEARS: AtomicBool = AtomicBool::new(false);
pub(crate) static CHAT_VIDEO: AtomicBool = AtomicBool::new(false);
pub(crate) static EMOJI_VIDEO: AtomicBool = AtomicBool::new(false);
pub(crate) static VIDEO: AtomicBool = AtomicBool::new(false);
pub(crate) static PREVIEWS: AtomicBool = AtomicBool::new(false);
pub(crate) static BACKGROUNDS: AtomicBool = AtomicBool::new(false);

pub(crate) fn worker_clears() -> bool {
    CLEARS.load(Ordering::Relaxed)
}

async fn refresh_worker() {
    let caps: Vec<Value> = match std::env::var("IMAGE_WORKER_URL").ok().filter(|u| !u.is_empty()) {
        None => Vec::new(),
        Some(url) => match crate::fetch::get(&format!("{}/health", url.strip_suffix('/').unwrap_or(&url)), &[], Duration::from_secs(5)).await {
            Ok(r) if r.ok() => serde_json::from_str::<Value>(&r.body).ok().and_then(|b| b["capabilities"].as_array().cloned()).unwrap_or_default(),
            _ => Vec::new(),
        },
    };
    let has = |c: &str| caps.iter().any(|v| v == c);
    let clears = has("quarantine-v1");
    if clears != CLEARS.swap(clears, Ordering::Relaxed) {
        eprintln!("[uploads] Quarantine through the image worker {}", if clears { "on" } else { "off" });
    }
    VIDEO.store(clears && has("video-v1"), Ordering::Relaxed);
    EMOJI_VIDEO.store(clears && has("emojivideo-v1"), Ordering::Relaxed);
    CHAT_VIDEO.store(clears && has("chatvideo-v1"), Ordering::Relaxed);
    PREVIEWS.store(clears && has("preview-v1"), Ordering::Relaxed);
    BACKGROUNDS.store(clears && has("background-v1"), Ordering::Relaxed);
}

pub(crate) fn start() {
    tokio::task::spawn_blocking(|| sweep_temp(&std::env::temp_dir(), Duration::from_secs(3600)));
    tokio::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            refresh_worker().await;
        }
    });
}

pub(crate) fn sniff(b: &[u8]) -> Option<&'static str> {
    let at = |i: usize, s: &[u8]| b.get(i..i + s.len()) == Some(s);
    if at(0, &[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if at(0, b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if at(0, b"GIF87a") || at(0, b"GIF89a") {
        return Some("image/gif");
    }
    if b.len() >= 12 && at(0, b"RIFF") && at(8, b"WEBP") {
        return Some("image/webp");
    }
    if b.len() >= 12 && at(4, b"ftyp") {
        return match &b[8..12] {
            b"avif" | b"avis" => Some("image/avif"),
            b"heic" | b"heix" | b"mif1" => None,
            b"qt  " => Some("video/quicktime"),
            _ => Some("video/mp4"),
        };
    }
    at(0, &[0x1a, 0x45, 0xdf, 0xa3]).then_some("video/webm")
}

pub(crate) fn extension(mime: &str) -> Option<&'static str> {
    let t = crate::js::trim(mime).split([';', ' ', '\t']).next()?.to_ascii_lowercase();
    include_str!("mime_ext.txt").lines().filter(|l| !l.starts_with('#')).find_map(|l| l.split_once(' ').filter(|(k, _)| *k == t).map(|(_, e)| e))
}

struct Storage {
    key: String,
    mime: String,
    name: Option<String>,
    image: bool,
    svg: bool,
    video: bool,
    job: bool,
}

fn storage(sealed: bool, id: &str, mime: &str, name: &str) -> Storage {
    if sealed {
        return Storage { key: format!("uploads/{id}.bin"), mime: "application/octet-stream".into(), name: None, image: false, svg: false, video: false, job: false };
    }
    let lower = mime.to_lowercase();
    let image = lower.starts_with("image/") && lower != "image/svg+xml";
    Storage {
        key: format!("uploads/{id}.{}", extension(mime).unwrap_or("bin")),
        mime: if mime.is_empty() { "application/octet-stream".into() } else { mime.into() },
        name: (!name.is_empty()).then(|| name.into()),
        image,
        svg: lower == "image/svg+xml",
        video: lower.starts_with("video/"),
        job: image || lower.starts_with("video/"),
    }
}

pub(crate) fn megabytes(n: i64) -> String {
    format!("{:.1}", n as f64 / (1024.0 * 1024.0))
}

pub(crate) fn error(status: StatusCode, code: &str, message: &str) -> Res {
    json(status, &json!({ "error": code, "message": message }))
}

fn fits(used: i64, incoming: i64, limit: i64) -> bool {
    used < limit && used.saturating_add(incoming) <= limit
}

#[test]
fn an_upload_that_would_cross_the_storage_limit_is_refused() {
    assert!(fits(0, 10, 10));
    assert!(fits(9, 0, 10));
    assert!(!fits(5, 6, 10));
    assert!(!fits(10, 0, 10));
    assert!(!fits(1, i64::MAX, 10));
}

pub(crate) fn refused_for_storage(db: &Connection, mode: &str, incoming: i64) -> rusqlite::Result<Option<Res>> {
    if mode != "active" {
        return Ok(Some(error(StatusCode::FORBIDDEN, mode, crate::details::plan_message(mode))));
    }
    let Some(limit) = crate::storage_admin::plan_storage_bytes().as_i64() else { return Ok(None) };
    let used: i64 = db.query_row("SELECT COALESCE(SUM(size), 0) FROM files WHERE deleted_at IS NULL", [], |r| r.get(0))?;
    if fits(used, incoming, limit) {
        return Ok(None);
    }
    let gb = limit as f64 / 1024f64.powi(3);
    let size = if gb >= 10.0 { format!("{}", gb.round()) } else { format!("{gb:.1}") };
    Ok(Some(json(StatusCode::PAYLOAD_TOO_LARGE, &json!({
        "error": "storage_full",
        "message": if used < limit {
            format!("This file would take the server past its {size} GB of storage. Delete old files, or ask the owner to upgrade.")
        } else {
            format!("This server has used all of its {size} GB of storage. Delete old files, or ask the owner to upgrade.")
        },
        "used": used,
        "limit": limit,
    }))))
}

const TEMP_PREFIX: &str = "gryt-upload-";

// Goes with its last holder, so a request that ends halfway leaves nothing behind.
pub(crate) struct TempFile(PathBuf);

impl TempFile {
    pub(crate) fn new() -> Self {
        let mut b = [0u8; 16];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut b);
        let name: String = b.iter().map(|x| format!("{x:02x}")).collect();
        Self(std::env::temp_dir().join(format!("{TEMP_PREFIX}{name}")))
    }
}

impl std::ops::Deref for TempFile {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// The folder can be shared with another server, whose uploads are still being written to.
fn sweep_temp(dir: &Path, unused_for: Duration) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || e.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|t| t >= unused_for));
        if e.file_name().to_string_lossy().starts_with(TEMP_PREFIX) && old() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[test]
fn an_uploads_file_goes_with_its_last_holder() {
    let dir = std::env::temp_dir().join(crate::db::members::random_uuid());
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{TEMP_PREFIX}a"));
    let file = Arc::new(TempFile(path.clone()));
    std::fs::write(&path, b"x").unwrap();
    let held = file.clone();
    drop(file);
    assert!(path.exists());
    drop(held);
    assert!(!path.exists());

    std::fs::write(&path, b"x").unwrap();
    std::fs::write(dir.join("other"), b"x").unwrap();
    sweep_temp(&dir, Duration::from_secs(3600));
    assert!(path.exists());
    sweep_temp(&dir, Duration::ZERO);
    assert!(!path.exists() && dir.join("other").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[derive(Clone)]
pub(crate) struct Upload {
    pub field: String,
    pub path: Arc<TempFile>,
    pub size: u64,
    pub mime: String,
    pub name: String,
}

// With no file size cap the read still stops at the storage that is left, so one upload cannot fill the disk.
fn storage_left(db: &Connection) -> Option<i64> {
    let limit = crate::storage_admin::plan_storage_bytes().as_i64()?;
    let used: i64 = db.query_row("SELECT COALESCE(SUM(size), 0) FROM files WHERE deleted_at IS NULL", [], |r| r.get(0)).ok()?;
    Some((limit - used).max(1))
}

pub(crate) fn over_quota(state: &State, form: &Form) -> Option<Res> {
    let db = state.db.as_ref()?.lock().unwrap();
    let mode = crate::db::members::server_config(&db).ok().flatten().map_or("active", |c| c.plan_mode);
    refused_for_storage(&db, mode, form.files.iter().map(|f| f.size as i64).sum()).unwrap_or(None)
}

#[derive(Default)]
pub(crate) struct Form {
    pub files: Vec<Upload>,
    pub fields: Vec<(String, String)>,
}

impl Form {
    pub(crate) fn file(&self) -> Option<&Upload> {
        self.files.first()
    }

    pub(crate) fn text(&self, key: &str) -> Option<&str> {
        let under = |n: &str| n == key || n.strip_prefix(key).is_some_and(brackets);
        let mut hits = self.fields.iter().filter(|(n, _)| under(n));
        match (hits.next(), hits.next()) {
            (Some((n, v)), None) if n == key => Some(v),
            _ => None,
        }
    }
}

fn brackets(mut s: &str) -> bool {
    if !s.starts_with('[') {
        return false;
    }
    while !s.is_empty() {
        if s == "[]" {
            return true;
        }
        let Some(close) = s.strip_prefix('[').and_then(|r| r.find(']')).filter(|c| *c > 0) else { return false };
        s = &s[close + 2..];
        if !s.is_empty() && !s.starts_with('[') {
            return false;
        }
    }
    true
}

#[derive(Default)]
struct Tally {
    parts: usize,
    field_bytes: usize,
    file_bytes: u64,
    total: Option<u64>,
}

impl Tally {
    fn count(&mut self, e: &Event) -> Result<(), &'static str> {
        match e {
            Event::Field(name, value, _) => self.field_bytes += name.as_ref().map_or(0, String::len) + value.len(),
            Event::File { .. } => {}
            Event::Data(bytes, _) => {
                self.file_bytes += bytes.len() as u64;
                return if self.total.is_some_and(|t| self.file_bytes > t) { Err("LIMIT_FILE_SIZE") } else { Ok(()) };
            }
            _ => return Ok(()),
        }
        self.parts += 1;
        if self.parts > MAX_PARTS {
            return Err("LIMIT_PART_COUNT");
        }
        if self.field_bytes > MAX_FIELD_BYTES {
            return Err("LIMIT_FIELD_VALUE");
        }
        Ok(())
    }
}

fn multer_error(code: &str) -> Res {
    if code == "LIMIT_FILE_SIZE" {
        return error(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large", "File too large.");
    }
    let message = match code {
        "LIMIT_UNEXPECTED_FILE" => "Unexpected field",
        "LIMIT_FIELD_VALUE" => "Field value too long",
        "LIMIT_PART_COUNT" => "Too many parts",
        _ => "Field name missing",
    };
    error(StatusCode::INTERNAL_SERVER_ERROR, code, message)
}

fn form_name(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let code = rest.get(i + 1..i + 3).map(str::to_ascii_uppercase);
        match code.as_deref() {
            Some("0A") => out.push('\n'),
            Some("0D") => out.push('\r'),
            Some("22") => out.push('"'),
            _ => {
                out.push('%');
                rest = &rest[i + 1..];
                continue;
            }
        }
        rest = &rest[i + 3..];
    }
    out + rest
}

pub(crate) async fn read_form(req: Request<Incoming>, max: i64) -> Result<Form, Res> {
    read_fields(req, max, &[("file", Some(1))]).await
}

fn read_limit(max: i64) -> usize {
    (if max > 0 { max } else { NO_LIMIT_MAX }) as usize + 1
}

pub(crate) async fn read_fields(req: Request<Incoming>, max: i64, allowed: &[(&str, Option<usize>)]) -> Result<Form, Res> {
    read_fields_within(req, max, None, allowed).await
}

pub(crate) async fn read_fields_within(req: Request<Incoming>, max: i64, total: Option<u64>, allowed: &[(&str, Option<usize>)]) -> Result<Form, Res> {
    let raw_type = req.headers().get("content-type").and_then(|v| v.to_str().ok()).map(String::from);
    let has_body = req.headers().contains_key("transfer-encoding") || req.headers().get("content-length").and_then(|v| v.to_str().ok()).is_some_and(|v| crate::polls::js_number(&Value::String(v.into())).is_finite());
    let parsed = raw_type.as_deref().and_then(crate::multipart::content_type);
    let Some((_, sub, params)) = parsed.filter(|(t, _, _)| has_body && t == "multipart") else { return Ok(Form::default()) };
    if sub != "form-data" {
        return Err(error(StatusCode::BAD_REQUEST, "invalid_file", &format!("Unsupported content type: {}", raw_type.unwrap_or_default())));
    }
    let Some(boundary) = params.iter().find(|(n, _)| n == "boundary").map(|(_, v)| v.clone()) else {
        return Err(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Multipart: Boundary not found"));
    };
    let mut parser = Parser::new(&boundary, read_limit(max));
    let mut body = req.into_body();
    let mut form = Form::default();
    let mut failed: Option<Res> = None;
    let mut open: Option<tokio::fs::File> = None;
    let mut writing = false;
    let mut events = Vec::new();
    let mut tally = Tally { total, ..Tally::default() };
    while let Some(frame) = crate::http::next_frame(&mut body).await {
        let Ok(frame) = frame else {
            failed.get_or_insert_with(|| error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Request aborted"));
            break;
        };
        let Ok(chunk) = frame.into_data() else { continue };
        if failed.is_some() {
            continue;
        }
        if let Err(e) = parser.push(&chunk, &mut events) {
            failed = Some(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e));
        }
        for e in events.drain(..) {
            if failed.is_some() {
                break;
            }
            if let Err(code) = tally.count(&e) {
                failed = Some(multer_error(code));
                break;
            }
            match e {
                Event::Field(None, _, _) | Event::File { field: None, .. } => failed = Some(multer_error("MISSING_FIELD_NAME")),
                Event::Field(Some(_), _, true) => failed = Some(multer_error("LIMIT_FIELD_VALUE")),
                Event::Field(Some(n), v, false) => form.fields.push((n, v)),
                Event::File { filename, .. } if filename.is_empty() => writing = false,
                Event::File { field: Some(f), filename, mime } => {
                    let cap = allowed.iter().find(|(n, _)| *n == f).map(|(_, c)| *c);
                    if cap.is_none_or(|c| c.is_some_and(|c| form.files.iter().filter(|u| u.field == f).count() >= c)) {
                        failed = Some(multer_error("LIMIT_UNEXPECTED_FILE"));
                        continue;
                    }
                    let path = Arc::new(TempFile::new());
                    match tokio::fs::File::create(&**path).await {
                        Ok(file) => open = Some(file),
                        Err(e) => failed = Some(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string())),
                    }
                    let name = form_name(&filename);
                    form.files.push(Upload { field: f, path, size: 0, mime, name });
                    writing = true;
                }
                Event::Data(bytes, hit) if writing => {
                    if let (Some(f), Some(file)) = (&mut open, form.files.last_mut()) {
                        if let Err(e) = f.write_all(&bytes).await {
                            failed = Some(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e.to_string()));
                        }
                        file.size += bytes.len() as u64;
                    }
                    if hit {
                        failed = Some(multer_error("LIMIT_FILE_SIZE"));
                    }
                }
                Event::Data(..) => {}
                Event::FileEnd => {
                    if writing && let Some(mut f) = open.take() {
                        let _ = f.flush().await;
                    }
                    writing = false;
                }
            }
        }
    }
    if failed.is_none() && !parser.complete {
        failed = Some(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Unexpected end of form"));
    }
    drop(open);
    match failed {
        Some(res) => Err(res),
        None => Ok(form),
    }
}

fn dimension(v: Option<&str>) -> Option<i64> {
    let n = crate::polls::js_number(&Value::String(v?.into()));
    (n.is_finite() && n > 0.0).then(|| (n + 0.5).floor() as i64)
}

fn store(state: &State, db: &Mutex<Connection>, form: &Form, uploader: &str, max: i64, picture: Picture) -> rusqlite::Result<Res> {
    let Upload { path, size, mime, name, .. } = form.file().expect("checked by the caller");
    let claimed = (dimension(form.text("width")), dimension(form.text("height")));
    let id = crate::db::members::random_uuid();
    Ok(match store_file(state, db, path, *size, mime, name, form.text("sealed") == Some("1"), uploader, max, &id, claimed, picture)? {
        Ok((key, quarantined)) => {
            placeholder(&db.lock().unwrap(), &id, claimed, form.text("palette"))?;
            voice_note(&db.lock().unwrap(), &id, form.text("voice"))?;
            json(StatusCode::CREATED, &json!({ "fileId": id, "key": key, "thumbnailKey": null, "processing": quarantined }))
        }
        Err((status, code, message)) => error(status, code, &message),
    })
}

// What the sender says the picture looks like, shown until the worker is done. The worker writes the real size.
fn placeholder(db: &Connection, id: &str, claimed: (Option<i64>, Option<i64>), palette: Option<&str>) -> rusqlite::Result<()> {
    let palette = palette.and_then(|p| gryt_image_worker::colour::from_json(&serde_json::from_str(p).ok()?)).filter(|p| !p.is_empty());
    let palette = palette.map(|p| gryt_image_worker::colour::to_json(&p).to_string());
    let (w, h) = match claimed {
        (Some(w), Some(h)) if w.max(h) <= crate::video_dims::MAX_SIDE => (Some(w), Some(h)),
        _ => (None, None),
    };
    db.execute(
        "UPDATE files SET palette = ?, width = COALESCE(width, ?), height = COALESCE(height, ?) WHERE file_id = ? AND mime LIKE 'image/%'",
        rusqlite::params![palette, w, h, id],
    )?;
    Ok(())
}

// A recording's length and sound wave, from the app that made it. Only kept on a sound file.
fn voice_note(db: &Connection, id: &str, voice: Option<&str>) -> rusqlite::Result<()> {
    let Some(note) = voice.and_then(|v| gryt_core::voice_note::VoiceNote::read(&serde_json::from_str(v).ok()?)) else { return Ok(()) };
    let note = serde_json::to_string(&note).expect("a voice note serializes");
    db.execute("UPDATE files SET voice = ? WHERE file_id = ? AND mime LIKE 'audio/%'", rusqlite::params![note, id])?;
    Ok(())
}

#[test]
fn a_voice_note_is_kept_only_on_a_sound_file_and_only_when_it_reads() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE files (file_id TEXT, mime TEXT, voice TEXT); INSERT INTO files VALUES ('note', 'audio/mp4', NULL), ('clip', 'video/mp4', NULL), ('bad', 'audio/mp4', NULL);").unwrap();
    let row = |id: &str| db.query_row("SELECT voice FROM files WHERE file_id = ?", [id], |r| r.get::<_, Option<String>>(0)).unwrap();
    let good = r#"{"seconds":3,"wave":"0v8"}"#;
    voice_note(&db, "note", Some(good)).unwrap();
    voice_note(&db, "clip", Some(good)).unwrap();
    voice_note(&db, "bad", Some(r#"{"seconds":0,"wave":"zz"}"#)).unwrap();
    voice_note(&db, "bad", Some("nope")).unwrap();
    assert_eq!((row("note").as_deref(), row("clip"), row("bad")), (Some(good), None, None));
}

#[test]
fn a_picture_keeps_only_a_placeholder_that_reads() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE files (file_id TEXT, mime TEXT, width INTEGER, height INTEGER, palette TEXT); INSERT INTO files VALUES ('new', 'image/png', NULL, NULL, NULL), ('done', 'image/avif', 9, 8, NULL), ('sealed', 'application/octet-stream', NULL, NULL, NULL);").unwrap();
    let row = |id: &str| db.query_row("SELECT width, height, palette FROM files WHERE file_id = ?", [id], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<String>>(2)?))).unwrap();
    let good = r##"[{"x":0.5,"y":0.25,"color":"#a1b2c3"}]"##;
    for id in ["new", "done", "sealed"] {
        placeholder(&db, id, (Some(300), Some(200)), Some(good)).unwrap();
    }
    assert_eq!(row("new"), (Some(300), Some(200), Some(good.into())));
    assert_eq!(row("done"), (Some(9), Some(8), Some(good.into())), "a known size stays");
    assert_eq!(row("sealed"), (None, None, None));
    db.execute("UPDATE files SET width = NULL, height = NULL", []).unwrap();
    for bad in ["[]", "nope", r#"[{"x":0.5,"y":0.5,"color":"red"}]"#, r##"[{"x":7,"y":0.5,"color":"#a1b2c3"}]"##] {
        placeholder(&db, "new", (Some(i64::MAX), Some(1)), Some(bad)).unwrap();
        assert_eq!(row("new"), (None, None, None), "{bad}");
    }
}

const IMAGE_VALIDATION_MAX_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) type Refusal = (StatusCode, &'static str, String);

pub(crate) enum Checked {
    Unread,
    Sized(i64, i64),
    Svg { svg: String, width: f64, height: f64 },
}

pub(crate) type Picture = Result<Checked, Refusal>;

// Decodes outside the database lock; store_file only reads the result.
pub(crate) fn check_picture(path: &Path, size: u64, mime: &str, name: &str, sealed: bool, max: i64) -> Picture {
    let sniffed = if sealed { None } else { head(path).and_then(|b| sniff(&b)) };
    let s = storage(sealed, "", sniffed.unwrap_or(mime), name);
    let quarantined = s.job && CLEARS.load(Ordering::Relaxed) && (s.image || (s.video && CHAT_VIDEO.load(Ordering::Relaxed)));
    let over = max > 0 && size as i64 > max;
    if s.svg && !over {
        return check_svg(path);
    }
    if over || !s.image || quarantined {
        return Ok(Checked::Unread);
    }
    if size > IMAGE_VALIDATION_MAX_BYTES {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "file_too_large", format!("Images are capped at {}MB so they can be checked before they are stored.", IMAGE_VALIDATION_MAX_BYTES >> 20)));
    }
    let checked = match std::fs::read(path) {
        Ok(b) => std::panic::catch_unwind(|| crate::image_check::validate(&b, true)).unwrap_or(Err("This picture could not be read.")),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string())),
    };
    match checked {
        Ok(c) => Ok(Checked::Sized(c.width as i64, c.height as i64)),
        Err(reason) => Err((StatusCode::BAD_REQUEST, "invalid_file", reason.into())),
    }
}

fn check_svg(path: &Path) -> Picture {
    let internal = |m: String| Err((StatusCode::INTERNAL_SERVER_ERROR, "internal_error", m));
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return internal(e.to_string()),
    };
    match crate::svg_sanitize::sanitize(&bytes) {
        crate::svg_sanitize::Svg::Clean { svg, width, height } => Ok(Checked::Svg { svg, width, height }),
        crate::svg_sanitize::Svg::Refused(reason) => Err((StatusCode::BAD_REQUEST, "invalid_file", reason)),
        crate::svg_sanitize::Svg::Broken(m) => internal(m),
    }
}

// Takes the database lock only for its rows, not while a file is copied.
#[allow(clippy::too_many_arguments)]
pub(crate) fn store_file(state: &State, db: &Mutex<Connection>, path: &Path, size: u64, mime: &str, name: &str, sealed: bool, uploader: &str, max: i64, id: &str, claimed: (Option<i64>, Option<i64>), picture: Picture) -> rusqlite::Result<Result<(String, bool), Refusal>> {
    let sniffed = if sealed { None } else { head(path).and_then(|b| sniff(&b)) };
    // An .m4a is an MP4 as well, so the sender says whether it is sound or video.
    let sniffed = sniffed.filter(|s| !(*s == "video/mp4" && matches!(mime, "audio/mp4" | "audio/x-m4a")));
    let s = storage(sealed, id, sniffed.unwrap_or(mime), name);
    if max > 0 && size as i64 > max {
        return Ok(Err((StatusCode::PAYLOAD_TOO_LARGE, "file_too_large", format!("File too large. Max {}MB.", megabytes(max)))));
    }
    let quarantined = s.job && CLEARS.load(Ordering::Relaxed) && (s.image || (s.video && CHAT_VIDEO.load(Ordering::Relaxed)));
    if s.svg {
        return store_svg(state, db, picture, s.name.as_deref(), uploader, id);
    }
    let (mut width, mut height) = (None, None);
    if s.image && !quarantined {
        let checked = match picture {
            Ok(Checked::Sized(w, h)) => (w, h),
            Ok(_) => return Ok(Err((StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "This picture could not be checked. Try again.".into()))),
            Err(refusal) => return Ok(Err(refusal)),
        };
        (width, height) = match claimed {
            (Some(w), Some(h)) => (Some(w), Some(h)),
            _ => (Some(checked.0), Some(checked.1)),
        };
    }
    let key = if quarantined { format!("quarantine/{}", s.key) } else { s.key.clone() };
    if let Err(e) = put(&state.cfg.data_dir, &key, path, &s.mime) {
        eprintln!("[uploads] could not store {id}: {e}");
        return Ok(Err((StatusCode::INTERNAL_SERVER_ERROR, "internal_error", e.to_string())));
    }
    if s.video {
        let (w, h) = crate::video_dims::from_file(path).map_or(claimed, |(w, h)| (Some(w), Some(h)));
        let fits = |n: Option<i64>| n.is_some_and(|n| n <= crate::video_dims::MAX_SIDE);
        if fits(w) && fits(h) {
            (width, height) = (w, h);
        }
    }
    let now = crate::time::iso_now();
    let db = db.lock().unwrap();
    db.execute(
        "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, ?, NULL, ?, ?)",
        rusqlite::params![id, key, s.mime, size as i64, width, height, s.name, uploader, now],
    )?;
    if s.job {
        let queued = db.execute(
            "INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)",
            rusqlite::params![crate::db::members::random_uuid(), id, key, s.mime, size as i64, now, now],
        );
        if let Err(e) = queued {
            eprintln!("Failed to queue image job {e}");
        }
    }
    if quarantined && let Some(me) = state.this.get().and_then(std::sync::Weak::upgrade) {
        let id = id.to_string();
        tokio::spawn(async move { settle(me, id).await });
    }
    Ok(Ok((key, quarantined)))
}

fn store_svg(state: &State, db: &Mutex<Connection>, picture: Picture, name: Option<&str>, uploader: &str, id: &str) -> rusqlite::Result<Result<(String, bool), Refusal>> {
    let internal = |m: String| Ok(Err((StatusCode::INTERNAL_SERVER_ERROR, "internal_error", m)));
    let (svg, width, height) = match picture {
        Ok(Checked::Svg { svg, width, height }) => (svg, width, height),
        Ok(_) => return internal("This picture could not be checked. Try again.".into()),
        Err(refusal) => return Ok(Err(refusal)),
    };
    let key = format!("uploads/{id}.svg");
    if let Err(e) = put_bytes(&state.cfg.data_dir, &key, svg.as_bytes(), "image/svg+xml") {
        return internal(e.to_string());
    }
    db.lock().unwrap().execute(
        "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, 'image/svg+xml', ?, ?, ?, NULL, NULL, ?, NULL, ?, ?)",
        rusqlite::params![id, key, svg.len() as i64, width, height, name, uploader, crate::time::iso_now()],
    )?;
    Ok(Ok((key, false)))
}

pub(crate) fn put_bytes(data_dir: &Path, key: &str, body: &[u8], mime: &str) -> std::io::Result<()> {
    let to = crate::storage::path(data_dir, key);
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&to, body)?;
    let mut meta = to.into_os_string();
    meta.push(".meta");
    std::fs::write(meta, json!({ "contentType": mime }).to_string())
}

fn head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::with_capacity(16);
    std::fs::File::open(path).ok()?.take(16).read_to_end(&mut b).ok()?;
    Some(b)
}

fn put(data_dir: &Path, key: &str, from: &Path, mime: &str) -> std::io::Result<()> {
    let to = crate::storage::path(data_dir, key);
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::copy(from, &to)?;
    let mut meta = to.into_os_string();
    meta.push(".meta");
    std::fs::write(meta, json!({ "contentType": mime }).to_string())
}

#[derive(PartialEq)]
pub(crate) enum Verdict {
    Ready,
    Refused,
    Timeout,
}

pub(crate) async fn settle_quarantine(state: &State, id: &str) -> Verdict {
    settle_within(state, id, 600_000).await
}

async fn settle_within(state: &State, id: &str, wait_ms: i64) -> Verdict {
    let until = crate::time::now_ms() + wait_ms;
    loop {
        {
            let Some(db) = &state.db else { return Verdict::Refused };
            let db = db.lock().unwrap();
            let key: Option<String> = db.query_row("SELECT s3_key FROM files WHERE file_id = ?", [id], |r| r.get(0)).ok();
            match key {
                None => return Verdict::Refused,
                Some(k) if !k.starts_with("quarantine/") => return Verdict::Ready,
                Some(_) if crate::db::messages::image_job_failed(&db, id).unwrap_or(false) => return Verdict::Refused,
                Some(_) if crate::time::now_ms() >= until => return Verdict::Timeout,
                Some(_) => {}
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

pub(crate) async fn reencode(state: &State, bytes: &[u8], mime: &str, use_: &str) -> Result<(Vec<u8>, String, String), String> {
    reencode_with_thumbnail(state, bytes, mime, use_).await.map(|(body, mime, ext, _)| (body, mime, ext))
}

pub(crate) async fn reencode_with_thumbnail(state: &State, bytes: &[u8], mime: &str, use_: &str) -> Result<(Vec<u8>, String, String, Option<Vec<u8>>), String> {
    through_worker(state, bytes, mime, use_).await.map(|w| (w.body, w.mime, w.ext, w.thumb))
}

pub(crate) struct Worked {
    pub body: Vec<u8>,
    pub mime: String,
    pub ext: String,
    pub thumb: Option<Vec<u8>>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub palette: Option<String>,
}

pub(crate) async fn through_worker(state: &State, bytes: &[u8], mime: &str, use_: &str) -> Result<Worked, String> {
    let id = crate::db::members::random_uuid();
    let key = format!("quarantine/{use_}/{id}");
    {
        let Some(db) = &state.db else { return Err("no database".into()) };
        let db = db.lock().unwrap();
        let to = crate::storage::path(&state.cfg.data_dir, &key);
        std::fs::create_dir_all(to.parent().expect("a key has a folder")).map_err(|e| e.to_string())?;
        std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
        let mut meta = to.into_os_string();
        meta.push(".meta");
        std::fs::write(meta, json!({ "contentType": mime }).to_string()).map_err(|e| e.to_string())?;
        let now = crate::time::iso_now();
        db.execute(
            "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, NULL, NULL, NULL, NULL, NULL, NULL, NULL, ?)",
            rusqlite::params![id, key, mime, bytes.len() as i64, now],
        )
        .and_then(|_| {
            db.execute(
                "INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)",
                rusqlite::params![crate::db::members::random_uuid(), id, key, mime, bytes.len() as i64, now, now],
            )
        })
        .map_err(|e| e.to_string())?;
    }
    let verdict = settle_within(state, &id, 120_000).await;
    let result = (|| {
        if verdict != Verdict::Ready {
            return Err(if verdict == Verdict::Refused { "The image could not be processed." } else { "The image worker took too long." }.to_string());
        }
        let db = state.db.as_ref().ok_or("no database")?.lock().unwrap();
        let (key, done_mime, thumb, width, height, palette): (String, Option<String>, Option<String>, Option<i64>, Option<i64>, Option<String>) = db
            .query_row("SELECT s3_key, mime, thumbnail_key, width, height, palette FROM files WHERE file_id = ?", [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .map_err(|_| "The image could not be processed.".to_string())?;
        let body = std::fs::read(crate::storage::path(&state.cfg.data_dir, &key)).map_err(|e| e.to_string())?;
        let ext = key.rsplit('.').next().filter(|e| !e.is_empty()).unwrap_or("bin").to_string();
        let thumb = thumb.and_then(|t| std::fs::read(crate::storage::path(&state.cfg.data_dir, &t)).ok());
        Ok(Worked { body, mime: done_mime.unwrap_or_else(|| mime.to_string()), ext, thumb, width, height, palette })
    })();
    if let Some(db) = &state.db {
        let _ = crate::media::delete_now(&db.lock().unwrap(), &state.cfg.data_dir, std::slice::from_ref(&id));
    }
    result
}

pub(crate) async fn settle(state: Arc<State>, id: String) {
    if settle_quarantine(&state, &id).await == Verdict::Timeout {
        return;
    }
    let Some(db) = &state.db else { return };
    if let Err(e) = crate::storage_admin::resend_with_file(&state, &db.lock().unwrap(), &id) {
        eprintln!("[uploads] Could not settle attachment {id} {e}");
    }
}

// Answering before reading the body makes hyper close with data unread, and the client then gets a reset, not the answer.
pub(crate) fn unread(req: Request<Incoming>, res: Res) -> Res {
    tokio::spawn(async move {
        let mut body = req.into_body();
        let mut left = 32u64 << 20;
        let _ = tokio::time::timeout(Duration::from_secs(30), async {
            while let Some(Ok(frame)) = body.frame().await {
                left = left.saturating_sub(frame.data_ref().map_or(0, |d| d.len() as u64));
                if left == 0 {
                    break;
                }
            }
        })
        .await;
    });
    res
}

pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String) -> Res {
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from);
    let checked = {
        let Some(db) = &state.db else { return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error") };
        let db = db.lock().unwrap();
        (|| {
            let p = crate::api::bearer(&state, &db, auth.as_deref(), &host)?;
            crate::api::may(&db, &p, "attach_files")?;
            let cfg = crate::db::members::server_config(&db).ok().flatten();
            if let Some(res) = refused_for_storage(&db, cfg.as_ref().map_or("active", |c| c.plan_mode), 0).unwrap_or(None) {
                return Err(res);
            }
            let max = cfg.and_then(|c| c.upload_max_bytes).unwrap_or(DEFAULT_UPLOAD_MAX);
            Ok((p, max, if max > 0 { max } else { storage_left(&db).unwrap_or(0) }))
        })()
    };
    let (p, max, read_max) = match checked {
        Ok(v) => v,
        Err(res) => return unread(req, res),
    };
    let form = match read_form(req, read_max).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    if form.file().is_none() {
        return json(StatusCode::BAD_REQUEST, &json!({ "error": "file is required" }));
    }
    if let Some(res) = over_quota(&state, &form) {
        return res;
    }
    let stored = tokio::task::spawn_blocking(move || {
        let Some(db) = &state.db else { return Ok(error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "Internal Server Error")) };
        let picture = form.file().map_or(Ok(Checked::Unread), |Upload { path, size, mime, name, .. }| check_picture(path, *size, mime, name, form.text("sealed") == Some("1"), max));
        store(&state, db, &form, &p.server_user_id, max, picture)
    });
    let failed = |e: String| error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", &e);
    stored.await.map_or_else(|e| failed(e.to_string()), |r| r.unwrap_or_else(|e| failed(e.to_string())))
}

#[cfg(test)]
mod tests {
    use super::{Form, MAX_PARTS, NO_LIMIT_MAX, Tally, extension, read_limit, sniff};
    use crate::multipart::Event;

    #[test]
    fn reads_types_as_mime_types_and_sniff_media_do() {
        assert_eq!(extension("image/PNG; charset=x"), Some("png"));
        assert_eq!(extension("video/quicktime"), Some("qt"));
        assert_eq!(extension("application/x-nope"), None);
        assert_eq!(sniff(b"\0\0\0\x20ftypheic0000"), None);
        assert_eq!(sniff(b"\0\0\0\x20ftypisom0000"), Some("video/mp4"));
        assert_eq!(sniff(b"RIFF0000WEBPVP8 "), Some("image/webp"));
        let form = Form { files: Vec::new(), fields: vec![("sealed".into(), "1".into()), ("width".into(), "1".into()), ("width".into(), "2".into()), ("height[x]".into(), "3".into())] };
        assert_eq!((form.text("sealed"), form.text("width"), form.text("height")), (Some("1"), None, None));
    }

    #[test]
    fn a_form_has_a_cap_on_parts_and_on_field_bytes() {
        let file = || Event::File { field: Some("files".into()), filename: "a.png".into(), mime: "image/png".into() };
        let mut t = Tally::default();
        for _ in 0..MAX_PARTS {
            assert_eq!(t.count(&file()), Ok(()));
            assert_eq!(t.count(&Event::Data(vec![0; 10], false)), Ok(()));
            assert_eq!(t.count(&Event::FileEnd), Ok(()));
        }
        assert_eq!(t.count(&Event::Field(Some("x".into()), "1".into(), false)), Err("LIMIT_PART_COUNT"));
        let mut t = Tally::default();
        let half = "x".repeat(512 * 1024);
        assert_eq!(t.count(&Event::Field(Some("a".into()), half.clone(), false)), Ok(()));
        assert_eq!(t.count(&Event::Field(Some("b".into()), half, false)), Err("LIMIT_FIELD_VALUE"));
    }
    #[test]
    fn a_form_can_cap_the_bytes_of_all_its_files_together() {
        let mut t = Tally { total: Some(15), ..Tally::default() };
        assert_eq!(t.count(&Event::Data(vec![0; 10], false)), Ok(()));
        assert_eq!(t.count(&Event::Data(vec![0; 5], false)), Ok(()));
        assert_eq!(t.count(&Event::Data(vec![0; 1], false)), Err("LIMIT_FILE_SIZE"));
    }

    #[test]
    fn no_file_size_limit_still_stops_a_file_at_the_ceiling() {
        assert_eq!(read_limit(10), 11);
        assert_eq!(read_limit(0), NO_LIMIT_MAX as usize + 1);
        assert_eq!(read_limit(-1), NO_LIMIT_MAX as usize + 1);
    }
}
