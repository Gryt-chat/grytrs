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
    pub ip: Option<&'a str>,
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

use crate::json::{self, Obj, Value};
use rusqlite::types::{Value as Sql, ValueRef};

fn cell(v: ValueRef) -> Value {
    match v {
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
        ValueRef::Integer(i) => Value::Num(i as f64),
        ValueRef::Real(f) => Value::Num(f),
        ValueRef::Text(t) => Value::Str(json::u(&String::from_utf8_lossy(t))),
    }
}

/// Rows as JS objects: column order as selected, values as node:sqlite hands them over.
fn objects(db: &Connection, sql: &str, args: &[Sql]) -> rusqlite::Result<Vec<Obj>> {
    let mut stmt = db.prepare(sql)?;
    let names: Vec<String> = stmt.column_names().into_iter().map(|n| n.to_string()).collect();
    let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let mut o = Obj::default();
        for (i, n) in names.iter().enumerate() {
            o.set(json::u(n), cell(r.get_ref(i)?));
        }
        out.push(o);
    }
    Ok(out)
}

fn count(db: &Connection, sql: &str, args: &[Sql]) -> rusqlite::Result<i64> {
    db.query_row(sql, rusqlite::params_from_iter(args), |r| r.get(0))
}

pub fn get_report(db: &Connection, id: &str) -> rusqlite::Result<Option<Obj>> {
    Ok(objects(db, "SELECT * FROM reports WHERE id = ?", &[id.to_string().into()])?.into_iter().next())
}

const OPEN: [&str; 2] = ["new", "open"];

#[derive(Default)]
pub struct ListFilter {
    pub ty: Option<String>,
    pub verdict: Option<String>,
    pub triage: Option<String>,
    pub status: Option<String>,
    pub shelf: String,
    pub unread_only: bool,
    pub search: Option<String>,
}

fn where_for(f: &ListFilter) -> (String, Vec<Sql>) {
    let (mut w, mut args): (Vec<String>, Vec<Sql>) = (Vec::new(), Vec::new());
    for (col, v) in [("type", &f.ty), ("triage_verdict", &f.verdict), ("triage_status", &f.triage), ("status", &f.status)] {
        if let Some(v) = v {
            w.push(format!("{col} = ?"));
            args.push(v.clone().into());
        }
    }
    if f.status.is_some() {
    } else if f.shelf == "closed" {
        w.push("status NOT IN (?,?)".into());
        args.extend(OPEN.iter().map(|s| Sql::from(s.to_string())));
    } else if f.shelf != "all" {
        w.push("status IN (?,?)".into());
        args.extend(OPEN.iter().map(|s| Sql::from(s.to_string())));
    }
    if f.unread_only {
        w.push("read_at IS NULL".into());
    }
    if let Some(q) = &f.search {
        w.push("(message LIKE ? OR title LIKE ? OR triage_summary LIKE ?)".into());
        args.extend(std::iter::repeat_n(Sql::from(format!("%{q}%")), 3));
    }
    (if w.is_empty() { String::new() } else { format!(" WHERE {}", w.join(" AND ")) }, args)
}

const SUMMARY_COLUMNS: &str = "id, received_at, type, title, message, contact,
  app_id, app_version, app_build, app_channel, app_commit, install_id,
  platform, os_version, device_model, identity_subject, ip, user_agent,
  triage_status, triage_attempts, triage_verdict, triage_priority,
  triage_summary, triage_area, triage_duplicate_of, triage_reasoning,
  triage_model, triage_at, triage_error,
  status, status_note, status_at, task_id, task_url, read_at, notified_at";

/// `offset` is a JS number: a huge one is a REAL, which SQLite refuses.
pub fn list_reports(db: &Connection, f: &ListFilter, limit: i64, offset: f64) -> rusqlite::Result<Vec<Obj>> {
    let (sql, mut args) = where_for(f);
    args.push(limit.into());
    args.push(offset.into());
    objects(db, &format!("SELECT {SUMMARY_COLUMNS} FROM reports{sql} ORDER BY received_at DESC LIMIT ? OFFSET ?"), &args)
}

pub fn count_reports(db: &Connection, f: &ListFilter) -> rusqlite::Result<i64> {
    let (sql, args) = where_for(f);
    count(db, &format!("SELECT COUNT(*) AS n FROM reports{sql}"), &args)
}

