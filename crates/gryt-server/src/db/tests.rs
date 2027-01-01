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
fn a_missing_table_or_column_is_added_as_ts_adds_it() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    conn.execute_batch("DROP TABLE dm_key_asks; ALTER TABLE bots DROP COLUMN declined_permissions").unwrap();
    open(&dir).unwrap();
    let sql: String = conn.query_row("SELECT sql FROM sqlite_master WHERE name = 'bots'", [], |r| r.get(0)).unwrap();
    assert!(sql.ends_with(", declined_permissions TEXT NOT NULL DEFAULT '[]')"), "{sql}");
    conn.query_row("SELECT count(*) FROM dm_key_asks", [], |r| r.get::<_, i64>(0)).unwrap();
}

#[test]
fn an_older_files_data_is_migrated_as_ts_migrates_it() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    conn.execute_batch(
        "DELETE FROM schema_meta; DROP TABLE message_attachments; DROP TABLE messages_fts;
         DROP TRIGGER messages_fts_insert; DROP TRIGGER messages_fts_delete; DROP TRIGGER messages_fts_update;
         DROP TABLE roles; CREATE TABLE roles (server_user_id TEXT PRIMARY KEY, role TEXT NOT NULL DEFAULT 'member', created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
         INSERT INTO roles VALUES ('u1', 'admin', '', '');
         INSERT INTO server_config (id, created_at, updated_at) VALUES ('config', '', '');
         INSERT INTO users (gryt_user_id, server_user_id, nickname, created_at, last_seen) VALUES ('g1', 'u1', 'Kari', '', '2026-01-01T00:00:00.000Z');
         INSERT INTO messages (conversation_id, message_id, sender_server_id, text, attachments, created_at) VALUES ('c1', 'm1', 'u1', 'skål', '[\"f1\",2]', '');
         INSERT INTO channels (channel_id, name, type, position, created_at, updated_at, view_min_rank) VALUES ('c1', 'c', 'text', 0, '', '', 50);
         UPDATE role_definitions SET permissions = '[\"send_messages\",3]' WHERE role_id = 'guest';
         INSERT INTO conversation_members (conversation_id, server_user_id, created_at, hidden_at) VALUES ('d1', 'u1', '', 'x');",
    )
    .unwrap();
    open(&dir).unwrap();
    let one = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(one("SELECT file_id FROM message_attachments"), "f1");
    assert_eq!(one("SELECT rowid || '' FROM messages_fts WHERE messages_fts MATCH 'skal'"), "1");
    assert_eq!(one("SELECT group_concat(name) FROM pragma_table_info('roles') WHERE pk > 0"), "server_user_id,role");
    assert_eq!(one("SELECT created_at FROM users"), "2026-01-01T00:00:00.000Z");
    assert_eq!(one("SELECT count(*) || '' FROM conversation_members WHERE hidden_at IS NOT NULL"), "0");
    assert_eq!(one("SELECT token_version || '' FROM server_config"), "1");
    assert_eq!(one("SELECT group_concat(role_id) FROM (SELECT role_id FROM channel_permission_rules WHERE scope_id = 'scope_migrated_c1' ORDER BY 1)"), "guest,member");
    assert_eq!(
        one("SELECT permissions FROM role_definitions WHERE role_id = 'guest'"),
        r#"["send_messages","read_messages","view_members","report_messages","use_link_previews","edit_own_messages","delete_own_messages","send_direct_messages","start_calls","create_groups","use_external_emojis"]"#
    );
}

