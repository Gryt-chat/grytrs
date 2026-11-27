//! `db.ts`: one SQLite file, `reports.db` in DATA_DIR. The schema text is the TS service's
//! byte for byte, so either can open a database the other made.

use rusqlite::{Connection, OptionalExtension, params};

pub fn open(data_dir: &str) -> rusqlite::Result<Connection> {
    let _ = std::fs::create_dir_all(data_dir);
    let path = std::path::Path::new(data_dir).join("reports.db");
    let db = Connection::open(&path)?;
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.execute_batch("PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;")?;
    db.execute_batch(include_str!("schema.sql"))?;
    migrate(&db)?;
    eprintln!("[db] SQLite ready at {}", path.display());
    Ok(db)
}

fn columns(db: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = db.prepare(&format!("PRAGMA table_info({table})"))?;
    stmt.query_map([], |r| r.get::<_, String>(1))?.collect()
}

fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let have = columns(db, "reports")?;
    if !columns(db, "admins")?.iter().any(|c| c == "email") {
        db.execute_batch("ALTER TABLE admins ADD COLUMN email TEXT")?;
        eprintln!("[db] Added admins.email");
    }
    db.execute_batch(include_str!("migrate.sql"))?;
    let additions = [
        ("status", "TEXT NOT NULL DEFAULT 'new'"),
        ("status_note", "TEXT"),
        ("status_at", "TEXT"),
        ("task_id", "INTEGER"),
        ("task_url", "TEXT"),
    ];
    for (name, definition) in additions {
        if !have.iter().any(|c| c == name) {
            db.execute_batch(&format!("ALTER TABLE reports ADD COLUMN {name} {definition}"))?;
            eprintln!("[db] Added reports.{name}");
        }
    }
    if have.iter().any(|c| c == "archived_at") {
        db.execute_batch("UPDATE reports SET status = 'resolved' WHERE archived_at IS NOT NULL AND status = 'new'")?;
    }
    db.execute_batch("CREATE INDEX IF NOT EXISTS idx_reports_status ON reports (status, received_at)")
}

pub struct NewReport<'a> {
    pub id: &'a str,
    pub received_at: &'a str,
    pub ty: &'a str,
    pub title: Option<String>,
    pub message: String,
    pub contact: Option<String>,
    pub app_id: &'a str,
    pub app_version: Option<String>,
    pub app_build: Option<String>,
    pub app_channel: Option<String>,
    pub app_commit: Option<String>,
    pub install_id: Option<String>,
    pub platform: Option<String>,
    pub os_version: Option<String>,
    pub device_model: Option<String>,
    pub identity_subject: Option<&'a str>,
    pub ip: &'a str,
    pub user_agent: Option<String>,
    pub payload: String,
}

pub fn insert_report(db: &Connection, r: &NewReport) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO reports (
         id, received_at, type, title, message, contact,
         app_id, app_version, app_build, app_channel, app_commit, install_id,
         platform, os_version, device_model,
         identity_subject, ip, user_agent, payload
       ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            r.id, r.received_at, r.ty, r.title, r.message, r.contact, r.app_id, r.app_version, r.app_build, r.app_channel, r.app_commit,
            r.install_id, r.platform, r.os_version, r.device_model, r.identity_subject, r.ip, r.user_agent, r.payload
        ],
    )
    .map(|_| ())
}

/// `findBan`: the id of a live ban on this target.
pub fn find_ban(db: &Connection, kind: &str, value: &str, now_iso: &str) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "SELECT id FROM bans WHERE kind = ? AND value = ? AND (expires_at IS NULL OR expires_at > ?) LIMIT 1",
        params![kind, value, now_iso],
        |r| r.get(0),
    )
    .optional()
}

pub fn record_rate_event(db: &Connection, bucket: &str, at: i64) -> rusqlite::Result<()> {
    db.execute("INSERT INTO rate_events (bucket, at) VALUES (?, ?)", params![bucket, at]).map(|_| ())
}

pub fn count_rate_events(db: &Connection, bucket: &str, since: i64) -> rusqlite::Result<i64> {
    db.query_row("SELECT COUNT(*) AS n FROM rate_events WHERE bucket = ? AND at >= ?", params![bucket, since], |r| r.get(0))
}

pub fn prune_rate_events(db: &Connection, before: i64) -> rusqlite::Result<()> {
    db.execute("DELETE FROM rate_events WHERE at < ?", [before]).map(|_| ())
}

pub fn scrub_report_identifiers(db: &Connection, before: &str) -> rusqlite::Result<usize> {
    db.execute(
        "UPDATE reports SET ip = NULL, identity_subject = NULL
       WHERE received_at < ?
         AND (ip IS NOT NULL OR identity_subject IS NOT NULL)",
        [before],
    )
}

/// `claimAssertion`: a jti is good once.
pub fn claim_assertion(db: &Connection, jti: &str, expires_at: f64, now_ms: i64) -> rusqlite::Result<bool> {
    db.execute("DELETE FROM seen_assertions WHERE expires_at < ?", [now_ms])?;
    let seen: Option<String> = db.query_row("SELECT jti FROM seen_assertions WHERE jti = ?", [jti], |r| r.get(0)).optional()?;
    if seen.is_some() {
        return Ok(false);
    }
    db.execute("INSERT INTO seen_assertions (jti, expires_at) VALUES (?, ?)", params![jti, expires_at])?;
    Ok(true)
}

pub fn record_unknown_apps(db: &Connection, ids: &[String], now_iso: &str) -> rusqlite::Result<()> {
    let mut stmt = db.prepare(
        "INSERT INTO unknown_apps (app_id, first_seen, last_seen) VALUES (?, ?, ?)
     ON CONFLICT(app_id) DO UPDATE SET last_seen = excluded.last_seen, sightings = sightings + 1",
    )?;
    for id in ids {
        stmt.execute(params![id, now_iso, now_iso])?;
    }
    Ok(())
}

/// Seen since `since_iso`, most seen first.
pub fn list_unknown_apps(db: &Connection, since_iso: &str, limit: i64) -> rusqlite::Result<Vec<String>> {
    let mut stmt = db.prepare("SELECT app_id FROM unknown_apps WHERE last_seen >= ? ORDER BY sightings DESC, app_id LIMIT ?")?;
    stmt.query_map(params![since_iso, limit], |r| r.get(0))?.collect()
}

pub fn prune_unknown_apps(db: &Connection, before_iso: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM unknown_apps WHERE last_seen < ?", [before_iso]).map(|_| ())
}
