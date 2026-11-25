use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use rusqlite::{Connection, OpenFlags};

use super::*;

fn scratch() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("gryt-server-db-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn schema_error(dir: &Path) -> Vec<String> {
    match open(dir) {
        Err(OpenError::Schema(diff)) => diff,
        other => panic!("expected a schema error, got {other:?}"),
    }
}

#[test]
fn a_fresh_file_has_the_same_sqlite_master_as_a_fresh_ts_one() {
    let dir = scratch();
    let conn = open(&dir).unwrap();
    let mut stmt = conn.prepare("SELECT type, name, tbl_name, coalesce(sql, '') FROM sqlite_master ORDER BY rowid").unwrap();
    let ours: Vec<String> = stmt
        .query_map([], |r| {
            let cols: Vec<String> = (0..4).map(|i| r.get(i)).collect::<Result<_, _>>()?;
            Ok(cols.join("\t").replace('\n', "\\n"))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let theirs: Vec<&str> = include_str!("fresh_ts_master.tsv").lines().collect();
    assert_eq!(ours, theirs);
}

#[test]
fn a_fresh_file_is_seeded_and_opens_again() {
    let dir = scratch();
    let conn = open(&dir).unwrap();
    let roles: i64 = conn.query_row("SELECT count(*) FROM role_definitions WHERE is_system = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(roles, 5);
    let stamped: String =
        conn.query_row("SELECT value FROM schema_meta WHERE key = 'channel_rank_gates_migrated'", [], |r| r.get(0)).unwrap();
    assert!(stamped.ends_with('Z') && stamped.len() == 24, "{stamped}");
    let fts: i64 = conn.query_row("SELECT count(*) FROM messages_fts WHERE messages_fts MATCH 'x'", [], |r| r.get(0)).unwrap();
    assert_eq!(fts, 0);
    drop(conn);
    open(&dir).unwrap();
}

#[test]
fn column_order_and_sql_text_from_a_ts_migration_still_match() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    conn.execute_batch(
        "DROP TABLE schema_meta; CREATE TABLE schema_meta (value   TEXT NOT NULL, key TEXT PRIMARY KEY);",
    )
    .unwrap();
    drop(conn);
    // The table came back empty, so the migrations look like they never ran.
    assert!(schema_error(&dir).iter().all(|d| d.ends_with("hasn't run")));
}

#[test]
fn an_unknown_object_or_migration_is_refused() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    conn.execute_batch("INSERT INTO schema_meta VALUES ('from_the_future', '1')").unwrap();
    assert_eq!(schema_error(&dir), ["unknown migration from_the_future"]);
    conn.execute_batch("DELETE FROM schema_meta WHERE key = 'from_the_future'; UPDATE schema_meta SET value = '12' WHERE key = 'permission_schema_version'").unwrap();
    assert_eq!(schema_error(&dir), [r#"permission_schema_version is "12", not "11""#]);
    conn.execute_batch("CREATE TABLE extra (x); ALTER TABLE users ADD COLUMN y TEXT").unwrap();
    assert_eq!(schema_error(&dir), ["table users differs", "unknown table extra"]);
}

#[test]
fn the_write_probe_tells_busy_from_broken() {
    let dir = scratch();
    let conn = open(&dir).unwrap();
    assert_eq!(probe_write(&conn), WriteProbe::Ok);
    let ro = Connection::open_with_flags(dir.join("gryt.db"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(probe_write(&ro), WriteProbe::Failed);
    let other = Connection::open(dir.join("gryt.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(probe_write(&conn), WriteProbe::Busy);
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(probe_write(&conn), WriteProbe::Ok);
    let timeout: i64 = conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
    assert_eq!(timeout, 5000);
}
