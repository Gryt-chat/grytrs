//! Direct messages: the contact gate (`socket/utils/contactGate.ts`) and how a conversation
//! looks to one member (`socket/handlers/dm.ts`, `db/sqlite/conversations.ts`).

use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::db::members;

/// `directConversationId`: the sorted pair, hashed, so either side names the same DM.
pub fn direct_conversation_id(a: &str, b: &str) -> String {
    let mut pair = [a, b];
    pair.sort();
    let digest = Sha256::digest(format!("{}\0{}", pair[0], pair[1]).as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("dm_{}", &hex[..32])
}

pub fn member_ids(db: &Connection, conversation_id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = db.prepare("SELECT server_user_id FROM conversation_members WHERE conversation_id = ?")?;
    stmt.query_map([conversation_id], |r| r.get(0))?.collect()
}

/// "everyone", "friends" or "nobody", with no row or an unknown word reading as friends.
fn messages_rule(db: &Connection, gryt_user_id: &str) -> rusqlite::Result<String> {
    let rule: Option<String> = db.query_row("SELECT messages FROM contact_prefs WHERE gryt_user_id = ?", [gryt_user_id], |r| r.get(0)).optional()?;
    Ok(rule.filter(|r| ["everyone", "friends", "nobody"].contains(&r.as_str())).unwrap_or("friends".into()))
}

/// `isFriendOf`: a friend here, or until they have one, somebody they've written to one-to-one.
fn is_friend_of(db: &Connection, recipient: &members::User, sender: &members::User) -> rusqlite::Result<bool> {
    let (a, b) = if recipient.gryt_user_id < sender.gryt_user_id { (&recipient.gryt_user_id, &sender.gryt_user_id) } else { (&sender.gryt_user_id, &recipient.gryt_user_id) };
    let exists = |sql: &str, args: &[&dyn rusqlite::ToSql]| db.query_row(sql, args, |_| Ok(())).optional().map(|r| r.is_some());
    if exists("SELECT 1 FROM friendships WHERE a_gryt_user_id = ? AND b_gryt_user_id = ?", &[a, b])? {
        return Ok(true);
    }
    let g = &recipient.gryt_user_id;
    if exists("SELECT 1 FROM friendships WHERE a_gryt_user_id = ? OR b_gryt_user_id = ? LIMIT 1", &[g, g])? {
        return Ok(false);
    }
    let r = &recipient.server_user_id;
    let dm = direct_conversation_id(r, &sender.server_user_id);
    exists("SELECT 1 FROM messages WHERE conversation_id = ? AND (sender_server_id = ? OR mls_sender_server_id = ?) LIMIT 1", &[&dm, r, r])
}

/// `mayMessage`: the recipient's own setting, which nobody gets past, owner included.
pub fn may_message(db: &Connection, sender: &str, recipient: &str) -> rusqlite::Result<bool> {
    let Some(r) = members::user_by_server_id(db, recipient)? else { return Ok(false) };
    match messages_rule(db, &r.gryt_user_id)?.as_str() {
        "everyone" => Ok(true),
        "nobody" => Ok(false),
        _ => match members::user_by_server_id(db, sender)? {
            Some(s) => is_friend_of(db, &r, &s),
            None => Ok(false),
        },
    }
}

/// This conversation as it shows in one member's list, or None when it isn't in it:
/// `directConversationViews(...).find(...)`.
pub fn view_in_list(db: &Connection, server_user_id: &str, conversation_id: &str) -> rusqlite::Result<Option<Value>> {
    let row = db
        .query_row(
            "SELECT c.kind, c.name, c.icon_file_id, c.created_at, c.last_message_at FROM conversations c
             JOIN conversation_members m ON m.conversation_id = c.conversation_id
             WHERE m.server_user_id = ? AND c.conversation_id = ?
               AND (c.kind != 'dm' OR c.last_message_at IS NOT NULL OR c.created_by_server_user_id = ?)",
            [server_user_id, conversation_id, server_user_id],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?)),
        )
        .optional()?;
    let Some((kind, name, icon, created, last)) = row else { return Ok(None) };
    let group = kind.as_deref() == Some("group");
    let mut stmt = db.prepare("SELECT server_user_id FROM conversation_members WHERE conversation_id = ? AND server_user_id != ?")?;
    let others: Vec<String> = stmt.query_map([conversation_id, server_user_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut members_out = Vec::new();
    for id in others {
        let u = members::user_by_server_id(db, &id)?;
        members_out.push(json!({
            "server_user_id": id,
            "nickname": u.as_ref().map_or("Unknown".to_string(), |u| u.nickname.clone()),
            "avatar_file_id": u.as_ref().and_then(|u| u.avatar_file_id.clone()),
            "avatar_worn": u.as_ref().and_then(|u| u.avatar_worn.clone()),
        }));
    }
    // Everybody else has left, so there's no name to give it.
    if members_out.is_empty() {
        return Ok(None);
    }
    let reiso = |s: Option<String>| s.filter(|s| !s.is_empty()).map(|s| crate::time::reiso(&s));
    Ok(Some(json!({
        "conversation_id": conversation_id,
        "kind": if group { "group" } else { "dm" },
        "name": if group { name } else { None },
        "icon_file_id": if group { icon } else { None },
        "created_at": reiso(created).unwrap_or_else(|| crate::time::iso(0)),
        "last_message_at": reiso(last),
        "members": members_out.clone(),
        "other": members_out[0],
    })))
}

/// `touchConversation`.
pub fn touch(db: &Connection, conversation_id: &str, at: &str) -> rusqlite::Result<()> {
    db.execute("UPDATE conversations SET last_message_at = ? WHERE conversation_id = ?", [at, conversation_id]).map(drop)
}

/// Whether the conversation has had a message yet, read before the send.
pub fn is_empty(db: &Connection, conversation_id: &str) -> rusqlite::Result<bool> {
    let last: Option<Option<String>> = db.query_row("SELECT last_message_at FROM conversations WHERE conversation_id = ?", [conversation_id], |r| r.get(0)).optional()?;
    Ok(last.flatten().is_none_or(|l| l.is_empty()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_dm_id_is_the_same_from_either_side() {
        assert_eq!(super::direct_conversation_id("user_b", "user_a"), super::direct_conversation_id("user_a", "user_b"));
        assert_eq!(super::direct_conversation_id("user_b", "user_a"), "dm_77204b9dd823a88136c7d3b512968ee7");
    }
}
