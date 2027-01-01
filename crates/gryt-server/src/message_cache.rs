use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::Connection;
use serde_json::Value;

use crate::db::messages::{self as msgs, Message};
use crate::http::State;

const MAX_PER_CONVERSATION: usize = 100;

struct Entry {
    items: Vec<Message>,
    at: i64,
    whole: bool,
}

#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<String, Entry>,
}

pub(crate) fn start(state: &Arc<State>) {
    let weak = Arc::downgrade(state);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            let Some(state) = weak.upgrade() else { return };
            sweep(&state, crate::time::now_ms());
        }
    });
}

pub(crate) fn sweep(state: &State, now: i64) {
    let Some(ttl) = state.cfg.message_cache_ttl_ms else { return };
    state.messages.lock().unwrap().entries.retain(|_, e| now - e.at <= ttl.saturating_mul(2));
}

pub(crate) fn first_page(state: &State, db: &Connection, conversation_id: &str, limit: i64, now: i64) -> rusqlite::Result<Vec<Message>> {
    let Some(ttl) = state.cfg.message_cache_ttl_ms else { return msgs::list_messages(db, conversation_id, limit, None, None, &Default::default()) };
    let want = limit.max(0) as usize;
    if let Some(e) = state.messages.lock().unwrap().entries.get(conversation_id)
        && now - e.at < ttl
        && (e.whole || e.items.len() >= want)
    {
        return Ok(e.items[e.items.len().saturating_sub(want)..].to_vec());
    }
    let items = msgs::list_messages(db, conversation_id, limit, None, None, &Default::default())?;
    let whole = items.len() < want;
    state.messages.lock().unwrap().entries.insert(conversation_id.into(), Entry { items: items.clone(), at: now, whole });
    Ok(items)
}

fn order(m: &Message) -> (&str, &str) {
    (m["created_at"].as_str().unwrap_or(""), m["message_id"].as_str().unwrap_or(""))
}

pub(crate) fn appended(state: &State, db: &Connection, conversation_id: &str, message_id: &str) {
    refresh(state, db, conversation_id, message_id, true);
}

pub(crate) fn changed(state: &State, db: &Connection, conversation_id: &str, message_id: &str) {
    refresh(state, db, conversation_id, message_id, false);
}

fn refresh(state: &State, db: &Connection, conversation_id: &str, message_id: &str, append: bool) {
    let mut cache = state.messages.lock().unwrap();
    let Some(Entry { items, whole, .. }) = cache.entries.get_mut(conversation_id) else { return };
    let fresh = match msgs::message_by_id(db, conversation_id, message_id) {
        Ok(m) => m.filter(|m| m["thread_id"].is_null()),
        Err(_) => {
            cache.entries.remove(conversation_id);
            return;
        }
    };
    let held = items.iter().position(|m| m["message_id"] == Value::from(message_id));
    match (fresh, held) {
        (Some(m), Some(i)) => items[i] = m,
        (None, Some(i)) => {
            items.remove(i);
        }
        (Some(m), None) if append && items.last().is_none_or(|last| order(last) < order(&m)) => {
            items.push(m);
            let over = items.len().saturating_sub(MAX_PER_CONVERSATION);
            items.drain(..over);
            *whole &= over == 0;
        }
        // Belongs inside the held page but is not in it, so splicing it in could misorder: re-read.
        (Some(m), None) if *whole || items.first().is_none_or(|first| order(first) < order(&m)) => {
            cache.entries.remove(conversation_id);
        }
        _ => {}
    }
}

pub(crate) fn removed(state: &State, conversation_id: &str, message_id: &str) {
    if let Some(e) = state.messages.lock().unwrap().entries.get_mut(conversation_id) {
        e.items.retain(|m| m["message_id"] != Value::from(message_id));
    }
}

pub(crate) fn forget(state: &State, conversation_id: &str) {
    state.messages.lock().unwrap().entries.remove(conversation_id);
}

