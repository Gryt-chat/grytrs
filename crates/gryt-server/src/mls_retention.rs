//! `jobs/mlsRetention.ts`: the MLS log, Welcomes and used KeyPackages past `MLS_RETENTION_DAYS`,
//! and devices quiet that long, swept once at boot and then hourly.

use std::sync::{Arc, Weak};
use std::time::Duration;

use rusqlite::Connection;

use crate::http::State;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Default, PartialEq)]
struct Swept {
    log: usize,
    welcomes: usize,
    key_packages: usize,
    expired: usize,
    groups: usize,
    file_ids: Vec<String>,
}

/// `sweepMls`, in one transaction.
fn sweep(db: &Connection, cutoff_ms: i64, now_ms: i64) -> rusqlite::Result<Swept> {
    let tx = db.unchecked_transaction()?;
    let before = crate::time::iso(cutoff_ms);
    let file_ids = tx
        .prepare(
            "SELECT DISTINCT a.file_id FROM mls_attachments a
               JOIN mls_log l ON l.group_id = a.group_id AND l.seq = a.seq
               LEFT JOIN mls_groups g ON g.group_id = l.group_id
               LEFT JOIN conversations c ON c.conversation_id = g.conversation_id
              WHERE l.created_at < ? OR c.conversation_id IS NULL",
        )?
        .query_map([&before], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    // Expired ones lose their bytes like a replaced last-resort one, so a Welcome still routes.
    let expired = tx.execute(
        "UPDATE mls_key_packages SET data = NULL, claimed_at = ? WHERE claimed_at IS NULL AND not_after < ?",
        rusqlite::params![crate::time::iso(now_ms), now_ms.div_euclid(1000) + 60 * 60],
    )?;
    let orphans = tx
        .prepare("SELECT conversation_id FROM mls_groups g WHERE NOT EXISTS (SELECT 1 FROM conversations c WHERE c.conversation_id = g.conversation_id)")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    for c in &orphans {
        crate::dm::drop_mls_group(&tx, c)?;
    }
    let log = tx.execute("DELETE FROM mls_log WHERE created_at < ?", [&before])?;
    let welcomes = tx.execute("DELETE FROM mls_welcomes WHERE created_at < ?", [&before])?;
    let key_packages = tx.execute("DELETE FROM mls_key_packages WHERE claimed_at IS NOT NULL AND claimed_at < ?", [&before])?;
    tx.commit()?;
    Ok(Swept { log, welcomes, key_packages, expired, groups: orphans.len(), file_ids })
}

/// `expireMlsDevices`: unlike a removed device, the id may register again when it comes back.
fn expire_devices(db: &Connection, cutoff_ms: i64) -> rusqlite::Result<Vec<String>> {
    let tx = db.unchecked_transaction()?;
    let quiet = tx
        .prepare("SELECT server_user_id, device_id FROM mls_devices WHERE last_seen_at < ?")?
        .query_map([crate::time::iso(cutoff_ms)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (sid, device) in &quiet {
        for table in ["mls_devices", "mls_key_packages", "mls_welcomes"] {
            tx.execute(&format!("DELETE FROM {table} WHERE server_user_id = ? AND device_id = ?"), [sid, device])?;
        }
    }
    tx.commit()?;
    let mut people: Vec<String> = Vec::new();
    for (sid, _) in quiet {
        if !people.contains(&sid) {
            people.push(sid);
        }
    }
    Ok(people)
}

fn run(state: &State, now_ms: i64) -> rusqlite::Result<()> {
    let Some(db) = &state.db else { return Ok(()) };
    let db = db.lock().unwrap();
    let cutoff = now_ms - state.cfg.mls_retention_days * DAY_MS;
    let swept = sweep(&db, cutoff, now_ms)?;
    // Past the cutoff its log is gone, so it couldn't follow its DMs anyway. Members take it out.
    let quiet = expire_devices(&db, cutoff)?;
    if !quiet.is_empty() {
        eprintln!("[mls-retention] expired quiet devices {}", quiet.len());
        for sid in &quiet {
            if let Err(e) = crate::mls::announce_devices(state, &db, sid) {
                eprintln!("[mls-retention] announcing expired devices failed {e}");
            }
        }
    }
    let Swept { log, welcomes, key_packages, expired, groups, file_ids } = &swept;
    if log + welcomes + key_packages + expired + groups > 0 {
        eprintln!("[mls-retention] swept log={log} welcomes={welcomes} keyPackages={key_packages} expired={expired} groups={groups} files={}", file_ids.len());
    }
    // As a deleted message's files go: now if nothing else holds them, else the media sweep's.
    if !file_ids.is_empty()
        && let Err(e) = crate::media::delete_unreferenced(&db, &state.cfg.data_dir, file_ids)
    {
        eprintln!("[mls-retention] file cleanup failed {e}");
    }
    Ok(())
}

/// `startMlsRetention`: once now, then every hour.
pub(crate) fn start(state: &Arc<State>) {
    let weak: Weak<State> = Arc::downgrade(state);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            let Some(s) = weak.upgrade() else { return };
            if let Err(e) = run(&s, crate::time::now_ms()) {
                eprintln!("[mls-retention] sweep failed {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn sweeps_past_the_cutoff_only() {
        let dir = std::env::temp_dir().join(format!("gryt-mls-ret-{}", crate::db::members::random_uuid()));
        let db = crate::db::open(&dir).unwrap();
        let (now, day) = (1_800_000_000_000_i64, super::DAY_MS);
        let old = crate::time::iso(now - 31 * day);
        let fresh = crate::time::iso(now - day);
        db.execute_batch(&format!(
            "INSERT INTO conversations (conversation_id, kind, created_at) VALUES ('c1', 'dm', '{fresh}');
             INSERT INTO mls_groups (group_id, conversation_id, epoch, head_seq, created_by_server_user_id, created_at) VALUES ('g1', 'c1', 0, 0, 'u1', '{fresh}'), ('g2', 'gone', 0, 0, 'u1', '{fresh}');
             INSERT INTO mls_devices (server_user_id, device_id, created_at, last_seen_at) VALUES ('u1', 'd1', '{old}', '{old}'), ('u1', 'd2', '{old}', '{fresh}');"
        ))
        .unwrap();
        let swept = super::sweep(&db, now - 30 * day, now).unwrap();
        assert_eq!((swept.groups, swept.log), (1, 0));
        assert_eq!(super::expire_devices(&db, now - 30 * day).unwrap(), vec!["u1".to_string()]);
        let left: i64 = db.query_row("SELECT COUNT(*) FROM mls_devices", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
