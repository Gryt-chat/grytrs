//! `services/webhookMedia.ts`: a webhook message's pictures are fetched once through the guarded
//! fetch and stored, and the cards keep file ids in place of URLs. A picture that fails is left
//! out with a warning; the message still posts. shortcut: with no image worker, a webhook avatar
//! is refused until the server can re-encode pictures (GRYT-2367).

use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value, json};
use sha2::Digest;

use crate::http::State;
use crate::safe_fetch::Failure;

const DEADLINE: Duration = Duration::from_secs(12);
const IMAGE_MAX: usize = 8 * 1024 * 1024;
const ICON_MAX: usize = 1024 * 1024;
const TOTAL_MAX: usize = 32 * 1024 * 1024;
const CONCURRENCY: usize = 4;
const ACCEPT: &str = "image/png,image/jpeg,image/webp,image/gif;q=0.9,*/*;q=0.1";

struct Slot {
    path: String,
    url: String,
    max: usize,
    avatar: bool,
}

#[derive(Default)]
struct Entry {
    url: String,
    max: usize,
    picture: bool,
    avatar: bool,
    file_id: Option<String>,
    avatar_file_id: Option<String>,
    code: Option<&'static str>,
}

pub(crate) struct Resolved {
    pub avatar_file_id: Option<String>,
    pub cards: Vec<Value>,
    pub media_file_ids: Vec<String>,
    pub warnings: Vec<Value>,
}

fn warning_text(code: &str) -> &'static str {
    match code {
        "blocked" => "That address isn't allowed, so the picture was left out.",
        "too_large" => "The picture is over the size limit, so it was left out.",
        "timeout" => "The picture took too long to download, so it was left out.",
        "unsupported_type" => "Only PNG, JPEG, WebP and GIF pictures are accepted, so it was left out.",
        "invalid_image" => "The picture couldn't be read, so it was left out.",
        "media_budget" => "The message's pictures went over 32 MB together, so this one was left out.",
        "store_failed" => "The picture couldn't be stored, so it was left out.",
        _ => "The picture couldn't be downloaded, so it was left out.",
    }
}

/// `sniffImageFormat`: from the bytes, never the header. SVG and everything else is refused.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("gif")
    } else if b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

fn slots(body: &Map<String, Value>) -> Vec<Slot> {
    let mut out = Vec::new();
    let mut add = |path: String, v: &Value, max: usize, avatar: bool| {
        if let Some(url) = v.as_str().filter(|u| !u.is_empty()) {
            out.push(Slot { path, url: url.into(), max, avatar });
        }
    };
    add("avatar_url".into(), body.get("avatar_url").unwrap_or(&Value::Null), ICON_MAX, true);
    for (i, c) in body.get("cards").and_then(Value::as_array).into_iter().flatten().enumerate() {
        add(format!("cards[{i}].author.icon_url"), &c["author"]["icon_url"], ICON_MAX, false);
        add(format!("cards[{i}].thumbnail_url"), &c["thumbnail_url"], IMAGE_MAX, false);
        add(format!("cards[{i}].image_url"), &c["image_url"], IMAGE_MAX, false);
        add(format!("cards[{i}].footer.icon_url"), &c["footer"]["icon_url"], ICON_MAX, false);
    }
    out
}

/// A file this webhook already sent, reused only while a message still points at it.
fn known(db: &Connection, webhook: &str, key: &str) -> rusqlite::Result<Option<String>> {
    let Some(id) = db.query_row("SELECT file_id FROM webhook_media WHERE webhook_id = ? AND sha256 = ?", [webhook, key], |r| r.get::<_, String>(0)).optional()? else { return Ok(None) };
    let exists = db.query_row("SELECT 1 FROM files WHERE file_id = ?", [&id], |_| Ok(())).optional()?.is_some();
    let referenced = db.query_row("SELECT 1 FROM message_attachments WHERE file_id = ? UNION ALL SELECT 1 FROM mls_attachments WHERE file_id = ? LIMIT 1", [&id, &id], |_| Ok(())).optional()?.is_some();
    Ok((exists && referenced).then_some(id))
}

fn remember(db: &Connection, webhook: &str, key: &str, file: &str) -> rusqlite::Result<()> {
    db.execute("INSERT INTO webhook_media (webhook_id, sha256, file_id) VALUES (?, ?, ?) ON CONFLICT (webhook_id, sha256) DO UPDATE SET file_id = excluded.file_id", [webhook, key, file]).map(drop)
}

