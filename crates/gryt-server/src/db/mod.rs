//! `gryt.db`, the same file the TS server keeps. `schema.sql` and `seed.sql` are
//! generated from a fresh TS database by `scripts/server-parity/dump-schema.mjs`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rusqlite::{Connection, ErrorCode};

pub mod channels;
pub mod members;
pub mod messages;
mod migrate;
pub mod roles;

const SCHEMA: &str = include_str!("schema.sql");
const SEED: &str = include_str!("seed.sql");

#[derive(Debug)]
pub enum OpenError {
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    /// The file was written by a TS server older or newer than the one this matches.
    Schema(Vec<String>),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "couldn't create the data folder: {e}"),
            Self::Sqlite(e) => write!(f, "SQLite: {e}"),
            Self::Schema(diff) => write!(
                f,
                "gryt.db doesn't match the schema this server knows, so it won't touch it. \
                 Run the matching TS server on it once to migrate it. Differences: {}",
                diff.join("; ")
            ),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

pub fn open(data_dir: &Path) -> Result<Connection, OpenError> {
    std::fs::create_dir_all(data_dir).map_err(OpenError::Io)?;
    let mut conn = Connection::open(data_dir.join("gryt.db"))?;
    // WAL first: it's what lets the image worker write from its own process.
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    let empty: bool = conn.query_row("SELECT count(*) = 0 FROM sqlite_master", [], |r| r.get(0))?;
    if empty {
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.execute_batch(SEED)?;
        tx.commit()?;
    } else {
        let fresh = expected()?;
        let tx = conn.transaction()?;
        migrate::run(&tx, &fresh)?;
        check(&tx, &fresh)?;
        tx.commit()?;
    }
    // The image worker reads it; TS writes it on every start.
    conn.execute("UPDATE server_config SET avatar_thumb_px = 128", [])?;
    Ok(conn)
}

fn expected() -> rusqlite::Result<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(SEED)?;
    Ok(conn)
}

/// Columns are compared as a set: a TS migration appends with ALTER, so an old
/// file has the same columns as a fresh one in another order and other SQL text.
fn describe(conn: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master")?;
    let rows: Vec<(String, String, String, Option<String>)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
    let mut out = BTreeMap::new();
    for (kind, name, table, sql) in rows {
        let sql = sql.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "));
        let shape = match (kind.as_str(), sql) {
            ("table", Some(sql)) if !sql.starts_with("CREATE VIRTUAL TABLE") => {
                let cols = pragma_rows(conn, "table_xinfo", &name, &[1, 2, 3, 4, 5])?;
                let fks = pragma_rows(conn, "foreign_key_list", &name, &[2, 3, 4, 5, 6, 7])?;
                format!("{cols:?} {fks:?}")
            }
            (_, Some(sql)) => sql,
            (_, None) => format!("on {table} {:?}", pragma_rows(conn, "index_info", &name, &[0, 2])?),
        };
        out.insert(format!("{kind} {name}"), shape);
    }
    Ok(out)
}

fn pragma_rows(conn: &Connection, pragma: &str, arg: &str, cols: &[usize]) -> rusqlite::Result<BTreeSet<String>> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM pragma_{pragma}(?1)"))?;
    stmt.query_map([arg], |r| {
        cols.iter().map(|&i| r.get::<_, rusqlite::types::Value>(i).map(|v| format!("{v:?}"))).collect::<Result<Vec<_>, _>>()
    })?
    .map(|r| r.map(|v| v.join("|")))
    .collect()
}

fn meta(conn: &Connection) -> rusqlite::Result<BTreeMap<String, String>> {
    let mut stmt = conn.prepare("SELECT key, value FROM schema_meta")?;
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// Written while running rather than by a migration, so a fresh file lacks them.
const RUNTIME_META: &[&str] = &["default_channels_seeded"];

/// Every object and every `schema_meta` key a fresh TS file has, and nothing more.
fn check(conn: &Connection, want_conn: &Connection) -> Result<(), OpenError> {
    let (want, have) = (describe(want_conn)?, describe(conn)?);
    let mut diff = Vec::new();
    for (k, v) in &want {
        match have.get(k) {
            None => diff.push(format!("missing {k}")),
            Some(h) if h != v => diff.push(format!("{k} differs")),
            _ => {}
        }
    }
    diff.extend(have.keys().filter(|k| !want.contains_key(*k)).map(|k| format!("unknown {k}")));
    if diff.is_empty() {
        let (want_meta, have_meta) = (meta(want_conn)?, meta(conn)?);
        for key in want_meta.keys().filter(|k| !have_meta.contains_key(*k)) {
            diff.push(format!("migration {key} hasn't run"));
        }
        for key in have_meta.keys().filter(|k| !want_meta.contains_key(*k) && !RUNTIME_META.contains(&k.as_str())) {
            diff.push(format!("unknown migration {key}"));
        }
        let version = "permission_schema_version";
        if want_meta.get(version) != have_meta.get(version) && have_meta.contains_key(version) {
            diff.push(format!("{version} is {:?}, not {:?}", have_meta[version], want_meta[version]));
        }
    }
    if diff.is_empty() { Ok(()) } else { Err(OpenError::Schema(diff)) }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WriteProbe {
    Ok,
    Busy,
    Failed,
}

/// Writes a row and rolls it back. BEGIN IMMEDIATE alone succeeds on a read-only
/// file, and busy_timeout is 0 here so a writer in another process can't stall us.
pub fn probe_write(conn: &Connection) -> WriteProbe {
    if !conn.is_autocommit() {
        return WriteProbe::Busy;
    }
    let Ok(timeout) = conn.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0)) else {
        return WriteProbe::Failed;
    };
    let _ = conn.pragma_update(None, "busy_timeout", 0);
    let result = conn.execute_batch("BEGIN IMMEDIATE").and_then(|()| {
        let wrote = conn.execute("INSERT OR REPLACE INTO schema_meta (key, value) VALUES ('write_probe', '')", []);
        conn.execute_batch("ROLLBACK")?;
        wrote
    });
    let _ = conn.pragma_update(None, "busy_timeout", timeout);
    match result {
        Ok(_) => WriteProbe::Ok,
        Err(e) if matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)) => WriteProbe::Busy,
        Err(_) => WriteProbe::Failed,
    }
}

#[cfg(test)]
mod tests;
