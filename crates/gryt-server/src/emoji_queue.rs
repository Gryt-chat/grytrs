//! `jobs/emojiQueueWorker.ts` and the queue state in `socket/utils/server.ts`: staged emoji are
//! processed one at a time by default, and whoever manages emoji sees the queue move.
//! shortcut: processing goes through the image worker only, as uploads do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::http::State;
use crate::socket::Conn;

static PENDING: AtomicBool = AtomicBool::new(false);

/// `listEmojiJobs`: newest first, between 1 and 500 of them.
pub(crate) fn jobs(db: &Connection, limit: f64) -> rusqlite::Result<Vec<Value>> {
    let limit = limit.floor().clamp(1.0, 500.0) as i64;
    let mut st = db.prepare("SELECT job_id, name, status, error_message, created_at, updated_at FROM emoji_jobs ORDER BY created_at DESC LIMIT ?")?;
    let rows = st.query_map([limit], |r| {
        let status: Option<String> = r.get(2)?;
        let status = status.filter(|s| matches!(s.as_str(), "queued" | "processing" | "done" | "error" | "superseded")).unwrap_or("error".into());
        let date = |s: Option<String>| crate::time::reiso(&s.filter(|s| !s.is_empty()).unwrap_or_else(|| crate::time::iso(0)));
        Ok(json!({ "job_id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "status": status, "error_message": r.get::<_, Option<String>>(3)?, "created_at": date(r.get(4)?), "updated_at": date(r.get(5)?) }))
    })?;
    rows.collect()
}

fn state_of(db: &Connection) -> rusqlite::Result<Value> {
    let jobs = jobs(db, 150.0)?;
    let pending = jobs.iter().filter(|j| matches!(j["status"].as_str(), Some("queued" | "processing"))).count();
    Ok(json!({ "pendingCount": pending, "jobs": jobs }))
}

/// `broadcastEmojiQueueUpdate`: one state to every verified socket, 250 ms after the first change.
pub(crate) fn announce(state: &State) {
    if PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(me) = state.this.get().and_then(std::sync::Weak::upgrade) else {
        PENDING.store(false, Ordering::SeqCst);
        return;
    };
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(250)).await;
        PENDING.store(false, Ordering::SeqCst);
        let Some(db) = &me.db else { return };
        let snapshot = state_of(&db.lock().unwrap());
        match snapshot {
            Ok(s) => {
                for c in crate::roles_admin::verified(&me) {
                    c.emit("server:emojiQueue:state", s.clone());
                }
            }
            Err(e) => eprintln!("Failed to broadcast emoji queue state {e}"),
        }
    });
}

/// `server:emojiQueue:get`, for `manage_emojis`.
pub(crate) fn get(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let sent = crate::reports::auth_with(state, &db, conn, p, Some("manage_emojis")).and_then(|ok| {
        if ok.is_some() {
            conn.emit("server:emojiQueue:state", state_of(&db)?);
        }
        Ok(())
    });
    if let Err(e) = sent {
        eprintln!("server:emojiQueue:get failed {e}");
        conn.emit("server:error", json!({ "error": "emoji_queue_failed", "message": "Failed to load emoji queue." }));
    }
}

fn set_status(db: &Connection, id: &str, status: &str, extra: &[(&str, Option<String>)]) -> rusqlite::Result<()> {
    let mut sets = vec!["status = ?".to_string(), "updated_at = ?".to_string()];
    let mut vals: Vec<Option<String>> = vec![Some(status.into()), Some(crate::time::iso_now())];
    for (k, v) in extra {
        sets.push(format!("{k} = ?"));
        vals.push(v.clone());
    }
    vals.push(Some(id.into()));
    db.execute(&format!("UPDATE emoji_jobs SET {} WHERE job_id = ?", sets.join(", ")), rusqlite::params_from_iter(vals)).map(drop)
}

fn latest(db: &Connection, name: &str) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT job_id FROM emoji_jobs WHERE name = ? ORDER BY updated_at DESC LIMIT 1", [name], |r| r.get(0)).optional()
}

struct Job {
    name: String,
    raw_key: String,
    raw_type: String,
    by: String,
}

