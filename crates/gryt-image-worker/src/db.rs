use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params};

pub struct Job {
    pub file_id: String,
    pub status: String,
    pub raw_s3_key: String,
    pub raw_content_type: String,
    pub raw_bytes: i64,
}

pub fn open(data_dir: &Path) -> rusqlite::Result<Connection> {
    let _ = std::fs::create_dir_all(data_dir);
    let db = Connection::open(data_dir.join("gryt.db"))?;
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.busy_timeout(std::time::Duration::from_millis(5000))?;
    Ok(db)
}

fn iso_now() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
}

// Each job comes with whether it is a video, so the worker can keep a slot free for pictures.
pub fn queued_jobs(db: &Connection, limit: usize) -> rusqlite::Result<Vec<(String, bool)>> {
    let mut q = db.prepare("SELECT job_id, created_at, raw_content_type LIKE 'video/%' FROM image_jobs WHERE status = 'queued' OR (status = 'processing' AND julianday(updated_at) < julianday('now', '-1 hour')) ORDER BY status DESC, created_at ASC LIMIT ?")?;
    q.query_map([limit.clamp(1, 200) as i64], |r| Ok((r.get(0)?, r.get::<_, Option<bool>>(2)?.unwrap_or(false))))?.collect()
}

pub fn claim(db: &Connection, job_id: &str) -> rusqlite::Result<Option<Job>> {
    db.query_row(
        "UPDATE image_jobs SET status = 'processing', updated_at = ? WHERE job_id = ? AND
         (status = 'queued' OR (status = 'processing' AND julianday(updated_at) < julianday('now', '-1 hour')))
         RETURNING file_id, status, raw_s3_key, raw_content_type, raw_bytes",
        params![iso_now(), job_id], |r| {
            Ok(Job { file_id: r.get(0)?, status: r.get(1)?, raw_s3_key: r.get(2)?, raw_content_type: r.get(3)?, raw_bytes: r.get::<_, Option<i64>>(4)?.unwrap_or(0) })
        },
    ).optional()
}

pub fn job(db: &Connection, job_id: &str) -> rusqlite::Result<Option<Job>> {
    db.query_row("SELECT file_id, status, raw_s3_key, raw_content_type, raw_bytes FROM image_jobs WHERE job_id = ?", [job_id], |r| {
        Ok(Job { file_id: r.get(0)?, status: r.get(1)?, raw_s3_key: r.get(2)?, raw_content_type: r.get(3)?, raw_bytes: r.get::<_, Option<i64>>(4)?.unwrap_or(0) })
    })
    .optional()
}

pub fn set_job_status(db: &Connection, job_id: &str, status: &str, error: Option<Option<&str>>) -> rusqlite::Result<()> {
    match error {
        None => db.execute("UPDATE image_jobs SET status = ?, updated_at = ? WHERE job_id = ?", params![status, iso_now(), job_id]),
        Some(e) => db.execute("UPDATE image_jobs SET status = ?, updated_at = ?, error_message = ? WHERE job_id = ?", params![status, iso_now(), e, job_id]),
    }
    .map(|_| ())
}

pub fn update_file(db: &Connection, file_id: &str, updates: &[(&str, Value)]) -> rusqlite::Result<()> {
    const COLUMNS: [&str; 9] = ["s3_key", "mime", "size", "thumbnail_key", "thumbnail_px", "dominant_color", "width", "height", "palette"];
    let set: Vec<&(&str, Value)> = COLUMNS.iter().filter_map(|c| updates.iter().find(|(k, _)| k == c)).collect();
    if set.is_empty() {
        return Ok(());
    }
    let sql = format!("UPDATE files SET {} WHERE file_id = ?", set.iter().map(|(k, _)| format!("{k} = ?")).collect::<Vec<_>>().join(", "));
    let mut vals: Vec<Value> = set.iter().map(|(_, v)| v.clone()).collect();
    vals.push(Value::Text(file_id.into()));
    db.execute(&sql, rusqlite::params_from_iter(vals)).map(|_| ())
}