pub fn mark_read(db: &Connection, id: &str, at: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE reports SET read_at = COALESCE(read_at, ?) WHERE id = ?", params![at, id]).map(|_| ())
}

pub fn set_notified(db: &Connection, id: &str, at: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE reports SET notified_at = ? WHERE id = ?", params![at, id]).map(|_| ())
}

/// Reports waiting for the triage pass, oldest first.
pub fn pending_triage(db: &Connection, limit: i64, max_attempts: i64) -> rusqlite::Result<Vec<Obj>> {
    objects(db, "SELECT * FROM reports WHERE triage_status = 'pending' AND triage_attempts < ? ORDER BY received_at ASC LIMIT ?", &[max_attempts.into(), limit.into()])
}

/// The last N triaged reports, for duplicate spotting.
pub fn recent_summaries(db: &Connection, limit: i64) -> rusqlite::Result<Vec<Obj>> {
    objects(db, "SELECT * FROM reports WHERE triage_summary IS NOT NULL ORDER BY received_at DESC LIMIT ?", &[limit.into()])
}

/// verdict, priority, summary, area, duplicate_of, reasoning, model, at, id.
pub fn save_triage(db: &Connection, args: &[Sql; 9]) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE reports SET
         triage_status = 'done',
         triage_attempts = triage_attempts + 1,
         triage_verdict = ?, triage_priority = ?, triage_summary = ?,
         triage_area = ?, triage_duplicate_of = ?, triage_reasoning = ?,
         triage_model = ?, triage_at = ?, triage_error = NULL
       WHERE id = ?",
        rusqlite::params_from_iter(args),
    )
    .map(|_| ())
}

pub fn fail_triage(db: &Connection, id: &str, message: &str, max_attempts: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE reports SET
         triage_attempts = triage_attempts + 1,
         triage_error = ?,
         triage_status = CASE WHEN triage_attempts + 1 >= ? THEN 'error' ELSE 'pending' END
       WHERE id = ?",
        params![message, max_attempts, id],
    )
    .map(|_| ())
}

fn noise_column(kind: &str) -> &'static str {
    if kind == "subject" { "identity_subject" } else { "ip" }
}

/// How many reports from this submitter triage called `noise` lately.
pub fn count_noise_from(db: &Connection, kind: &str, value: &str, since: &str) -> rusqlite::Result<i64> {
    let sql = format!("SELECT COUNT(*) AS n FROM reports WHERE {} = ? AND triage_verdict = 'noise' AND received_at >= ?", noise_column(kind));
    db.query_row(&sql, params![value, since], |r| r.get(0))
}

/// The report ids behind that count, for a ban reason somebody can check.
pub fn noise_report_ids(db: &Connection, kind: &str, value: &str, since: &str, limit: i64) -> rusqlite::Result<Vec<String>> {
    let sql = format!("SELECT id FROM reports WHERE {} = ? AND triage_verdict = 'noise' AND received_at >= ? ORDER BY received_at DESC LIMIT ?", noise_column(kind));
    db.prepare(&sql)?.query_map(params![value, since, limit], |r| r.get(0))?.collect()
}

pub fn reset_triage(db: &Connection, id: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE reports SET triage_status = 'pending', triage_attempts = 0, triage_error = NULL WHERE id = ?", [id]).map(|_| ())
}

pub fn set_task(db: &Connection, id: &str, task_id: f64, task_url: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE reports SET task_id = ?, task_url = ? WHERE id = ?", params![task_id, task_url, id]).map(|_| ())
}

pub fn set_status(db: &Connection, id: &str, status: &str, note: Option<&str>, at: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE reports SET status = ?, status_note = ?, status_at = ? WHERE id = ?", params![status, note, at, id]).map(|_| ())
}

