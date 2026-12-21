use std::sync::Weak;

use serde_json::{Value, json};

use crate::http::State;
use crate::permissions::Standing;
use crate::rate::Rule;

const RULE: Rule = Rule { limit: 20, window_ms: 60_000, ban_ms: None, score_per_action: 2.0, max_score: 10.0, score_decay_ms: 5_000 };

const PROTECTED: [&str; 5] = ["kick_members", "ban_members", "mute_members", "manage_messages", "manage_roles"];

fn reach(s: &Standing) -> Result<(), String> {
    if s.is_owner {
        return Err("that member owns this server".into());
    }
    match PROTECTED.iter().find(|p| s.permissions.contains(p)) {
        Some(p) => Err(format!("that member is a moderator here ({p})")),
        None => Ok(()),
    }
}

fn limited(state: &State, id: &str, action: &str) -> bool {
    let refused = !crate::rate::check_as(state, "plugin:moderation", Some(id), None, &RULE).allowed;
    if refused {
        eprintln!("plugin {id} hit its moderation limit and its {action} was refused; {} actions a minute is a ceiling on a loop, not a quota to raise", RULE.limit);
    }
    refused
}

pub(super) fn run(state: &Weak<State>, id: &str, action: &str, req: &Value) -> Value {
    let outcome = match state.upgrade() {
        None => Err("the server is not accepting connections yet".to_string()),
        Some(state) => match action {
            "deleteMessage" => delete(&state, id, req),
            _ => act(&state, id, action, req),
        },
    };
    match outcome {
        Ok(()) => json!({ "ok": true }),
        Err(reason) => json!({ "ok": false, "reason": reason }),
    }
}

fn act(state: &State, id: &str, action: &str, req: &Value) -> Result<(), String> {
    let target = req["userId"].as_str().map(crate::js::trim).filter(|t| !t.is_empty()).ok_or("no member id was given")?;
    if limited(state, id, action) {
        return Err("too many moderation actions from this plugin".into());
    }
    let db = state.db.as_ref().ok_or("no member with that id")?.lock().unwrap();
    let failed = |e: rusqlite::Error| e.to_string();
    let user = crate::db::members::user_by_server_id(&db, target).map_err(failed)?.ok_or("no member with that id")?;
    if !user.is_active {
        return Err("that member is not on this server".into());
    }
    reach(&crate::permissions::effective_standing(&db, target, Some(&user.gryt_user_id)))?;
    let reason = req["reason"].as_str().map(|r| crate::js::slice(r, 500));
    let actor = format!("plugin:{id}");
    if action == "ban" {
        let expires = ban_expiry(&req["durationMs"], crate::time::now_ms())?;
        crate::moderation::ban(&db, &user.gryt_user_id, &actor, reason, expires.as_deref()).map_err(failed)?;
    }
    crate::moderation::evict(state, &db, target, &user.gryt_user_id, action, reason).map_err(failed)?;
    crate::moderation::audit(&db, Some(&actor), &format!("plugin:{action}"), Some(target), Some(json!({ "plugin": id, "reason": reason })));
    drop(db);
    crate::members::sync_all_clients(state);
    crate::members::broadcast_member_list(state);
    println!("plugin {id} {action}ed {target}{}", reason.map(|r| format!(": {r}")).unwrap_or_default());
    Ok(())
}

// Past JavaScript's last date the TS host's toISOString throws, so a ban that long fails rather than wrapping into the past.
fn ban_expiry(duration: &Value, now: i64) -> Result<Option<String>, String> {
    let Some(d) = duration.as_f64().filter(|d| d.is_finite() && *d > 0.0) else { return Ok(None) };
    let at = now as f64 + d;
    if at > 8.64e15 {
        return Err("that ban duration is too long".into());
    }
    Ok(Some(crate::time::iso(at as i64)))
}

fn delete(state: &State, id: &str, req: &Value) -> Result<(), String> {
    let (Some(channel), Some(message_id)) = (req["channelId"].as_str().map(crate::js::trim), req["messageId"].as_str().map(crate::js::trim)) else {
        return Err("a channel id and a message id are both needed".into());
    };
    if channel.is_empty() || message_id.is_empty() {
        return Err("a channel id and a message id are both needed".into());
    }
    if limited(state, id, "delete") {
        return Err("too many moderation actions from this plugin".into());
    }
    let db = state.db.as_ref().ok_or("no channel with that id — plugins cannot touch direct messages")?.lock().unwrap();
    let failed = |e: rusqlite::Error| e.to_string();
    let is_channel = db.query_row("SELECT 1 FROM channels WHERE channel_id = ?", [channel], |_| Ok(())).is_ok();
    if !is_channel {
        return Err("no channel with that id — plugins cannot touch direct messages".into());
    }
    let message = crate::db::messages::message_by_id(&db, channel, message_id).map_err(failed)?.ok_or("no message with that id in that channel")?;
    let author_id = message.get("sender_server_id").and_then(Value::as_str).unwrap_or_default().to_string();
    if let Some(author) = crate::db::members::user_by_server_id(&db, &author_id).map_err(failed)? {
        reach(&crate::permissions::effective_standing(&db, &author.server_user_id, Some(&author.gryt_user_id)))?;
    }
    if !crate::edits::delete_everywhere(state, &db, channel, message_id, &message, false).map_err(failed)? {
        return Err("the message was already gone".into());
    }
    let meta = json!({ "plugin": id, "messageId": message_id, "author": author_id });
    crate::moderation::audit(&db, Some(&format!("plugin:{id}")), "plugin:message:delete", Some(channel), Some(meta));
    println!("plugin {id} deleted message {message_id} in {channel}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ban_expiry;
    use serde_json::json;

    #[test]
    fn a_ban_too_long_for_a_date_fails_instead_of_wrapping() {
        assert_eq!(ban_expiry(&json!(60_000), 0).unwrap().as_deref(), Some("1970-01-01T00:01:00.000Z"));
        assert_eq!(ban_expiry(&json!(null), 0).unwrap(), None);
        assert_eq!(ban_expiry(&json!(-5), 0).unwrap(), None);
        assert!(ban_expiry(&json!(9.0e18), 1_700_000_000_000).is_err());
        assert!(ban_expiry(&json!(8.64e15), 1).is_err());
    }
}