/// `runOne`: superseded if a newer job for the name has moved on, else processed and stored.
async fn run(state: &State, id: &str) -> Result<(), String> {
    let db_of = || state.db.as_ref().expect("checked at start").lock().unwrap();
    let job = {
        let db = db_of();
        let row = db
            .query_row("SELECT name, status, raw_s3_key, raw_content_type, uploaded_by_server_user_id FROM emoji_jobs WHERE job_id = ?", [id], |r| {
                Ok((Job { name: r.get(0)?, raw_key: r.get(2)?, raw_type: r.get(3)?, by: r.get(4)? }, r.get::<_, Option<String>>(1)?))
            })
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((job, status)) = row else { return Ok(()) };
        if status.as_deref() != Some("queued") {
            return Ok(());
        }
        set_status(&db, id, "processing", &[]).map_err(|e| e.to_string())?;
        job
    };
    announce(state);
    let superseded = |db: &Connection| latest(db, &job.name).map(|l| l.is_some_and(|l| l != id)).map_err(|e| e.to_string());
    if superseded(&db_of())? {
        return supersede(state, id, &job.raw_key);
    }
    let raw = std::fs::read(crate::storage::path(&state.cfg.data_dir, &job.raw_key)).map_err(|e| format!("Object not found: {} ({e})", job.raw_key))?;
    let (body, mime, ext) = if crate::upload_post::worker_clears() { crate::upload_post::reencode(state, &raw, &job.raw_type.to_lowercase(), "emojis").await? } else { return Err("This server can't process emoji yet.".into()) };
    if superseded(&db_of())? {
        return supersede(state, id, &job.raw_key);
    }
    let key = format!("emojis/{}.{ext}", job.name);
    {
        let db = db_of();
        let old: Option<String> = db.query_row("SELECT s3_key FROM emojis WHERE name = ?", [&job.name], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        if let Some(old) = old {
            let _ = crate::storage::remove(&state.cfg.data_dir, &old);
        }
        let to = crate::storage::path(&state.cfg.data_dir, &key);
        std::fs::create_dir_all(to.parent().expect("a key has a folder")).and_then(|()| std::fs::write(&to, &body)).map_err(|e| e.to_string())?;
        let mut meta = to.into_os_string();
        meta.push(".meta");
        std::fs::write(meta, json!({ "contentType": mime }).to_string()).map_err(|e| e.to_string())?;
        let file_id = crate::db::members::random_uuid();
        db.execute("INSERT OR REPLACE INTO emojis (name, file_id, s3_key, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, ?)", rusqlite::params![job.name, file_id, key, job.by, crate::time::iso_now()]).map_err(|e| e.to_string())?;
        set_status(&db, id, "done", &[("out_s3_key", Some(key.clone())), ("out_content_type", Some(mime)), ("file_id", Some(file_id)), ("error_message", None)]).map_err(|e| e.to_string())?;
    }
    for c in crate::roles_admin::verified(state) {
        c.emit_args("server:emojis:updated", vec![]);
    }
    announce(state);
    let _ = crate::storage::remove(&state.cfg.data_dir, &job.raw_key);
    Ok(())
}

fn supersede(state: &State, id: &str, raw: &str) -> Result<(), String> {
    set_status(&state.db.as_ref().expect("checked at start").lock().unwrap(), id, "superseded", &[]).map_err(|e| e.to_string())?;
    announce(state);
    let _ = crate::storage::remove(&state.cfg.data_dir, raw);
    Ok(())
}

fn env_clamped(key: &str, fallback: f64, min: f64, max: f64) -> u64 {
    let n = std::env::var(key).ok().filter(|v| !v.is_empty()).map_or(f64::NAN, |v| crate::polls::js_number(&Value::String(v)));
    (if n.is_finite() { n.floor().clamp(min, max) } else { fallback }) as u64
}

/// `startEmojiQueueWorker`: polls for queued jobs, up to `EMOJI_QUEUE_CONCURRENCY` at a time.
pub(crate) fn start(state: &std::sync::Arc<State>) {
    if state.db.is_none() {
        return;
    }
    let concurrency = env_clamped("EMOJI_QUEUE_CONCURRENCY", 1.0, 1.0, 4.0) as usize;
    let poll = env_clamped("EMOJI_QUEUE_POLL_MS", 750.0, 250.0, 5000.0);
    eprintln!("[EmojiQueue] Worker starting (concurrency={concurrency}, pollMs={poll})");
    let weak = std::sync::Arc::downgrade(state);
    let running = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(poll));
        loop {
            tick.tick().await;
            let Some(state) = weak.upgrade() else { return };
            let free = concurrency.saturating_sub(running.load(Ordering::SeqCst));
            if free == 0 {
                continue;
            }
            let queued: Vec<String> = {
                let db = state.db.as_ref().expect("checked at start").lock().unwrap();
                db.prepare("SELECT job_id FROM emoji_jobs WHERE status = 'queued' ORDER BY created_at ASC LIMIT ?")
                    .and_then(|mut st| st.query_map([free as i64], |r| r.get(0))?.collect())
                    .unwrap_or_default()
            };
            for id in queued {
                if running.load(Ordering::SeqCst) >= concurrency {
                    break;
                }
                running.fetch_add(1, Ordering::SeqCst);
                let (state, running) = (state.clone(), running.clone());
                tokio::spawn(async move {
                    if let Err(e) = run(&state, &id).await {
                        eprintln!("[EmojiQueue] Job failed: {id} {e}");
                        if let Some(db) = &state.db {
                            let _ = set_status(&db.lock().unwrap(), &id, "error", &[("error_message", Some(e))]);
                        }
                        announce(&state);
                    }
                    running.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }
    });
}
