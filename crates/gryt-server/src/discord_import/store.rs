//! `db/sqlite/discordImports.ts` and `import/discord/media.ts`: the import's records, the rows it
//! writes, and where its files go.

use std::path::Path;
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::http::State;

/// Kept short so a run over a messy export can't grow the row without bound.
pub(crate) const MAX_WARNINGS: usize = 200;

/// Counters only. What was imported is the rows themselves, found by their derived ids.
#[derive(Clone, Default)]
pub(crate) struct Progress {
    pub(crate) channels_total: i64,
    pub(crate) channels_done: i64,
    pub(crate) messages_imported: i64,
    pub(crate) messages_already_there: i64,
    pub(crate) messages_skipped: i64,
    pub(crate) files_stored: i64,
    pub(crate) files_already_there: i64,
    pub(crate) files_skipped: i64,
    pub(crate) files_missing: i64,
    pub(crate) emojis_queued: i64,
    pub(crate) current_channel: Option<String>,
    /// The bridge's copy only: each channel's name, its messages, and whether it's done.
    pub(crate) channels: Option<Vec<(String, i64, bool)>>,
}

impl Progress {
    pub(crate) fn json(&self) -> Value {
        let mut v = json!({
            "channels_total": self.channels_total, "channels_done": self.channels_done, "messages_imported": self.messages_imported,
            "messages_already_there": self.messages_already_there, "messages_skipped": self.messages_skipped, "files_stored": self.files_stored,
            "files_already_there": self.files_already_there, "files_skipped": self.files_skipped, "files_missing": self.files_missing,
            "emojis_queued": self.emojis_queued, "current_channel": self.current_channel,
        });
        if let Some(c) = &self.channels {
            v["channels"] = c.iter().map(|(name, messages, done)| json!({ "name": name, "messages": messages, "done": done })).collect();
        }
        v
    }
}

/// One message as the importer built it. Ids come from Discord's, so a rerun names the same rows.
pub(crate) struct Row {
    pub(crate) conversation_id: String,
    pub(crate) message_id: String,
    pub(crate) sender_server_id: String,
    pub(crate) sender_display_name: String,
    pub(crate) sender_avatar_file_id: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) attachments: Vec<String>,
    pub(crate) reactions: Vec<Value>,
    pub(crate) cards: Vec<Value>,
    pub(crate) reply_to_message_id: Option<String>,
    pub(crate) thread_id: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) edited_at: Option<i64>,
    /// Shown without being listed, like the author's picture, so file reads and the sweep see them.
    pub(crate) media_file_ids: Vec<String>,
}

fn listed<T: Into<Value> + Clone>(v: &[T]) -> Option<String> {
    (!v.is_empty()).then(|| Value::from(v.to_vec()).to_string())
}

