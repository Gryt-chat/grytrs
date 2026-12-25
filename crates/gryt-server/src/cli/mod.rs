mod archive;
mod channel_messages;
mod consola;
mod set_icon;

use std::path::PathBuf;

use rusqlite::{Connection, params};
use serde_json::json;

use crate::db::members::{self, SERVER_CONFIG_ID};
use consola::Val;

pub fn run(args: &[String]) -> Option<i32> {
    let rest = args.get(1..).unwrap_or_default();
    Some(match args.first()?.as_str() {
        "set-owner" => set_owner(rest),
        "reset-dm-key" => reset_dm_key(rest),
        "rotate-identity" => rotate_identity(rest),
        "archive" => archive::main(rest),
        "set-icon" => set_icon::main(rest),
        "media-jobs" => media_jobs(),
        "channel-messages" => channel_messages::main(rest),
        _ => return None,
    })
}

fn data_dir() -> PathBuf {
    std::env::var("DATA_DIR").ok().filter(|d| !d.is_empty()).unwrap_or("./data".into()).into()
}

fn open() -> Result<Connection, String> {
    crate::db::open(&data_dir()).map_err(|e| e.to_string())
}

const SET_OWNER_USAGE: &str = "Usage:
  node dist/admin/setOwner.js --grytUserId <user_sub>

Example:
  node dist/admin/setOwner.js --grytUserId 00000000-0000-0000-0000-000000000000";

fn set_owner(args: &[String]) -> i32 {
    let mut parsed = Err("--grytUserId is required");
    for (i, a) in args.iter().enumerate() {
        if a == "--help" || a == "-h" {
            parsed = Err("");
            break;
        }
        if a == "--grytUserId" {
            parsed = args.get(i + 1).map(|v| crate::js::trim(v)).filter(|v| !v.is_empty()).ok_or("--grytUserId is required");
            break;
        }
    }
    let next = match parsed {
        Ok(next) => next,
        Err(e) => {
            if !e.is_empty() {
                consola::error(e);
            }
            println!("{SET_OWNER_USAGE}");
            return if e.is_empty() { 0 } else { 2 };
        }
    };
    let done = (|| -> Result<_, String> {
        let db = open()?;
        let now = crate::time::now_ms();
        let prev = members::server_config(&db).map_err(|e| e.to_string())?.and_then(|c| c.owner_gryt_user_id);
        set_owner_rows(&db, next, now).map_err(|e| e.to_string()).map(|(d, s)| (db, prev, d, s))
    })();
    let (db, prev, demoted, ensured) = match done {
        Ok(d) => d,
        Err(e) => {
            consola::error(&format!("Failed to set owner {e}"));
            return 1;
        }
    };
    let meta = json!({ "from": prev, "to": next, "demotedOwners": demoted, "ensuredOwnerRole": ensured.is_some() });
    crate::moderation::audit(&db, None, "owner_set", Some(next), Some(meta));
    let fields = [
        ("from", Val::from(prev)),
        ("to", Val::Str(next.into())),
        ("demotedOwners", Val::Num(demoted)),
        ("ensuredOwnerRole", Val::Bool(ensured.is_some())),
        ("ensuredServerUserId", ensured.map_or(Val::Undefined, Val::Str)),
    ];
    consola::success(&format!("Owner updated {}", consola::object(&fields)));
    0
}

fn set_owner_rows(db: &Connection, next: &str, now: i64) -> rusqlite::Result<(i64, Option<String>)> {
    members::create_server_config_if_not_exists(db, now)?;
    db.execute("UPDATE server_config SET owner_gryt_user_id = ?, updated_at = ? WHERE id = ?", params![next, crate::time::iso(now), SERVER_CONFIG_ID])?;
    let mut demoted = 0;
    for (sid, role) in members::all_member_roles(db)? {
        if role == "owner" {
            members::set_member_roles(db, &sid, &["member"], crate::time::now_ms())?;
            demoted += 1;
        }
    }
    let Some(u) = members::user_by_gryt_id(db, next)? else { return Ok((demoted, None)) };
    members::set_member_roles(db, &u.server_user_id, &["owner"], crate::time::now_ms())?;
    Ok((demoted, Some(u.server_user_id)))
}