pub(crate) fn reset(state: &State) {
    state.messages.lock().unwrap().entries.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTL: i64 = 30_000;

    fn state(ttl: Option<&str>) -> State {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("gryt-server-msgcache-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let env = ttl.map(|t| ("MESSAGE_CACHE_TTL_MS".to_string(), t.to_string())).into_iter().collect();
        State::new(crate::Config::from_map(&env), Some(db))
    }

    fn put(s: &State, id: &str, at: &str, thread: Option<&str>) {
        s.db.as_ref().unwrap().lock().unwrap().execute(
            "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, thread_id, created_at) VALUES ('c', ?1, 'u', ?1, ?2, ?3)",
            rusqlite::params![id, thread, at],
        ).unwrap();
    }

    fn page(s: &State, limit: i64, now: i64) -> Vec<String> {
        let db = s.db.as_ref().unwrap().lock().unwrap();
        first_page(s, &db, "c", limit, now).unwrap().iter().map(|m| format!("{}={}", m["message_id"].as_str().unwrap(), m["text"].as_str().unwrap_or(""))).collect()
    }

    fn with_db(s: &State, f: impl FnOnce(&Connection)) {
        f(&s.db.as_ref().unwrap().lock().unwrap());
    }

    fn with_db_value(s: &State, f: impl FnOnce(&Connection) -> Value) -> Value {
        f(&s.db.as_ref().unwrap().lock().unwrap())
    }

    #[test]
    fn the_first_page_is_kept_for_the_ttl_and_sliced_to_the_limit() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a", "b=b"]);
        put(&s, "c", "2026-01-01T00:00:03.000Z", None);
        assert_eq!(page(&s, 50, TTL - 1), ["a=a", "b=b"]);
        assert_eq!(page(&s, 1, TTL - 1), ["b=b"]);
        assert_eq!(page(&s, 50, TTL), ["a=a", "b=b", "c=c"]);
    }

    #[test]
    fn a_ttl_that_is_not_a_number_turns_the_cache_off() {
        let s = state(Some("soon"));
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a"]);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a", "b=b"]);
        assert_eq!(state(Some("5000ms")).cfg.message_cache_ttl_ms, Some(5000));
        assert_eq!(state(Some("")).cfg.message_cache_ttl_ms, Some(TTL));
    }

    #[test]
    fn a_new_message_is_appended_and_a_thread_reply_is_not() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a"]);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        put(&s, "r", "2026-01-01T00:00:03.000Z", Some("t1"));
        with_db(&s, |db| {
            appended(&s, db, "c", "b");
            appended(&s, db, "c", "r");
        });
        assert_eq!(page(&s, 50, 1), ["a=a", "b=b"]);
    }

    #[test]
    fn an_append_to_a_conversation_nobody_read_makes_no_entry() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        with_db(&s, |db| appended(&s, db, "c", "a"));
        assert!(s.messages.lock().unwrap().entries.is_empty());
    }

    #[test]
    fn a_message_older_than_the_newest_held_drops_the_entry() {
        let s = state(None);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        assert_eq!(page(&s, 50, 0), ["b=b"]);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        with_db(&s, |db| appended(&s, db, "c", "a"));
        assert_eq!(page(&s, 50, 1), ["a=a", "b=b"]);
    }

    #[test]
    fn an_edit_replaces_the_held_copy_and_skips_a_message_not_held() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        assert_eq!(page(&s, 1, 0), ["b=b"]);
        with_db(&s, |db| {
            db.execute_batch("UPDATE messages SET text = 'B' WHERE message_id = 'b'; UPDATE messages SET text = 'A' WHERE message_id = 'a'").unwrap();
            changed(&s, db, "c", "b");
            changed(&s, db, "c", "a");
        });
        assert_eq!(page(&s, 1, 1), ["b=B"]);
        assert_eq!(s.messages.lock().unwrap().entries["c"].items.len(), 1);
    }

    #[test]
    fn a_change_to_a_message_missing_from_a_whole_page_reads_again() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a"]);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        with_db(&s, |db| changed(&s, db, "c", "b"));
        assert_eq!(page(&s, 50, 1), ["a=a", "b=b"]);
    }

    #[test]
    fn a_bigger_limit_than_the_entry_holds_reads_again() {
        let s = state(None);
        for (id, at) in [("a", "01"), ("b", "02"), ("c", "03")] {
            put(&s, id, &format!("2026-01-01T00:00:{at}.000Z"), None);
        }
        assert_eq!(page(&s, 2, 0), ["b=b", "c=c"]);
        assert_eq!(page(&s, 3, 1), ["a=a", "b=b", "c=c"]);
    }

    #[test]
    fn a_page_left_short_by_deletes_reads_again() {
        let s = state(None);
        for (id, at) in [("a", "01"), ("b", "02"), ("c", "03")] {
            put(&s, id, &format!("2026-01-01T00:00:{at}.000Z"), None);
        }
        assert_eq!(page(&s, 2, 0), ["b=b", "c=c"]);
        with_db(&s, |db| db.execute("DELETE FROM messages WHERE message_id = 'c'", []).map(drop).unwrap());
        removed(&s, "c", "c");
        assert_eq!(page(&s, 2, 1), ["a=a", "b=b"]);
    }

    #[test]
    fn an_append_does_not_stretch_the_ttl() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a"]);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        with_db(&s, |db| {
            appended(&s, db, "c", "b");
            db.execute("UPDATE messages SET text = 'A' WHERE message_id = 'a'", []).unwrap();
        });
        assert_eq!(page(&s, 50, TTL - 1), ["a=a", "b=b"]);
        assert_eq!(page(&s, 50, TTL), ["a=A", "b=b"]);
    }

    #[test]
    fn a_page_handed_out_is_a_copy_so_one_viewer_cannot_shape_the_next() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        with_db(&s, |db| {
            let mut mine = first_page(&s, db, "c", 50, 0).unwrap();
            mine[0].insert("text".into(), "seen by one viewer".into());
            mine.clear();
        });
        assert_eq!(page(&s, 50, 1), ["a=a"]);
    }

    #[test]
    fn the_shared_write_paths_keep_the_page_in_step() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        with_db(&s, |db| db.execute("UPDATE messages SET text = '', attachments = '[\"gone\"]' WHERE message_id = 'b'", []).map(drop).unwrap());
        assert_eq!(page(&s, 50, 0).len(), 2);

        with_db(&s, |db| {
            let stale = first_page(&s, db, "c", 50, 1).unwrap();
            crate::chat::enrich_attachments(&s, db, stale).unwrap();
        });
        assert_eq!(page(&s, 50, 2), ["a=a"], "empty message pruned");

        let sent = with_db_value(&s, |db| crate::system_messages::insert(&s, db, "c", "hello").unwrap());
        let held = page(&s, 50, 3);
        assert_eq!(held.last().unwrap(), &format!("{}=hello", sent["message_id"].as_str().unwrap()), "system message");

        with_db(&s, |db| {
            let a = msgs::message_by_id(db, "c", "a").unwrap().unwrap();
            assert!(crate::edits::delete_everywhere(&s, db, "c", "a", &a, false).unwrap());
        });
        assert_eq!(page(&s, 50, 4).len(), 1, "delete");

        with_db(&s, |db| {
            db.execute("INSERT INTO conversations (conversation_id, created_at) VALUES ('c', '')", []).unwrap();
            crate::dm::purge_orphaned(&s, db).unwrap();
        });
        assert_eq!(page(&s, 50, 5), Vec::<String>::new(), "orphaned conversation purge");
    }

    #[test]
    fn a_change_that_finds_the_row_gone_drops_it() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a"]);
        with_db(&s, |db| {
            db.execute_batch("DELETE FROM messages").unwrap();
            changed(&s, db, "c", "a");
        });
        assert_eq!(page(&s, 50, 1), Vec::<String>::new());
    }

    #[test]
    fn a_delete_takes_it_off_the_page() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a", "b=b"]);
        removed(&s, "c", "a");
        assert_eq!(page(&s, 50, 1), ["b=b"]);
    }

    #[test]
    fn forget_and_reset_empty_the_entry() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        assert_eq!(page(&s, 50, 0), ["a=a"]);
        put(&s, "b", "2026-01-01T00:00:02.000Z", None);
        forget(&s, "c");
        assert_eq!(page(&s, 50, 1), ["a=a", "b=b"]);
        put(&s, "d", "2026-01-01T00:00:03.000Z", None);
        reset(&s);
        assert_eq!(page(&s, 50, 2), ["a=a", "b=b", "d=d"]);
    }

    #[test]
    fn a_page_holds_at_most_a_hundred() {
        let s = state(None);
        for i in 0..100 {
            put(&s, &format!("m{i:03}"), &format!("2026-01-01T00:00:00.{i:03}Z"), None);
        }
        assert_eq!(page(&s, 100, 0).len(), 100);
        put(&s, "m100", "2026-01-01T00:00:01.000Z", None);
        with_db(&s, |db| appended(&s, db, "c", "m100"));
        let held = page(&s, 100, 1);
        assert_eq!((held.len(), held[0].as_str(), held[99].as_str()), (100, "m001=m001", "m100=m100"));
    }

    #[test]
    fn the_sweep_drops_entries_past_twice_the_ttl() {
        let s = state(None);
        put(&s, "a", "2026-01-01T00:00:01.000Z", None);
        page(&s, 50, 0);
        sweep(&s, 2 * TTL);
        assert_eq!(s.messages.lock().unwrap().entries.len(), 1);
        sweep(&s, 2 * TTL + 1);
        assert!(s.messages.lock().unwrap().entries.is_empty());
    }

    #[test]
    fn every_write_to_messages_tells_the_cache_within_a_few_lines() {
        let write = regex::Regex::new(r#"(?i)((UPDATE|DELETE FROM|INSERT INTO|INSERT OR \w+ INTO)\s+messages\b|for table in \[[^\]]*"messages")"#).unwrap();
        let callers_invalidate = ["cli/channel_messages.rs", "db/messages.rs", "db/channels.rs", "db/tests.rs", "discord_import/store.rs", "identity_carry.rs", "message_cache.rs"];
        let thread_replies_only = "DELETE FROM messages WHERE thread_id = ?";
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut dirs = vec![root.clone()];
        let mut missing = Vec::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                if !name.ends_with(".rs") || callers_invalidate.contains(&name.as_str()) {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                for (i, line) in lines.iter().enumerate() {
                    if write.is_match(line) && !line.contains(thread_replies_only) && !lines[i.saturating_sub(4)..(i + 12).min(lines.len())].iter().any(|l| l.contains("message_cache::")) {
                        missing.push(format!("{name}:{}", i + 1));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "these write to messages without telling the cache: {missing:?}");
    }
}