/// `deleteReport`: the note's `deleted_at` and the task url the report had, or None if there was no such report.
pub fn delete_report(db: &Connection, id: &str, by: &str, reason: Option<&str>, at: &str) -> rusqlite::Result<Option<(Value, Value)>> {
    let Some(report) = get_report(db, id)? else { return Ok(None) };
    let task_url = report.get("task_url").cloned().unwrap_or(Value::Null);
    let url_sql: Option<String> = match &task_url {
        Value::Str(s) => Some(json::utf8(s)),
        _ => None,
    };
    db.execute_batch("BEGIN")?;
    let done = db
        .execute("INSERT OR REPLACE INTO deletions (report_id, deleted_at, deleted_by, reason, task_url) VALUES (?, ?, ?, ?, ?)", params![id, at, by, reason, url_sql])
        .and_then(|_| db.execute("DELETE FROM reports WHERE id = ?", [id]));
    match done {
        Ok(_) => db.execute_batch("COMMIT")?,
        Err(e) => {
            let _ = db.execute_batch("ROLLBACK");
            return Err(e);
        }
    }
    Ok(Some((json::s(at), task_url)))
}

pub fn add_ban(db: &Connection, args: &[Sql; 6]) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO bans (id, kind, value, reason, created_at, expires_at)
       VALUES (?,?,?,?,?,?)
       ON CONFLICT (kind, value) DO UPDATE SET
         reason = excluded.reason, expires_at = excluded.expires_at",
        rusqlite::params_from_iter(args),
    )
    .map(|_| ())
}

pub fn remove_ban(db: &Connection, id: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM bans WHERE id = ?", [id]).map(|_| ())
}

pub fn list_bans(db: &Connection) -> rusqlite::Result<Vec<Obj>> {
    objects(db, "SELECT * FROM bans ORDER BY created_at DESC", &[])
}

pub fn list_admins(db: &Connection) -> rusqlite::Result<Vec<Obj>> {
    objects(db, "SELECT * FROM admins ORDER BY added_at ASC", &[])
}

pub fn count_admins(db: &Connection) -> rusqlite::Result<i64> {
    count(db, "SELECT COUNT(*) AS n FROM admins", &[])
}

pub fn add_admin(db: &Connection, id: &str, identifier: &str, note: Option<&str>, added_at: &str, added_by: Option<&str>) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO admins (id, identifier, note, added_at, added_by)
       VALUES (?,?,?,?,?)
       ON CONFLICT (identifier) DO UPDATE SET note = excluded.note",
        params![id, identifier, note, added_at, added_by],
    )
    .map(|_| ())
}

/// `findAdmin`: the id of the entry admitting this person, matched on the user id first.
pub fn find_admin(db: &Connection, subject: &str, username: &str, email: Option<&str>) -> rusqlite::Result<Option<String>> {
    let mut stmt = db.prepare(
        "SELECT id FROM admins
          WHERE subject = ?
             OR (subject IS NULL AND (
                   LOWER(identifier) = LOWER(?)
                OR LOWER(identifier) = LOWER(?)
                OR identifier = ?))
          LIMIT 1",
    )?;
    let mut rows = stmt.query(params![subject, username, email.unwrap_or("\u{0}no-email"), subject])?;
    rows.next()?.map(|r| r.get(0)).transpose()
}

/// `touchAdmin`: pin the entry to the user id; a null email does not overwrite.
pub fn touch_admin(db: &Connection, id: &str, subject: &str, name: &str, at: &str, email: Option<&str>) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE admins
          SET subject = ?, name = ?, last_seen_at = ?,
              email = COALESCE(?, email)
        WHERE id = ?",
        params![subject, name, at, email, id],
    )
    .map(|_| ())
}

pub fn remove_admin(db: &Connection, id: &str) -> rusqlite::Result<()> {
    db.execute("DELETE FROM admins WHERE id = ?", [id]).map(|_| ())
}

/// `stats()`, in its key order.
pub fn stats(db: &Connection) -> rusqlite::Result<Vec<(&'static str, Value)>> {
    let n = |sql: &str, args: &[Sql]| count(db, sql, args).map(|n| Value::Num(n as f64));
    let open: Vec<Sql> = OPEN.iter().map(|s| Sql::from(s.to_string())).collect();
    let mut by_plan = Obj::default();
    let mut stmt = db.prepare("SELECT COALESCE(plan, 'none') AS plan, COUNT(*) AS n FROM waitlist GROUP BY plan")?;
    for r in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (plan, c) = r?;
        by_plan.set(json::u(&plan), Value::Num(c as f64));
    }
    Ok(vec![
        ("total", n("SELECT COUNT(*) AS n FROM reports", &[])?),
        ("open", n("SELECT COUNT(*) AS n FROM reports WHERE status IN (?,?)", &open)?),
        ("unread", n("SELECT COUNT(*) AS n FROM reports WHERE read_at IS NULL AND status IN (?,?)", &open)?),
        ("pending", n("SELECT COUNT(*) AS n FROM reports WHERE triage_status = 'pending'", &[])?),
        ("bugs", n("SELECT COUNT(*) AS n FROM reports WHERE type = 'bug'", &[])?),
        ("feedback", n("SELECT COUNT(*) AS n FROM reports WHERE type = 'feedback'", &[])?),
        ("waitlist", n("SELECT COUNT(*) AS n FROM waitlist", &[])?),
        ("waitlistByPlan", Value::Obj(by_plan)),
        ("waitlistNews", n("SELECT COUNT(*) AS n FROM waitlist WHERE news = 1", &[])?),
    ])
}