const RESET_DM_KEY_USAGE: &str = "Wipe one member's DM key here, for when no device of theirs holds it any more.
Their next device to connect publishes its key, and their contacts see it change.

Usage:
  node admin-resetDmKey.js --grytUserId <user_sub> --yes
  node admin-resetDmKey.js --serverUserId <id> --yes";

fn reset_dm_key(args: &[String]) -> i32 {
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag)?;
        let v = args.get(at + 1).filter(|v| !v.starts_with("--"))?;
        Some(crate::js::trim(v)).filter(|v| !v.is_empty())
    };
    let (gryt, server) = (value("--grytUserId"), value("--serverUserId"));
    let help = args.iter().any(|a| a == "--help" || a == "-h");
    if help || (gryt.is_none() && server.is_none()) {
        println!("{RESET_DM_KEY_USAGE}");
        return if help { 0 } else { 2 };
    }
    let found = open().and_then(|db| {
        let u = match gryt {
            Some(g) => members::user_by_gryt_id(&db, g),
            None => members::user_by_server_id(&db, server.unwrap_or("")),
        };
        u.map(|u| (db, u)).map_err(|e| e.to_string())
    });
    let (db, user) = match found {
        Ok((db, Some(u))) => (db, u),
        Ok((_, None)) => {
            consola::error("No member with that id on this server.");
            return 1;
        }
        Err(e) => {
            consola::error(&format!("Failed to reset the DM key {e}"));
            return 1;
        }
    };
    if !args.iter().any(|a| a == "--yes") {
        consola::info(&format!("Would wipe the DM key of {} ({}). Run again with --yes.", user.nickname, user.server_user_id));
        return 1;
    }
    if let Err(e) = wipe_dm_key(&db, &user.server_user_id) {
        consola::error(&format!("Failed to reset the DM key {e}"));
        return 1;
    }
    crate::moderation::audit(&db, None, "dm_key_reset", Some(&user.server_user_id), None);
    consola::success(&format!("Wiped the DM key of {}. Their next device to connect publishes a new one.", user.nickname));
    0
}

fn wipe_dm_key(db: &Connection, server_user_id: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE users SET dm_key_binding = NULL WHERE server_user_id = ?", [server_user_id])?;
    db.execute("UPDATE users SET person_key_binding = NULL WHERE server_user_id = ?", [server_user_id])?;
    Ok(())
}

const ROTATE_USAGE: &str = "Replace this server's identity key, leaving a signed statement that lets
clients pinned to the old key follow the change instead of blocking.

Usage:
  node dist/admin/rotateIdentity.js --yes

Rotation is deliberate and one-shot, so it is a command rather than an
environment variable — a flag left set would rotate on every restart and
burn through the succession chain.

Restart the server afterwards so it serves the new key.

Do NOT use this to recover from a suspected key compromise. The statement
is signed by the key being retired, so whoever holds it can sign one too.
In that case rotate, then have clients re-verify the new fingerprint by
hand.";

fn rotate_identity(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{ROTATE_USAGE}");
        return 0;
    }
    if !args.iter().any(|a| a == "--yes") {
        println!("{ROTATE_USAGE}");
        consola::error("Refusing to rotate without --yes.");
        return 1;
    }
    match crate::auth::server_key::rotate(&data_dir(), crate::time::now_ms() / 1000) {
        Ok((from, to)) => {
            consola::success("Server identity rotated.");
            consola::info(&format!("  was: {from}"));
            consola::info(&format!("  now: {to}"));
            consola::info("Restart the server so it serves the new key.");
            consola::info("Clients pinned to the old key will follow the change automatically for the next 180 days.");
            0
        }
        Err(e) => {
            consola::error(&format!("Rotation failed: {e}"));
            1
        }
    }
}