/// `storeWebhookImage`: stored as sent, and written out again in the worker's jail.
fn store_image(state: &State, db: &Connection, webhook: &str, bytes: &[u8], format: &str, (width, height): (Option<i64>, Option<i64>)) -> Result<(String, bool), String> {
    let sha = hex(&sha2::Sha256::digest(bytes));
    if let Some(id) = known(db, webhook, &sha).map_err(|e| e.to_string())? {
        return Ok((id, false));
    }
    let id = crate::db::members::random_uuid();
    let mime = format!("image/{format}");
    let plain = format!("uploads/{id}.{}", crate::upload_post::extension(&mime).unwrap_or("bin"));
    let quarantined = crate::upload_post::worker_clears();
    let key = if quarantined { format!("quarantine/{plain}") } else { plain };
    let to = crate::storage::path(&state.cfg.data_dir, &key);
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(to.parent().expect("a key has a folder"))?;
        std::fs::write(&to, bytes)?;
        let mut meta = to.clone().into_os_string();
        meta.push(".meta");
        std::fs::write(meta, json!({ "contentType": mime }).to_string())
    };
    write().map_err(|e| e.to_string())?;
    let now = crate::time::iso_now();
    let insert = || -> rusqlite::Result<()> {
        db.execute(
            "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, ?, NULL, ?, ?)",
            rusqlite::params![id, key, mime, bytes.len() as i64, width, height, format!("webhook.{format}"), format!("webhook:{webhook}"), now],
        )?;
        if let Err(e) = db.execute(
            "INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?)",
            rusqlite::params![crate::db::members::random_uuid(), id, key, mime, bytes.len() as i64, now, now],
        ) {
            eprintln!("Failed to queue webhook image job {e}");
        }
        remember(db, webhook, &sha, &id)
    };
    insert().map_err(|e| e.to_string())?;
    Ok((id, quarantined))
}