#[test]
fn external_emojis_go_to_whoever_could_already_post() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    conn.execute_batch(
        "UPDATE schema_meta SET value = '11' WHERE key = 'permission_schema_version';
         UPDATE role_definitions SET permissions = '[\"send_messages\"]' WHERE role_id = 'member';
         UPDATE role_definitions SET permissions = '[\"read_messages\"]' WHERE role_id = 'guest';",
    )
    .unwrap();
    open(&dir).unwrap();
    let perms = |role: &str| conn.query_row("SELECT permissions FROM role_definitions WHERE role_id = ?1", [role], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(perms("member"), r#"["send_messages","use_external_emojis"]"#);
    assert_eq!(perms("guest"), r#"["read_messages"]"#);
}

#[test]
fn only_roles_that_manage_channels_start_out_opening_browsers() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    let perms = |role: &str| {
        let held = conn.query_row("SELECT permissions FROM role_definitions WHERE role_id = ?1", [role], |r| r.get::<_, String>(0)).unwrap();
        crate::permissions::parse_permissions(Some(&held)).into_iter().filter(|p| p.contains("browser")).collect::<Vec<_>>()
    };
    let all = ["open_private_browser", "open_public_browser", "join_browser", "use_browser", "navigate_browser", "manage_browser_tabs", "edit_browser_favorites", "clear_browser_data"];
    let held = || ["owner", "admin", "mod", "member", "guest"].map(|r| perms(r));
    let want = [&all[..], &all, &all[2..], &all[2..6], &[]];
    assert_eq!(held(), want, "a new server");
    for p in all {
        conn.execute("UPDATE role_definitions SET permissions = replace(permissions, ?1, '')", [format!("\"{p}\",")]).unwrap();
    }
    conn.execute("UPDATE schema_meta SET value = '12' WHERE key = 'permission_schema_version'", []).unwrap();
    assert!(held().concat().is_empty());
    open(&dir).unwrap();
    assert_eq!(held(), want, "a server from before");
}

#[test]
fn an_unknown_object_or_migration_is_refused() {
    let dir = scratch();
    open(&dir).unwrap();
    let conn = Connection::open(dir.join("gryt.db")).unwrap();
    conn.execute_batch("INSERT INTO schema_meta VALUES ('from_the_future', '1'); DROP TABLE dm_key_asks").unwrap();
    assert_eq!(schema_error(&dir), ["unknown migration from_the_future"]);
    let left: i64 = conn.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'dm_key_asks'", [], |r| r.get(0)).unwrap();
    conn.execute_batch("ANALYZE").unwrap();
    assert_eq!(left, 0, "a refused file is left as it was");
    conn.execute_batch("DELETE FROM schema_meta WHERE key = 'from_the_future'; INSERT INTO schema_meta VALUES ('default_channels_seeded', '1')").unwrap();
    open(&dir).expect("TS stamps this once it has seeded channels");
    conn.execute_batch("UPDATE schema_meta SET value = '15' WHERE key = 'permission_schema_version'").unwrap();
    assert_eq!(schema_error(&dir), [r#"permission_schema_version is "15", not "14""#]);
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

mod members_tests {
    use super::scratch;
    use crate::db::members::*;
    use crate::db::open;
    use serde_json::Value;

    const NOW: i64 = 1_795_651_200_123;

    fn corpus() -> Value {
        serde_json::from_str(include_str!("members_corpus.json")).unwrap()
    }

    #[test]
    fn card_styles_normalise_like_ts() {
        for c in corpus()["card"].as_array().unwrap() {
            let got = crate::card::fields(c["stored"].as_str(), None, None, None)["cardStyle"].clone();
            assert_eq!(got.to_string(), c["out"].to_string(), "{}", c["stored"]);
        }
    }

    #[test]
    fn file_url_keys_match_ts() {
        let d = corpus();
        for c in d["fileUrlKeys"].as_array().unwrap() {
            let p = &c["payload"];
            let payload = crate::auth::tokens::TokenPayload {
                gryt_user_id: p["grytUserId"].as_str().unwrap().into(),
                server_user_id: p["serverUserId"].as_str().unwrap().into(),
                nickname: p["nickname"].as_str().unwrap().into(),
                server_host: p["serverHost"].as_str().unwrap().into(),
                token_version: p["tokenVersion"].as_i64().unwrap(),
                user_token_version: p["userTokenVersion"].as_i64(),
            };
            let got = crate::auth::tokens::file_url_key(&payload, d["secret"].as_str().unwrap(), c["nowMs"].as_i64().unwrap());
            assert_eq!(got, c["out"]);
        }
    }

    #[test]
    fn the_first_claim_owns_the_server() {
        let db = open(&scratch()).unwrap();
        assert_eq!(server_config(&db).unwrap(), None);
        assert_eq!(claim_server_owner(&db, "a", NOW).unwrap().as_deref(), Some("a"));
        assert_eq!(claim_server_owner(&db, "b", NOW).unwrap().as_deref(), Some("a"));
        let c = server_config(&db).unwrap().unwrap();
        assert_eq!((c.join_policy, c.default_role_account.as_str(), c.token_version, c.is_configured), ("invite", "member", 0, false));
        db.execute_batch("UPDATE server_config SET join_policy = 'OPEN', default_role_local = ' Guest '").unwrap();
        let c = server_config(&db).unwrap().unwrap();
        assert_eq!((c.join_policy, c.default_role_local.as_str()), ("open", "guest"));
        db.execute_batch("UPDATE server_config SET join_policy = 'later', default_role_local = 'no spaces'").unwrap();
        let c = server_config(&db).unwrap().unwrap();
        assert_eq!((c.join_policy, c.default_role_local.as_str()), ("invite", "member"));
    }

    #[test]
    fn a_rejoin_keeps_the_stored_nickname_and_reactivates() {
        let db = open(&scratch()).unwrap();
        let u = upsert_user(&db, "key:a", "Kari", Some("inv"), NOW).unwrap();
        assert!(u.server_user_id.starts_with("user_") && u.server_user_id.len() == 41);
        db.execute("UPDATE users SET is_active = 0, avatar_file_id = '', bio = 'hei' WHERE gryt_user_id = 'key:a'", []).unwrap();
        let again = upsert_user(&db, "key:a", "Unknown", None, NOW).unwrap();
        assert_eq!((again.nickname.as_str(), again.is_active, again.bio.as_deref()), ("Kari", true, Some("hei")));
        assert_eq!(user_by_server_id(&db, &u.server_user_id).unwrap().unwrap(), again);
        let invite: Option<String> = db.query_row("SELECT joined_with_invite_code FROM users", [], |r| r.get(0)).unwrap();
        assert_eq!(invite.as_deref(), Some("inv"));
    }

    #[test]
    fn roles_are_replaced_whole_and_added_once() {
        let db = open(&scratch()).unwrap();
        set_member_roles(&db, "u", &["member", "mod", "member", ""], NOW).unwrap();
        add_member_role(&db, "u", "mod", NOW + 1).unwrap();
        add_member_role(&db, "u", "owner", NOW + 1).unwrap();
        db.execute("INSERT INTO roles VALUES ('u', 'Bad Role', ?, ?)", [crate::time::iso(NOW + 2), crate::time::iso(NOW + 2)]).unwrap();
        assert_eq!(member_roles(&db, "u").unwrap(), ["member", "mod", "owner", "member"]);
        set_member_roles(&db, "u", &["owner"], NOW).unwrap();
        assert_eq!(member_roles(&db, "u").unwrap(), ["owner"]);
    }

    #[test]
    fn an_expired_ban_lets_them_back_in() {
        let db = open(&scratch()).unwrap();
        let ban = "INSERT INTO bans (gryt_user_id, banned_by_server_user_id, created_at, expires_at) VALUES (?, 'mod', '', ?)";
        db.execute(ban, rusqlite::params!["forever", None::<String>]).unwrap();
        db.execute(ban, rusqlite::params!["later", crate::time::iso(NOW + 1)]).unwrap();
        db.execute(ban, rusqlite::params!["over", crate::time::iso(NOW)]).unwrap();
        let banned: Vec<bool> = ["forever", "later", "over", "never"].iter().map(|u| is_banned(&db, u, NOW).unwrap()).collect();
        assert_eq!(banned, [true, true, false, false]);
    }

    #[test]
    fn a_session_needs_the_member_and_identity_to_match() {
        let db = open(&scratch()).unwrap();
        let a = upsert_user(&db, "key:a", "A", None, NOW).unwrap();
        upsert_user(&db, "key:b", "B", None, NOW).unwrap();
        assert!(check_session(&db, "key:a", &a.server_user_id, NOW).unwrap().is_ok());
        assert_eq!(check_session(&db, "key:b", &a.server_user_id, NOW).unwrap().unwrap_err().0, "membership_required");
    }

    #[test]
    fn refresh_tokens_last_the_configured_days() {
        let db = open(&scratch()).unwrap();
        let id = create_refresh_token(&db, "key:a", "user_1", 7, NOW).unwrap();
        let t = refresh_token(&db, &id).unwrap().unwrap();
        assert_eq!((t.expires_at.as_str(), t.revoked), ("2026-12-03T00:00:00.123Z", false));
        assert_eq!(refresh_token(&db, "nope").unwrap(), None);
    }
}

#[test]
fn a_thread_root_delete_finds_the_files_its_replies_attached() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    for (id, thread, files) in [("m1", Some("t1"), Some(r#"["a","b"]"#)), ("m2", Some("t1"), None), ("m3", Some("t2"), Some(r#"["c"]"#)), ("m4", None, Some(r#"["d"]"#))] {
        db.execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, attachments, thread_id, created_at) VALUES ('c', ?, 's', 'x', ?, ?, '2026-01-01T00:00:00.000Z')", rusqlite::params![id, files, thread]).unwrap();
    }
    assert_eq!(messages::thread_reply_files(&db, "t1").unwrap(), ["a", "b"]);
}

#[test]
fn a_book_turned_off_keeps_its_pages() {
    let dir = std::env::temp_dir().join(format!("gryt-readme-{}", crate::db::members::random_uuid()));
    let db = crate::db::open(&dir).unwrap();
    crate::readme::set_book(&db, "general", true).unwrap();
    db.execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, created_at) VALUES ('general', 'p1', 'u', 'hi', '2026-01-01')", []).unwrap();
    db.execute("INSERT INTO readme.pages (page_id, channel_id, position, title, changed_at) VALUES ('p1', 'general', 10, 'Rules', '2026-01-01')", []).unwrap();
    assert_eq!(crate::readme::describe(&db, "general").unwrap().unwrap()["pages"][0]["title"], "Rules");
    crate::readme::set_book(&db, "general", false).unwrap();
    assert_eq!(crate::readme::describe(&db, "general").unwrap(), None);
    drop(db);
    let db = crate::db::open(&dir).unwrap();
    crate::readme::set_book(&db, "general", true).unwrap();
    assert_eq!(crate::readme::describe(&db, "general").unwrap().unwrap()["pages"].as_array().unwrap().len(), 1);
    db.execute("DELETE FROM messages WHERE message_id = 'p1'", []).unwrap();
    assert_eq!(crate::readme::describe(&db, "general").unwrap().unwrap()["pages"], serde_json::json!([]), "a page whose message is gone");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn two_messages_sent_at_the_same_moment_across_a_page_boundary_both_get_listed() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    for (id, at) in [("m0", "00"), ("m1", "01"), ("m2", "01"), ("m3", "02")] {
        db.execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, created_at) VALUES ('c', ?1, 's', 'x', ?2)", rusqlite::params![id, format!("2026-01-01T00:00:{at}.000Z")]).unwrap();
    }
    let page = |before: Option<&str>, id: Option<&str>| -> Vec<String> {
        messages::list_messages(&db, "c", 2, before, id, &Default::default()).unwrap().iter().map(|m| m["message_id"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(page(None, None), ["m2", "m3"]);
    assert_eq!(page(Some("2026-01-01T00:00:01.000Z"), Some("m2")), ["m0", "m1"]);
    assert_eq!(page(Some("2026-01-01T00:00:01.000Z"), None), ["m0"], "a date-only cursor from an older client still works");
}

#[test]
fn two_thread_replies_sent_at_the_same_moment_across_a_page_boundary_both_get_listed() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    for (id, at) in [("r0", "00"), ("r1", "01"), ("r2", "01"), ("r3", "02")] {
        db.execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, thread_id, created_at) VALUES ('c', ?1, 's', 'x', 't', ?2)", rusqlite::params![id, format!("2026-01-01T00:00:{at}.000Z")]).unwrap();
    }
    let page = |before: Option<&str>, id: Option<&str>| -> Vec<String> {
        messages::thread_messages(&db, "t", 2, before, id, &Default::default()).unwrap().iter().map(|m| m["message_id"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(page(None, None), ["r2", "r3"]);
    assert_eq!(page(Some("2026-01-01T00:00:01.000Z"), Some("r2")), ["r0", "r1"]);
    assert_eq!(page(Some("2026-01-01T00:00:01.000Z"), None), ["r0"], "a date-only cursor from an older client still works");
}