fn open_to_read() -> rusqlite::Result<Connection> {
    Connection::open_with_flags(data_dir().join("gryt.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn media_jobs() -> i32 {
    match open_to_read().and_then(|db| recent_media_jobs(&db)) {
        Ok(rows) => {
            println!("{}", serde_json::Value::Array(rows));
            0
        }
        Err(e) => {
            consola::error(&format!("Could not read the media jobs {e}"));
            1
        }
    }
}

fn recent_media_jobs(db: &Connection) -> rusqlite::Result<Vec<serde_json::Value>> {
    let mut s = db.prepare(
        "SELECT j.status, j.error_message, j.raw_content_type, j.raw_bytes, j.created_at, f.original_name
           FROM image_jobs j LEFT JOIN files f ON f.file_id = j.file_id ORDER BY j.created_at DESC LIMIT 20",
    )?;
    s.query_map([], |r| {
        Ok(json!({
            "status": r.get::<_, String>(0)?,
            "error_message": r.get::<_, Option<String>>(1)?,
            "raw_content_type": r.get::<_, String>(2)?,
            "raw_bytes": r.get::<_, i64>(3)?,
            "created_at": r.get::<_, String>(4)?,
            "original_name": r.get::<_, Option<String>>(5)?,
        }))
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn db() -> Connection {
        let dir = std::env::temp_dir().join(format!("gryt-cli-{}", members::random_uuid()));
        let db = crate::db::open(&dir).unwrap();
        db.execute_batch(
            "INSERT INTO users (gryt_user_id, server_user_id, nickname, created_at, last_seen, dm_key_binding, person_key_binding, dm_key_reset_binding)
               VALUES ('g-a', 'user_a', 'A', 'x', 'x', 'dm', 'pk', 'reset'), ('g-b', 'user_b', 'B', 'x', 'x', 'dm2', 'pk2', NULL);
             INSERT INTO roles VALUES ('user_a', 'owner', '1', '1'), ('user_a', 'admin', '2', '2'), ('user_b', 'mod', '3', '3');",
        )
        .unwrap();
        db
    }

    fn roles(db: &Connection) -> Vec<(String, String)> {
        let mut s = db.prepare("SELECT server_user_id, role FROM roles ORDER BY server_user_id, role").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    }

    #[test]
    fn owner_moves_and_old_owner_keeps_only_member() {
        let db = db();
        assert_eq!(set_owner_rows(&db, "g-b", 0).unwrap(), (1, Some("user_b".into())));
        assert_eq!(roles(&db), [("user_a".into(), "member".into()), ("user_b".into(), "owner".into())]);
        assert_eq!(members::server_config(&db).unwrap().unwrap().owner_gryt_user_id.as_deref(), Some("g-b"));
        assert_eq!(set_owner_rows(&db, "g-nobody", 0).unwrap(), (1, None));
    }

    #[test]
    fn dm_key_reset_leaves_the_rest_of_the_row() {
        let db = db();
        wipe_dm_key(&db, "user_a").unwrap();
        let row = |sid: &str| -> (Option<String>, Option<String>, Option<String>) {
            db.query_row("SELECT dm_key_binding, person_key_binding, dm_key_reset_binding FROM users WHERE server_user_id = ?", [sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
        };
        assert_eq!(row("user_a"), (None, None, Some("reset".into())));
        assert_eq!(row("user_b"), (Some("dm2".into()), Some("pk2".into()), None));
    }

    #[test]
    fn media_jobs_list_the_newest_first_with_the_file_name() {
        let db = db();
        db.execute_batch(
            "INSERT INTO files (file_id, s3_key, original_name, created_at) VALUES ('f1', 'k1', 'cat.png', 'x');
             INSERT INTO image_jobs (job_id, file_id, status, raw_s3_key, raw_content_type, raw_bytes, error_message, created_at, updated_at)
               VALUES ('j1', 'f1', 'done', 'r1', 'image/png', 10, NULL, '2026-01-01', 'x'),
                      ('j2', 'gone', 'failed', 'r2', 'image/gif', 20, 'bad', '2026-01-02', 'x');",
        )
        .unwrap();
        let rows = recent_media_jobs(&db).unwrap();
        assert_eq!(rows[0], json!({"status": "failed", "error_message": "bad", "raw_content_type": "image/gif", "raw_bytes": 20, "created_at": "2026-01-02", "original_name": null}));
        assert_eq!(rows[1]["original_name"], "cat.png");
    }
}
