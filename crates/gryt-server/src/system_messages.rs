//! `socket/utils/systemMessages.ts`: the lines the server posts as "system".

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value, json};

use crate::http::State;

/// The message stored and the shape `chat:new` carries, as `insertMessage` hands it back.
pub(crate) fn insert(db: &Connection, conversation_id: &str, text: &str) -> rusqlite::Result<Value> {
    let (message_id, created_at) = (crate::db::members::random_uuid(), crate::time::iso_now());
    db.execute(
        "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, attachments, reactions, reply_to_message_id, thread_id, cards, text_fallback, sender_display_name, sender_avatar_file_id, mls_seq, mls_sender_server_id, poll, created_at) VALUES (?, ?, 'system', ?, NULL, NULL, NULL, NULL, NULL, NULL, 0, NULL, NULL, NULL, NULL, NULL, ?)",
        [conversation_id, &message_id, text, &created_at],
    )?;
    let mut msg = Map::new();
    for (k, v) in [
        ("conversation_id", json!(conversation_id)), ("sender_server_id", json!("system")), ("text", json!(text)), ("attachments", Value::Null),
        ("reactions", Value::Null), ("created_at", json!(created_at)), ("message_id", json!(message_id)), ("sender_nickname", json!("System")),
    ] {
        msg.insert(k.into(), v);
    }
    Ok(Value::Object(msg))
}

/// The configured system channel, else the first text channel. shortcut: read each time, where TS
/// caches it for 30 s.
fn system_channel(db: &Connection) -> rusqlite::Result<Option<String>> {
    let set: Option<String> = db.query_row("SELECT system_channel_id FROM server_config WHERE id = 'config'", [], |r| r.get(0)).optional()?.flatten();
    if let Some(c) = set.filter(|c| !c.is_empty()) {
        return Ok(Some(c));
    }
    Ok(crate::db::channels::list_channels(db)?.into_iter().find(|c| c.kind == "text").map(|c| c.channel_id))
}

/// `postSystemMessage`: to whoever the channel's own messages reach.
pub(crate) fn post(state: &State, text: &str) {
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    let posted = (|| -> rusqlite::Result<()> {
        let Some(channel) = system_channel(&db)? else {
            eprintln!("[systemMessage] No system channel found, skipping system message");
            return Ok(());
        };
        let msg = insert(&db, &channel, text)?;
        for c in crate::send::channel_recipients(state, &db, &channel, None)? {
            c.emit("chat:new", msg.clone());
        }
        Ok(())
    })();
    if let Err(e) = posted {
        eprintln!("[systemMessage] Failed to post system message: {e}");
    }
}

pub(crate) fn joined(nickname: &str, server_user_id: &str) -> String {
    format!("[@{nickname}](mention:{server_user_id}) joined the server")
}

pub(crate) fn left(nickname: &str, server_user_id: &str) -> String {
    format!("[@{nickname}](mention:{server_user_id}) left the server")
}
