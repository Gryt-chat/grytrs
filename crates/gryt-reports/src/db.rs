//! `db.ts`: one SQLite file, `reports.db` in DATA_DIR. The schema text is the TS service's
//! byte for byte, so either can open a database the other made.

use rusqlite::Connection;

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
