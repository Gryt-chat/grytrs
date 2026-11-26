//! `jobs/mediaSweep.ts`: files nothing points at any more are deleted, record and all.

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;

use crate::http::State;

struct Stored {
    file_id: String,
    s3_key: String,
    thumbnail_key: Option<String>,
    created_at: String,
}

fn all_files(db: &Connection) -> rusqlite::Result<Vec<Stored>> {
    db.prepare("SELECT file_id, s3_key, thumbnail_key, created_at FROM files")?
        .query_map([], |r| Ok(Stored { file_id: r.get(0)?, s3_key: r.get(1)?, thumbnail_key: r.get(2)?, created_at: r.get(3)? }))?
        .collect()
}

/// `referencedFileIds`: one list for both deleters, so neither removes what the other keeps.
fn referenced(db: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut ids = crate::db::messages::referenced_by_messages(db)?;
    for sql in [
        "SELECT avatar_file_id FROM users WHERE avatar_file_id IS NOT NULL",
        "SELECT banner_file_id FROM users WHERE banner_file_id IS NOT NULL",
        "SELECT icon_file_id FROM conversations WHERE kind = 'group' AND icon_file_id IS NOT NULL",
        "SELECT avatar_file_id FROM webhooks WHERE avatar_file_id IS NOT NULL",
    ] {
        for id in db.prepare(sql)?.query_map([], |r| r.get::<_, String>(0))? {
            ids.insert(id?);
        }
    }
    Ok(ids)
}

fn remove_all(db: &Connection, data_dir: &Path, files: Vec<Stored>, what: &str) -> (usize, usize) {
    let (mut deleted, mut errors) = (0, 0);
    for f in files {
        let gone = crate::storage::remove(data_dir, &f.s3_key).map_err(|e| e.to_string()).and_then(|()| {
            if let Some(t) = &f.thumbnail_key
                && let Err(e) = crate::storage::remove(data_dir, t)
            {
                eprintln!("[media-sweep] thumbnail delete failed {e}");
            }
            db.execute("DELETE FROM files WHERE file_id = ?", [&f.file_id]).map_err(|e| e.to_string())
        });
        match gone {
            Ok(_) => deleted += 1,
            Err(e) => {
                eprintln!("[media-sweep] {what} failed for {} ({}): {e}", f.file_id, f.s3_key);
                errors += 1;
            }
        }
    }
    (deleted, errors)
}

/// `deleteFilesNow`: trusts its caller to have checked nothing points at them.
pub(crate) fn delete_now(db: &Connection, data_dir: &Path, ids: &[String]) -> rusqlite::Result<(usize, usize)> {
    if ids.is_empty() {
        return Ok((0, 0));
    }
    let wanted: HashSet<&String> = ids.iter().collect();
    let files = all_files(db)?.into_iter().filter(|f| wanted.contains(&f.file_id)).collect();
    let (deleted, errors) = remove_all(db, data_dir, files, "Immediate delete");
    if deleted + errors > 0 {
        eprintln!("[media-sweep] Immediate delete: {deleted} removed, {errors} left for the sweep");
    }
    Ok((deleted, errors))
}

/// `deleteUnreferencedFiles`: a file can be on several messages, since forwarding one is enough.
pub(crate) fn delete_unreferenced(db: &Connection, data_dir: &Path, ids: &[String]) -> rusqlite::Result<(usize, usize)> {
    if ids.is_empty() {
        return Ok((0, 0));
    }
    let refs = referenced(db)?;
    let orphans: Vec<String> = ids.iter().filter(|id| !refs.contains(*id)).cloned().collect();
    delete_now(db, data_dir, &orphans)
}

/// `runMediaSweep`: an orphan is kept until it is older than the grace period, measured from upload.
pub(crate) fn sweep(db: &Connection, data_dir: &Path, now: i64, grace_ms: i64) -> rusqlite::Result<(usize, usize)> {
    let (files, refs) = (all_files(db)?, referenced(db)?);
    let orphans: Vec<Stored> = files
        .into_iter()
        .filter(|f| !refs.contains(&f.file_id) && crate::time::parse_iso(&f.created_at).is_some_and(|t| now - t > grace_ms))
        .collect();
    if orphans.is_empty() {
        return Ok((0, 0));
    }
    eprintln!("[media-sweep] Found {} orphaned file(s) to clean up", orphans.len());
    let (deleted, errors) = remove_all(db, data_dir, orphans, "Delete");
    eprintln!("[media-sweep] Sweep complete: {deleted} deleted, {errors} errors");
    Ok((deleted, errors))
}

fn env_ms(key: &str, fallback: i64) -> i64 {
    std::env::var(key).ok().and_then(|v| crate::js::parse_int(&v)).unwrap_or(fallback)
}

/// `startMediaSweep`: 30 s after start, then every interval.
pub(crate) fn start(state: &std::sync::Arc<State>) {
    if crate::storage::disabled() || state.db.is_none() {
        return;
    }
    let (every, grace) = (env_ms("MEDIA_SWEEP_INTERVAL_MS", 600_000), env_ms("MEDIA_SWEEP_GRACE_MS", 1_800_000));
    eprintln!("[media-sweep] Starting periodic sweep every {}s (grace period: {}s)", (every as f64 / 1000.0).round(), (grace as f64 / 1000.0).round());
    let run = move |state: &std::sync::Weak<State>| {
        let Some(s) = state.upgrade() else { return false };
        if let Some(db) = &s.db
            && let Err(e) = sweep(&db.lock().unwrap(), &s.cfg.data_dir, crate::time::now_ms(), grace)
        {
            eprintln!("[media-sweep] Sweep failed: {e}");
        }
        true
    };
    let (first, ticks) = (std::sync::Arc::downgrade(state), std::sync::Arc::downgrade(state));
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        run(&first);
    });
    tokio::spawn(async move {
        let every = Duration::from_millis(every.max(1) as u64);
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
        loop {
            tick.tick().await;
            if !run(&ticks) {
                return;
            }
        }
    });
}
