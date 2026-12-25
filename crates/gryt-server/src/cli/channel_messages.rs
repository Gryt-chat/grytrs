use rusqlite::Connection;
use serde_json::json;

use super::consola;

pub fn main(args: &[String]) -> i32 {
    let after = args.first().map_or("", String::as_str);
    match super::open_to_read().and_then(|db| messages_after(&db, after)) {
        Ok(page) => {
            println!("{page}");
            0
        }
        Err(e) => {
            consola::error(&format!("Could not read the messages {e}"));
            1
        }
    }
}

const PAGE_MESSAGES: usize = 500;
const PAGE_BYTES: usize = 150_000;

// The inner join on channels is what keeps DMs out. `after` is "<created_at> <message_id>", as `next` gives it.
fn messages_after(db: &Connection, after: &str) -> rusqlite::Result<serde_json::Value> {
    let (at, id) = after.split_once(' ').unwrap_or_default();
    let mut s = db.prepare(
        "SELECT m.created_at, m.message_id, c.name, m.thread_id, m.sender_server_id, COALESCE(m.sender_display_name, u.nickname), m.text,
                (SELECT json_group_array(json_object('name', f.original_name, 'mime', f.mime))
                   FROM json_each(CASE WHEN json_valid(m.attachments) THEN m.attachments ELSE '[]' END) x JOIN files f ON f.file_id = x.value)
           FROM messages m JOIN channels c ON c.channel_id = m.conversation_id LEFT JOIN users u ON u.server_user_id = m.sender_server_id
          WHERE (m.created_at, m.message_id) > (?1, ?2) ORDER BY m.created_at, m.message_id LIMIT ?3",
    )?;
    let mut rows = s.query(rusqlite::params![at, id, PAGE_MESSAGES as i64 + 1])?;
    let (mut out, mut size, mut next, mut more) = (Vec::new(), 0, after.to_string(), false);
    while let Some(r) = rows.next()? {
        let (at, id): (String, String) = (r.get(0)?, r.get(1)?);
        let files: String = r.get(7)?;
        let m = json!({
            "at": at, "id": id, "channel": r.get::<_, String>(2)?, "thread": r.get::<_, Option<String>>(3)?,
            "sender_id": r.get::<_, String>(4)?, "sender": r.get::<_, Option<String>>(5)?, "text": r.get::<_, Option<String>>(6)?,
            "files": serde_json::from_str::<serde_json::Value>(&files).unwrap_or_default(),
        });
        size += m.to_string().len();
        if out.len() == PAGE_MESSAGES || (!out.is_empty() && size > PAGE_BYTES) {
            more = true;
            break;
        }
        next = format!("{at} {id}");
        out.push(m);
    }
    Ok(json!({ "messages": out, "next": next, "more": more }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_messages_come_in_pages_without_dms() {
        let db = crate::cli::tests::db();
        db.execute_batch(
            "INSERT INTO channels (channel_id, name, created_at, updated_at) VALUES ('c1', 'general', 'x', 'x');
             INSERT INTO files (file_id, s3_key, original_name, mime, created_at) VALUES ('f1', 'k1', 'cat.png', 'image/png', 'x');
             INSERT INTO messages (conversation_id, message_id, sender_server_id, text, attachments, created_at)
               VALUES ('c1', 'b', 'user_a', 'second', '[\"f1\"]', '2026-01-01'), ('c1', 'a', 'user_b', 'first', NULL, '2026-01-01'),
                      ('dm_1', 'c', 'user_a', 'private', NULL, '2026-01-02');",
        )
        .unwrap();
        let page = messages_after(&db, "").unwrap();
        let texts = |p: &serde_json::Value| p["messages"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(texts(&page), ["first", "second"]);
        assert_eq!(page["messages"][1]["files"], json!([{ "name": "cat.png", "mime": "image/png" }]));
        assert_eq!((page["messages"][1]["sender"].as_str(), page["next"].as_str(), page["more"].as_bool()), (Some("A"), Some("2026-01-01 b"), Some(false)));
        assert_eq!(texts(&messages_after(&db, "2026-01-01 a").unwrap()), ["second"]);

        let long = "x".repeat(PAGE_BYTES - 10);
        db.execute("UPDATE messages SET text = ?1", [&long]).unwrap();
        let page = messages_after(&db, "").unwrap();
        assert_eq!((page["messages"].as_array().unwrap().len(), page["more"].as_bool()), (1, Some(true)));
    }
}