/// How many of each type arrived in a window: two counts, so a week with no feedback reports zero.
pub fn count_by_type_between(db: &Connection, from: &str, to: &str) -> rusqlite::Result<(i64, i64)> {
    let one = |ty: &str| count(db, "SELECT COUNT(*) AS n FROM reports WHERE type = ? AND received_at >= ? AND received_at < ?", &[ty.to_string().into(), from.to_string().into(), to.to_string().into()]);
    Ok((one("bug")?, one("feedback")?))
}

pub fn totals_by_type(db: &Connection) -> rusqlite::Result<(i64, i64)> {
    let one = |ty: &str| count(db, "SELECT COUNT(*) AS n FROM reports WHERE type = ?", &[ty.to_string().into()]);
    Ok((one("bug")?, one("feedback")?))
}

/// Which app they came from, most first.
pub fn totals_by_app(db: &Connection) -> rusqlite::Result<Vec<(String, i64)>> {
    db.prepare("SELECT app_id AS app, COUNT(*) AS n FROM reports GROUP BY app_id ORDER BY n DESC")?
        .query_map([], |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or("unknown".into()), r.get(1)?)))?
        .collect()
}

/// Everyone on the allowlist who can actually be reached: the stored address, or what was typed to add them if that was one.
pub fn admin_emails(db: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for row in objects(db, "SELECT * FROM admins", &[])? {
        let get = |k: &str| match row.get(k) {
            Some(Value::Str(s)) => Some(json::utf8(s)),
            _ => None,
        };
        let identifier = get("identifier").unwrap_or_default();
        let Some(email) = get("email").or_else(|| identifier.contains('@').then(|| identifier.clone())).filter(|e| !e.is_empty()) else { continue };
        let key = json::utf8(&json::lower(&json::u(&email)));
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push((get("name").unwrap_or(identifier), email));
    }
    Ok(out)
}

pub fn record_digest(db: &Connection, sent_at: &str, covering: &str, sent_to: i64) -> rusqlite::Result<()> {
    db.execute("INSERT INTO digest_runs (sent_at, covering, sent_to) VALUES (?, ?, ?)", params![sent_at, covering, sent_to]).map(|_| ())
}

/// When the last digest went out, so a restart does not send a second one.
pub fn last_digest_at(db: &Connection) -> rusqlite::Result<Option<String>> {
    Ok(db.query_row("SELECT sent_at FROM digest_runs ORDER BY sent_at DESC LIMIT 1", [], |r| r.get::<_, String>(0)).optional()?.filter(|s| !s.is_empty()))
}

pub fn waitlist_by_plan(db: &Connection) -> rusqlite::Result<Vec<(String, i64)>> {
    db.prepare("SELECT COALESCE(plan, 'none') AS plan, COUNT(*) AS n FROM waitlist GROUP BY plan")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

pub fn waitlist_news_count(db: &Connection) -> rusqlite::Result<i64> {
    count(db, "SELECT COUNT(*) AS n FROM waitlist WHERE news = 1", &[])
}

pub fn waitlist_joined_between(db: &Connection, from: &str, to: &str) -> rusqlite::Result<i64> {
    count(db, "SELECT COUNT(*) AS n FROM waitlist WHERE joined_at >= ? AND joined_at < ?", &[from.to_string().into(), to.to_string().into()])
}

pub fn waitlist_count(db: &Connection) -> rusqlite::Result<i64> {
    count(db, "SELECT COUNT(*) AS n FROM waitlist", &[])
}
