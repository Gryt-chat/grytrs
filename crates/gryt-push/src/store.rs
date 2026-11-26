//! `db.ts`: `push.db`, keyed by a hash of the capability, never the capability itself. A copy
//! of the file holds device tokens but nothing that can make one ring.

use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub platform: String,
    pub token: String,
    pub env: String,
    /// An Android app that opens sealed previews itself, so it's sent data-only messages.
    pub opens: bool,
}

pub struct Store {
    db: Mutex<Connection>,
}

type R<T> = rusqlite::Result<T>;

impl Store {
    pub fn new(path: &str) -> R<Store> {
        let db = Connection::open(path)?;
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        db.execute_batch(
            "PRAGMA busy_timeout = 5000;
            CREATE TABLE IF NOT EXISTS devices (
              cap_hash     TEXT PRIMARY KEY,
              platform     TEXT NOT NULL,
              token        TEXT NOT NULL,
              env          TEXT NOT NULL,
              created_at   INTEGER NOT NULL,
              last_used_at INTEGER NOT NULL
            )",
        )?;
        let has_opens = db.prepare("PRAGMA table_info(devices)")?.query_map([], |r| r.get::<_, String>(1))?.any(|c| c.is_ok_and(|c| c == "opens"));
        if !has_opens {
            db.execute_batch("ALTER TABLE devices ADD COLUMN opens INTEGER NOT NULL DEFAULT 0")?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS daily_counts (
              day      TEXT NOT NULL,
              event    TEXT NOT NULL,
              platform TEXT NOT NULL,
              kind     TEXT NOT NULL,
              n        INTEGER NOT NULL,
              PRIMARY KEY (day, event, platform, kind)
            )",
        )?;
        Ok(Store { db: Mutex::new(db) })
    }

    pub fn open(data_dir: &str) -> Result<Store, String> {
        if data_dir == ":memory:" {
            return Store::new(":memory:").map_err(|e| e.to_string());
        }
        std::fs::create_dir_all(data_dir).map_err(|e| format!("{data_dir}: {e}"))?;
        Store::new(&std::path::Path::new(data_dir).join("push.db").to_string_lossy()).map_err(|e| e.to_string())
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn add(&self, cap_hash: &str, d: &Device, now: i64) -> R<()> {
        self.db().execute(
            "INSERT INTO devices (cap_hash, platform, token, env, opens, created_at, last_used_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![cap_hash, d.platform, d.token, d.env, i64::from(d.opens), now, now],
        )?;
        Ok(())
    }

    pub fn get(&self, cap_hash: &str) -> R<Option<Device>> {
        self.db()
            .query_row("SELECT platform, token, env, opens FROM devices WHERE cap_hash = ?", [cap_hash], |r| {
                Ok(Device { platform: r.get(0)?, token: r.get(1)?, env: r.get(2)?, opens: r.get::<_, i64>(3)? == 1 })
            })
            .optional()
    }

    pub fn touch(&self, cap_hash: &str, now: i64) -> R<()> {
        self.db().execute("UPDATE devices SET last_used_at = ? WHERE cap_hash = ?", params![now, cap_hash]).map(drop)
    }

    pub fn remove(&self, cap_hash: &str) -> R<bool> {
        Ok(self.db().execute("DELETE FROM devices WHERE cap_hash = ?", [cap_hash])? > 0)
    }

    /// The platform said the token is dead, so every capability pointing at it is too.
    pub fn remove_token(&self, token: &str) -> R<usize> {
        self.db().execute("DELETE FROM devices WHERE token = ?", [token])
    }

    pub fn prune_idle(&self, before: i64) -> R<usize> {
        self.db().execute("DELETE FROM devices WHERE last_used_at < ?", [before])
    }

    /// `kind` is the push kind for `sent`, and empty for the rest. Days are UTC.
    pub fn bump(&self, event: &str, platform: &str, kind: &str, now: i64) -> R<()> {
        self.db()
            .execute(
                "INSERT INTO daily_counts (day, event, platform, kind, n) VALUES (?, ?, ?, ?, 1) ON CONFLICT (day, event, platform, kind) DO UPDATE SET n = n + 1",
                params![day(now), event, platform, kind],
            )
            .map(drop)
    }

    pub fn count(&self) -> R<i64> {
        self.db().query_row("SELECT COUNT(*) FROM devices", [], |r| r.get(0))
    }

    /// For the metrics port: one query under the lock.
    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> R<T>) -> R<T> {
        f(&self.db())
    }
}

/// `new Date(ms).toISOString().slice(0, 10)`.
pub fn day(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_come_and_go() {
        let s = Store::open(":memory:").unwrap();
        let d = Device { platform: "android".into(), token: "t".into(), env: "production".into(), opens: true };
        s.add("h1", &d, 10).unwrap();
        s.add("h2", &d, 20).unwrap();
        assert_eq!(s.get("h1").unwrap(), Some(d));
        s.touch("h1", 30).unwrap();
        assert_eq!(s.prune_idle(25).unwrap(), 1);
        assert_eq!((s.remove_token("t").unwrap(), s.remove("h1").unwrap(), s.count().unwrap()), (1, false, 0));
        s.bump("sent", "ios", "dm", 0).unwrap();
        s.bump("sent", "ios", "dm", 1).unwrap();
        assert_eq!(s.with(|db| db.query_row("SELECT day, n FROM daily_counts", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))).unwrap(), ("1970-01-01".into(), 2));
        assert_eq!((day(951_782_400_000), day(-1)), ("2000-02-29".into(), "1969-12-31".into()));
    }
}
