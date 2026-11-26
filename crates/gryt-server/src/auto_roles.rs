//! `services/autoRoles.ts`: a role granted for time here and messages sent, both where a role
//! asks for both. Promotion only, checked on join and after a message, audited with no actor.

use rusqlite::Connection;
use serde_json::json;

const OWNER: &str = "owner";
const MS_PER_DAY: i64 = 86_400_000;

struct Auto {
    role_id: String,
    rank: i64,
    days: Option<i64>,
    messages: Option<i64>,
}

/// `positiveOrNull`: zero and negatives mean no condition, not "at once".
fn positive(v: Option<f64>) -> Option<i64> {
    v.filter(|n| n.is_finite() && *n > 0.0).map(|n| n.floor() as i64)
}

/// `days_here` is NaN for an unreadable `created_at`: as in TS it fails `>=` and passes `!<`.
fn qualifies(r: &Auto, days_here: f64, sent: i64) -> bool {
    (r.days.is_some() || r.messages.is_some()) && r.days.is_none_or(|d| !(days_here < d as f64)) && r.messages.is_none_or(|m| sent >= m)
}

/// `applyAutoRoles`: the role they earned, if any. Never fails a join or a send.
pub(crate) fn apply(db: &Connection, server_user_id: &str, gryt_user_id: Option<&str>, now: i64) -> Option<String> {
    let run = || -> rusqlite::Result<Option<String>> {
        let roles: Vec<Auto> = db
            .prepare("SELECT role_id, rank, auto_grant_after_days, auto_grant_after_messages FROM role_definitions ORDER BY rank DESC, role_id ASC")?
            .query_map([], |r| {
                Ok(Auto {
                    role_id: r.get(0)?,
                    rank: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    days: positive(r.get(2)?),
                    messages: positive(r.get(3)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        if !roles.iter().any(|r| r.days.is_some() || r.messages.is_some()) {
            return Ok(None);
        }
        let standing = crate::permissions::effective_standing(db, server_user_id, gryt_user_id);
        if standing.is_owner {
            return Ok(None);
        }
        let Some(user) = crate::db::members::user_by_server_id(db, server_user_id)? else { return Ok(None) };
        let days_here = crate::time::parse_iso(&user.created_at).map_or(f64::NAN, |c| ((now - c) as f64 / MS_PER_DAY as f64).floor());
        let above = |r: &&Auto| r.role_id != OWNER && r.rank > standing.rank;
        if !roles.iter().filter(above).any(|r| r.days.is_none_or(|d| days_here >= d as f64)) {
            return Ok(None);
        }
        let sent: i64 = db.query_row("SELECT COUNT(*) AS cnt FROM messages WHERE sender_server_id = ?", [server_user_id], |r| r.get(0))?;
        // Highest first, so three tiers don't promote somebody one step per message.
        let Some(earned) = roles.iter().filter(above).find(|r| qualifies(r, days_here, sent)) else { return Ok(None) };
        crate::db::members::set_member_roles(db, server_user_id, &[&earned.role_id], now)?;
        let meta = json!({
            "role": earned.role_id, "from": standing.role_id,
            "afterDays": earned.days, "afterMessages": earned.messages, "daysHere": if days_here.is_finite() { json!(days_here as i64) } else { json!(null) }, "messagesSent": sent,
        });
        crate::moderation::audit(db, None, "role_auto_granted", Some(server_user_id), Some(meta));
        eprintln!("Auto-granted {} to {server_user_id} ({days_here}d, {sent} messages)", earned.role_id);
        Ok(Some(earned.role_id.clone()))
    };
    run().unwrap_or_else(|e| {
        eprintln!("auto role evaluation failed {e}");
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_conditions_hold_when_both_are_set() {
        let r = Auto { role_id: "regular".into(), rank: 50, days: Some(7), messages: Some(10) };
        assert!(qualifies(&r, 7.0, 10));
        assert!(!qualifies(&r, 6.0, 100));
        assert!(!qualifies(&r, 100.0, 9));
        assert!(!qualifies(&Auto { days: None, messages: None, ..r }, 100.0, 100));
        assert_eq!(positive(Some(0.0)), None);
        assert_eq!(positive(Some(2.7)), Some(2));
    }
}