/// One transaction that skips rows already there, so a rerun adds nothing and a crash leaves
/// whole batches. Any other constraint failure throws. Returns how many were new.
pub(crate) fn insert_rows(db: &Connection, rows: &[Row]) -> rusqlite::Result<usize> {
    let tx = db.unchecked_transaction()?;
    let mut inserted = 0;
    {
        let mut insert = tx.prepare(
            "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, attachments, reactions, reply_to_message_id, thread_id, cards, sender_display_name, sender_avatar_file_id, edited_at, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(conversation_id, message_id) DO NOTHING",
        )?;
        let mut file = tx.prepare("INSERT OR IGNORE INTO message_attachments (file_id, conversation_id, message_id) VALUES (?, ?, ?)")?;
        for r in rows {
            let changed = insert.execute(rusqlite::params![
                r.conversation_id, r.message_id, r.sender_server_id, r.text, listed(&r.attachments), listed(&r.reactions), r.reply_to_message_id, r.thread_id,
                listed(&r.cards), r.sender_display_name, r.sender_avatar_file_id, r.edited_at.map(crate::time::iso), crate::time::iso(r.created_at)
            ])?;
            if changed == 0 {
                continue;
            }
            inserted += 1;
            let mut seen = Vec::new();
            for f in r.attachments.iter().chain(&r.media_file_ids) {
                if !seen.contains(&f) {
                    seen.push(f);
                    file.execute([f, &r.conversation_id, &r.message_id])?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(inserted)
}

pub(crate) fn message_exists(db: &Connection, conversation_id: &str, message_id: &str) -> bool {
    db.query_row("SELECT 1 FROM messages WHERE conversation_id = ? AND message_id = ?", [conversation_id, message_id], |_| Ok(())).optional().ok().flatten().is_some()
}

/// Only if the root has no thread yet, since `root_message_id` is unique. Returns the id of
/// whichever thread owns the root, which may be one written earlier.
pub(crate) fn ensure_thread(db: &Connection, thread_id: &str, conversation_id: &str, root: &str, title: &str, created_by: &str, created_at: &str) -> rusqlite::Result<String> {
    db.execute(
        "INSERT INTO threads (thread_id, conversation_id, root_message_id, title, created_by, status, reply_count, locked, created_at, last_message_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'open', 0, 0, ?6, ?6) ON CONFLICT DO NOTHING",
        rusqlite::params![thread_id, conversation_id, root, title, created_by, created_at],
    )?;
    Ok(db.query_row("SELECT thread_id FROM threads WHERE root_message_id = ?", [root], |r| r.get(0)).optional()?.unwrap_or_else(|| thread_id.to_string()))
}

/// Counted from the rows rather than bumped per insert, so a rerun can't count a reply twice.
pub(crate) fn refresh_thread(db: &Connection, thread_id: &str) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE threads SET reply_count = (SELECT COUNT(*) FROM messages WHERE thread_id = ?1),
         last_message_at = COALESCE((SELECT MAX(created_at) FROM messages WHERE thread_id = ?1), created_at) WHERE thread_id = ?1",
        [thread_id],
    )
    .map(drop)
}

pub(crate) struct Record {
    pub(crate) import_id: String,
    pub(crate) folder: String,
    pub(crate) status: String,
    pub(crate) started_by: String,
    progress: Option<String>,
    warnings: Option<String>,
    error: Option<String>,
    created_at: String,
    finished_at: Option<String>,
}

impl Record {
    /// The route's view of it.
    pub(crate) fn view(&self) -> Value {
        let parsed = |raw: &Option<String>| raw.as_deref().filter(|r| !r.is_empty()).and_then(|r| serde_json::from_str::<Value>(r).ok());
        json!({
            "importId": self.import_id, "folder": self.folder, "status": self.status,
            "progress": parsed(&self.progress), "warnings": parsed(&self.warnings).unwrap_or_else(|| json!([])), "error": self.error,
            "createdAt": crate::time::reiso(&self.created_at), "finishedAt": self.finished_at.as_deref().map(crate::time::reiso),
        })
    }
}

const COLUMNS: &str = "import_id, folder, status, started_by_server_user_id, progress, warnings, error_message, created_at, finished_at";

fn record(r: &rusqlite::Row) -> rusqlite::Result<Record> {
    Ok(Record { import_id: r.get(0)?, folder: r.get(1)?, status: r.get(2)?, started_by: r.get(3)?, progress: r.get(4)?, warnings: r.get(5)?, error: r.get(6)?, created_at: r.get(7)?, finished_at: r.get(8)? })
}

pub(crate) fn create(db: &Connection, import_id: &str, folder: &str, started_by: &str) -> rusqlite::Result<()> {
    let now = crate::time::iso_now();
    db.execute(
        "INSERT INTO discord_imports (import_id, folder, status, started_by_server_user_id, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?)",
        [import_id, folder, started_by, &now, &now],
    )
    .map(drop)
}

pub(crate) fn get(db: &Connection, import_id: &str) -> rusqlite::Result<Option<Record>> {
    db.query_row(&format!("SELECT {COLUMNS} FROM discord_imports WHERE import_id = ?"), [import_id], record).optional()
}

pub(crate) fn list(db: &Connection) -> rusqlite::Result<Vec<Record>> {
    db.prepare(&format!("SELECT {COLUMNS} FROM discord_imports ORDER BY created_at DESC LIMIT 20"))?.query_map([], record)?.collect()
}

/// Oldest first. Anything still `running` at boot was cut off and starts again.
pub(crate) fn unfinished(db: &Connection) -> rusqlite::Result<Option<Record>> {
    db.query_row(&format!("SELECT {COLUMNS} FROM discord_imports WHERE status IN ('queued', 'running') ORDER BY created_at ASC LIMIT 1"), [], record).optional()
}

/// `updateDiscordImport`: only the parts given; `done` and `failed` stamp the finish.
pub(crate) fn update(db: &Connection, import_id: &str, status: Option<&str>, progress: Option<&Progress>, warnings: Option<&[String]>, error: Option<Option<&str>>) -> rusqlite::Result<()> {
    let now = crate::time::iso_now();
    let mut sets: Vec<&str> = Vec::new();
    let mut vals: Vec<Option<String>> = Vec::new();
    if let Some(s) = status {
        sets.push("status = ?");
        vals.push(Some(s.into()));
        if s == "done" || s == "failed" {
            sets.push("finished_at = ?");
            vals.push(Some(now.clone()));
        }
    }
    if let Some(p) = progress {
        sets.push("progress = ?");
        vals.push(Some(p.json().to_string()));
    }
    if let Some(w) = warnings {
        sets.push("warnings = ?");
        vals.push(Some(serde_json::to_string(&w[..w.len().min(MAX_WARNINGS)]).expect("strings")));
    }
    if let Some(e) = error {
        sets.push("error_message = ?");
        vals.push(e.map(String::from));
    }
    sets.push("updated_at = ?");
    vals.push(Some(now));
    vals.push(Some(import_id.into()));
    db.execute(&format!("UPDATE discord_imports SET {} WHERE import_id = ?", sets.join(", ")), rusqlite::params_from_iter(vals)).map(drop)
}

pub(crate) enum Outcome {
    Stored,
    Exists,
    Skipped(String),
}

/// Where the bytes go: through the upload path, or nowhere on a server with uploads off.
pub(crate) enum Media {
    Uploads(Arc<State>),
    Off,
}

/// `mime.lookup` on a path or a name.
fn mime_of(p: &str) -> Option<&'static str> {
    let base = p.rsplit('/').next().unwrap_or(p);
    crate::uploads::lookup(&format!("x.{}", base.rsplit_once('.').map_or(base, |(_, e)| e)))
}

fn raster(mime: &str) -> bool {
    mime.starts_with("image/") && mime != "image/svg+xml"
}

impl Media {
    /// Through the same function as `POST /api/uploads`, so the same checks, limit and image job apply.
    pub(crate) fn store_file(&self, file_id: &str, path: &Path, name: &str, by: &str, image_only: bool) -> Outcome {
        let Media::Uploads(state) = self else { return Outcome::Skipped("this server has file storage turned off".into()) };
        let Some(db) = &state.db else { return Outcome::Skipped("no database".into()) };
        let db = db.lock().unwrap();
        if crate::db::messages::file_row(&db, file_id).ok().flatten().is_some() {
            return Outcome::Exists;
        }
        let mime = mime_of(&path.to_string_lossy()).or_else(|| mime_of(name)).unwrap_or("application/octet-stream");
        if image_only && !raster(mime) {
            return Outcome::Skipped("not a picture".into());
        }
        let Ok(size) = std::fs::metadata(path).map(|m| m.len()) else { return Outcome::Skipped("not in the export".into()) };
        let max = crate::db::members::server_config(&db).ok().flatten().and_then(|c| c.upload_max_bytes).unwrap_or(25 * 1024 * 1024);
        match crate::upload_post::store_file(state, &db, path, size, mime, name, false, by, max, file_id, (None, None)) {
            Ok(Ok(_)) => Outcome::Stored,
            Ok(Err((_, _, message))) => Outcome::Skipped(message),
            Err(e) => Outcome::Skipped(e.to_string()),
        }
    }

    /// False when the name is taken or already queued: an import never replaces a server's emoji.
    pub(crate) fn queue_emoji(&self, name: &str, path: &Path, by: &str) -> bool {
        let Media::Uploads(state) = self else { return false };
        if !(2..=32).contains(&name.len()) || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return false;
        }
        let Some(db) = &state.db else { return false };
        {
            let db = db.lock().unwrap();
            let taken = db.query_row("SELECT 1 FROM emojis WHERE name = ?", [name], |_| Ok(())).optional().ok().flatten().is_some();
            let queued = db.query_row("SELECT 1 FROM emoji_jobs WHERE name = ? LIMIT 1", [name], |_| Ok(())).optional().ok().flatten().is_some();
            if taken || queued {
                return false;
            }
        }
        let mime = mime_of(&path.to_string_lossy()).unwrap_or("");
        if !raster(mime) || std::fs::metadata(path).map_or(true, |m| m.len() as i64 > crate::emoji_imports::emoji_max(state)) {
            return false;
        }
        let Ok(bytes) = std::fs::read(path) else { return false };
        let job = crate::db::members::random_uuid();
        let key = format!("emoji_raw/{job}");
        let to = crate::storage::path(&state.cfg.data_dir, &key);
        let wrote = std::fs::create_dir_all(to.parent().expect("a key has a folder")).and_then(|()| std::fs::write(&to, &bytes)).and_then(|()| {
            let mut meta = to.clone().into_os_string();
            meta.push(".meta");
            std::fs::write(meta, json!({ "contentType": mime }).to_string())
        });
        let now = crate::time::iso_now();
        wrote.is_ok()
            && db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO emoji_jobs (job_id, name, status, raw_s3_key, raw_content_type, raw_bytes, uploaded_by_server_user_id, created_at, updated_at) VALUES (?, ?, 'queued', ?, ?, ?, ?, ?, ?)",
                    rusqlite::params![job, name, key, mime, bytes.len() as i64, by, now, now],
                )
                .is_ok()
    }
}