pub fn files_missing_colour(db: &Connection, limit: usize) -> rusqlite::Result<Vec<(String, String, Option<String>)>> {
    let mut q = db.prepare("SELECT file_id, s3_key, mime FROM files WHERE dominant_color IS NULL AND mime LIKE 'image/%' AND s3_key NOT LIKE 'quarantine/%' ORDER BY created_at DESC LIMIT ?")?;
    q.query_map([limit.clamp(1, 200) as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
}

pub fn avatar_thumb_px(db: &Connection) -> Option<u32> {
    let v: Option<f64> = db.query_row("SELECT avatar_thumb_px FROM server_config WHERE id = 'config'", [], |r| r.get(0)).ok().flatten();
    v.filter(|n| n.is_finite() && *n > 0.0).map(|n| n.floor().min(f64::from(u32::MAX)) as u32)
}

pub fn undersized_avatar_thumbs(db: &Connection, px: u32, limit: usize) -> rusqlite::Result<Vec<(String, String, String, Option<String>)>> {
    let mut q = db.prepare(
        "SELECT file_id, s3_key, thumbnail_key, mime FROM files WHERE thumbnail_key IS NOT NULL AND s3_key LIKE 'avatars/%' AND (thumbnail_px IS NULL OR thumbnail_px < ?) ORDER BY created_at DESC LIMIT ?",
    )?;
    q.query_map(params![px, limit.clamp(1, 500) as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()
}

pub fn chat_video_mode(db: &Connection) -> crate::video::ChatMode {
    let v: Option<String> = db.query_row("SELECT chat_video_mode FROM server_config WHERE id = 'config'", [], |r| r.get(0)).ok().flatten();
    crate::video::ChatMode::parse(v.as_deref())
}

pub fn upload_max_bytes(db: &Connection) -> rusqlite::Result<i64> {
    let v: Option<Option<i64>> = db.query_row("SELECT upload_max_bytes FROM server_config WHERE id = 'config'", [], |r| r.get(0)).optional()?;
    Ok(v.flatten().unwrap_or(20 * 1024 * 1024))
}

#[cfg(test)]
mod tests {
    #[test]
    fn backfill_skips_quarantine() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE files (file_id TEXT, s3_key TEXT, mime TEXT, dominant_color TEXT, created_at TEXT);
            INSERT INTO files VALUES ('a', 'quarantine/uploads/a', 'image/png', NULL, '1'), ('b', 'uploads/b.png', 'image/png', NULL, '2');").unwrap();
        let ids: Vec<String> = super::files_missing_colour(&db, 10).unwrap().into_iter().map(|r| r.0).collect();
        assert_eq!(ids, ["b"]);
    }
}

#[test]
fn only_one_worker_claims_a_job_and_stale_processing_can_resume() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE image_jobs (job_id TEXT PRIMARY KEY, status TEXT, updated_at TEXT, created_at TEXT,
        file_id TEXT, raw_s3_key TEXT, raw_content_type TEXT, raw_bytes INTEGER);
        INSERT INTO image_jobs VALUES ('job', 'queued', '', '', 'file', 'key', 'image/png', 3);").unwrap();
    assert_eq!(claim(&db, "job").unwrap().unwrap().file_id, "file");
    assert!(claim(&db, "job").unwrap().is_none());
    assert!(queued_jobs(&db, 1).unwrap().is_empty());
    db.execute_batch("UPDATE image_jobs SET updated_at = datetime('now', '-2 hours')").unwrap();
    assert_eq!(queued_jobs(&db, 1).unwrap(), [("job".to_string(), false)]);
    assert!(claim(&db, "job").unwrap().is_some());
    db.execute_batch("UPDATE image_jobs SET status = 'done', updated_at = datetime('now', '-2 hours')").unwrap();
    assert!(claim(&db, "job").unwrap().is_none());
    db.execute_batch("INSERT INTO image_jobs VALUES ('clip', 'queued', '', '', 'file', 'key', 'Video/MP4', 3);").unwrap();
    assert_eq!(queued_jobs(&db, 5).unwrap(), [("clip".to_string(), true)]);
}