/// `storeWebhookAvatar`: the avatar pipeline, under its own key, since the same bytes as a
/// card picture are stored as sent.
fn store_avatar(state: &State, db: &Connection, webhook: &str, bytes: &[u8], format: &str) -> Result<String, String> {
    let key = format!("avatar:{}", hex(&sha2::Sha256::digest(bytes)));
    if let Some(id) = known(db, webhook, &key).map_err(|e| e.to_string())? {
        return Ok(id);
    }
    let name = format!("webhook.{format}");
    if !crate::upload_post::worker_clears() {
        let (bx, by) = (crate::picture::AVATAR_BOX, format!("webhook:{webhook}"));
        let cut = crate::picture::cut_avatar(bytes, &format!("image/{format}"), bx, "avatars", ICON_MAX as i64)?;
        let id = crate::picture::save_avatar(state, db, cut, bx, "avatars", Some(&name), &by, "Webhook avatar", bytes)?;
        remember(db, webhook, &key, &id).map_err(|e| e.to_string())?;
        return Ok(id);
    }
    let id = crate::upload_media::quarantine(state, db, crate::upload_media::Purpose::Avatar, bytes, &format!("image/{format}"), Some(&name), &format!("webhook:{webhook}")).map_err(|e| e.to_string())?;
    remember(db, webhook, &key, &id).map_err(|e| e.to_string())?;
    Ok(id)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `resolveWebhookMedia`, one download per URL and limit, under one deadline for the request.
pub(crate) async fn resolve(state: &State, webhook: &str, body: &Map<String, Value>) -> Resolved {
    let slots = slots(body);
    let mut entries: Vec<Entry> = Vec::new();
    for s in &slots {
        let i = entries.iter().position(|e| e.url == s.url && e.max == s.max).unwrap_or_else(|| {
            entries.push(Entry { url: s.url.clone(), max: s.max, ..Entry::default() });
            entries.len() - 1
        });
        if s.avatar { entries[i].avatar = true } else { entries[i].picture = true }
    }
    let until = Instant::now() + DEADLINE;
    let mut budget = TOTAL_MAX;
    let mut settle = Vec::new();
    // Four at a time, each handled as it lands, as TS's pool does.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(CONCURRENCY));
    let mut running = tokio::task::JoinSet::new();
    for (i, e) in entries.iter().enumerate() {
        let (url, max, gate) = (e.url.clone(), e.max, gate.clone());
        running.spawn(async move {
            let _turn = gate.acquire_owned().await;
            let left = until.saturating_duration_since(Instant::now());
            (i, tokio::time::timeout(left, crate::safe_fetch::get(&url, ACCEPT, crate::safe_fetch::Limit::Refuse(max))).await)
        });
    }
    while let Some(done) = running.join_next().await {
        let Ok((i, outcome)) = done else { continue };
        let e = &mut entries[i];
        let fetched = match outcome {
            Err(_) => Err("timeout"),
            Ok(Err(Failure::Blocked)) => Err("blocked"),
            Ok(Err(Failure::TooLarge)) => Err("too_large"),
            Ok(Err(Failure::Failed(_))) => Err("fetch_failed"),
            Ok(Ok(r)) if !(200..300).contains(&r.status) => Err("fetch_failed"),
            Ok(Ok(r)) => Ok(r.body),
        };
        let bytes = match fetched {
            Ok(b) => b,
            Err(code) => {
                e.code = Some(code);
                continue;
            }
        };
        let Some(format) = sniff(&bytes) else {
            e.code = Some("unsupported_type");
            continue;
        };
        if bytes.len() > budget {
            e.code = Some("media_budget");
            continue;
        }
        budget -= bytes.len();
        // The worker decodes it where there is one; a picture it refuses is never served.
        let size = if crate::upload_post::worker_clears() {
            (None, None)
        } else {
            match crate::image_check::validate(&bytes, true) {
                Ok(c) => (Some(c.width as i64), Some(c.height as i64)),
                Err(_) => {
                    e.code = Some("invalid_image");
                    continue;
                }
            }
        };
        let Some(db) = &state.db else { continue };
        let db = db.lock().unwrap();
        if e.picture {
            match store_image(state, &db, webhook, &bytes, format, size) {
                Ok((id, quarantined)) => {
                    if quarantined {
                        settle.push(id.clone());
                    }
                    e.file_id = Some(id);
                }
                Err(err) => {
                    eprintln!("webhook media store failed {err}");
                    e.code = Some("store_failed");
                }
            }
        }
        if e.avatar {
            match store_avatar(state, &db, webhook, &bytes, format) {
                Ok(id) => e.avatar_file_id = Some(id),
                Err(err) => {
                    eprintln!("webhook media store failed {err}");
                    e.code = Some("store_failed");
                }
            }
        }
    }
    if let Some(me) = state.this.get().and_then(std::sync::Weak::upgrade) {
        for id in settle {
            tokio::spawn(crate::upload_post::settle(me.clone(), id));
        }
    }
    let mut warnings = Vec::new();
    let mut file_for = |path: &str| -> Option<String> {
        let slot = slots.iter().find(|s| s.path == path)?;
        let e = entries.iter().find(|e| e.url == slot.url && e.max == slot.max)?;
        let id = if slot.avatar { e.avatar_file_id.clone() } else { e.file_id.clone() };
        if id.is_none() {
            let code = e.code.unwrap_or("fetch_failed");
            warnings.push(json!({ "path": path, "code": code, "message": warning_text(code) }));
        }
        id
    };
    let avatar_file_id = file_for("avatar_url");
    let cards: Vec<Value> = body.get("cards").and_then(Value::as_array).into_iter().flatten().enumerate().map(|(i, c)| stored_card(c, i, &mut file_for)).collect();
    let mut media_file_ids: Vec<String> = Vec::new();
    let ids = avatar_file_id.iter().cloned().chain(cards.iter().flat_map(|c| [&c["author"]["icon_file_id"], &c["thumbnail_file_id"], &c["image_file_id"], &c["footer"]["icon_file_id"]].into_iter().filter_map(|v| v.as_str().map(String::from))));
    for id in ids {
        if !media_file_ids.contains(&id) {
            media_file_ids.push(id);
        }
    }
    Resolved { avatar_file_id, cards, media_file_ids, warnings }
}

/// `storedCard`: URLs out, file ids in, colour and time as stored, empty parts dropped.
fn stored_card(c: &Value, i: usize, file_for: &mut impl FnMut(&str) -> Option<String>) -> Value {
    let mut out = Map::new();
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(Value::from);
    for k in ["title", "url", "description", "color"] {
        if let Some(v) = text(&c[k]) {
            out.insert(k.into(), v);
        }
    }
    if c["author"].is_object() {
        let a = &c["author"];
        let icon = text(&a["icon_url"]).and_then(|_| file_for(&format!("cards[{i}].author.icon_url")));
        let mut author = Map::new();
        author.insert("name".into(), a["name"].clone());
        if let Some(u) = text(&a["url"]) {
            author.insert("url".into(), u);
        }
        if let Some(id) = icon {
            author.insert("icon_file_id".into(), id.into());
        }
        out.insert("author".into(), Value::Object(author));
    }
    if c["fields"].as_array().is_some_and(|f| !f.is_empty()) {
        out.insert("fields".into(), c["fields"].clone());
    }
    for (url, key) in [("thumbnail_url", "thumbnail_file_id"), ("image_url", "image_file_id")] {
        if let Some(id) = text(&c[url]).and_then(|_| file_for(&format!("cards[{i}].{url}"))) {
            out.insert(key.into(), id.into());
        }
    }
    if c["footer"].is_object() {
        let icon = text(&c["footer"]["icon_url"]).and_then(|_| file_for(&format!("cards[{i}].footer.icon_url")));
        let mut footer = Map::new();
        footer.insert("text".into(), c["footer"]["text"].clone());
        if let Some(id) = icon {
            footer.insert("icon_file_id".into(), id.into());
        }
        out.insert("footer".into(), Value::Object(footer));
    }
    if let Some(t) = text(&c["timestamp"]) {
        out.insert("timestamp".into(), t);
    }
    Value::Object(out)
}
