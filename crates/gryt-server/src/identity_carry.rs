//! `carryIdentityForward` and `mergeGuest.ts`: an account taking over the local identity it
//! proved it holds, either by renaming the guest's row or by folding it into the account's.

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

pub(crate) struct Merge {
    pub guest_server_user_id: String,
    pub account_server_user_id: String,
    pub owner_moved: bool,
    /// Where the guest was a member, so everybody in them can be sent the new view.
    pub conversation_ids: Vec<String>,
}

pub(crate) enum Carry {
    Carried,
    Merged(Merge),
    NoPriorMembership,
}

impl Carry {
    pub fn status(&self) -> &'static str {
        match self {
            Self::Carried => "carried",
            Self::Merged(_) => "merged",
            Self::NoPriorMembership => "no_prior_membership",
        }
    }
}

/// Both paths carry ownership and revoke the guest's refresh tokens. Err is TS's throw.
pub(crate) fn carry_forward(db: &Connection, prior: &str, new_gryt: &str) -> Result<Carry, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let Some(guest) = crate::db::members::user_by_gryt_id(db, prior).map_err(e)? else { return Ok(Carry::NoPriorMembership) };
    if crate::db::members::user_by_gryt_id(db, new_gryt).map_err(e)?.is_some() {
        return Ok(merge(db, prior, new_gryt).map_err(e)?.map_or(Carry::NoPriorMembership, Carry::Merged));
    }
    crate::admin::replace_identity(db, &guest.server_user_id, new_gryt).map_err(e)?.map_err(String::from)?;
    Ok(Carry::Carried)
}

/// Every column naming who wrote, made or decided something: `AUTHOR_COLUMNS`.
const AUTHOR_COLUMNS: &[(&str, &str)] = &[
    ("messages", "sender_server_id"),
    ("messages", "mls_sender_server_id"),
    ("threads", "created_by"),
    ("conversations", "created_by_server_user_id"),
    ("files", "uploaded_by_server_user_id"),
    ("emojis", "uploaded_by_server_user_id"),
    ("emoji_jobs", "uploaded_by_server_user_id"),
    ("webhooks", "created_by_server_user_id"),
    ("invites", "created_by_server_user_id"),
    ("reports", "reporter_server_user_id"),
    ("reports", "message_sender_server_id"),
    ("reports", "resolved_by_server_user_id"),
    ("user_reports", "reported_server_user_id"),
    ("user_reports", "reporter_server_user_id"),
    ("user_reports", "resolved_by_server_user_id"),
    ("bans", "banned_by_server_user_id"),
    ("join_requests", "decided_by_server_user_id"),
    ("bots", "decided_by_server_user_id"),
    ("audit_log", "actor_server_user_id"),
    ("audit_log", "target"),
    ("mls_groups", "created_by_server_user_id"),
    ("mls_log", "sender_server_user_id"),
    ("discord_imports", "started_by_server_user_id"),
    ("discord_member_links", "server_user_id"),
    ("discord_member_links", "linked_by"),
];

struct Member {
    sid: String,
    active: bool,
    created_at: String,
    last_seen: String,
    muted: bool,
    mute_expires: Option<String>,
    deafened: bool,
}

/// `mergeGuestIntoAccount`: IMMEDIATE, since it reads before it writes. None when either row is gone.
fn merge(db: &Connection, guest: &str, account: &str) -> rusqlite::Result<Option<Merge>> {
    db.execute_batch("BEGIN IMMEDIATE")?;
    match merge_in_transaction(db, guest, account) {
        Ok(m) => match db.execute_batch(if m.is_some() { "COMMIT" } else { "ROLLBACK" }) {
            Ok(()) => Ok(m),
            Err(e) => {
                let _ = db.execute_batch("ROLLBACK");
                Err(e)
            }
        },
        Err(e) => {
            let _ = db.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn merge_in_transaction(db: &Connection, guest_gryt: &str, account_gryt: &str) -> rusqlite::Result<Option<Merge>> {
    let member = |g: &str| {
        db.query_row(
            "SELECT server_user_id, is_active, created_at, last_seen, is_server_muted, server_mute_expires_at, is_server_deafened FROM users WHERE gryt_user_id = ?",
            [g],
            |r| {
                Ok(Member {
                    sid: r.get(0)?,
                    active: r.get::<_, Option<i64>>(1)? == Some(1),
                    created_at: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    last_seen: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    muted: r.get::<_, Option<i64>>(4)? == Some(1),
                    mute_expires: r.get(5)?,
                    deafened: r.get::<_, Option<i64>>(6)? == Some(1),
                })
            },
        )
        .optional()
    };
    let (Some(guest), Some(account)) = (member(guest_gryt)?, member(account_gryt)?) else { return Ok(None) };
    if guest.sid == account.sid {
        return Ok(None);
    }
    let (from, to) = (guest.sid.as_str(), account.sid.as_str());
    let now = crate::time::now_ms();
    let conversation_ids: Vec<String> = db
        .prepare("SELECT conversation_id FROM conversation_members WHERE server_user_id = ?")?
        .query_map([from], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // Keyed on the pair, so where both hold a row the account's is kept.
    db.execute("DELETE FROM conversation_members WHERE server_user_id = ? AND conversation_id IN (SELECT conversation_id FROM conversation_members WHERE server_user_id = ?)", [from, to])?;
    db.execute("UPDATE conversation_members SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    db.execute("DELETE FROM mentions WHERE server_user_id = ? AND message_id IN (SELECT message_id FROM mentions WHERE server_user_id = ?)", [from, to])?;
    db.execute("UPDATE mentions SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    // Read markers keep the further of the two.
    db.execute(
        "DELETE FROM read_markers WHERE server_user_id = ?1 AND conversation_id IN (
           SELECT g.conversation_id FROM read_markers g JOIN read_markers a ON a.server_user_id = ?2 AND a.conversation_id = g.conversation_id
            WHERE g.server_user_id = ?1 AND (a.read_through_at > g.read_through_at OR (a.read_through_at = g.read_through_at AND a.read_through_message_id >= g.read_through_message_id)))",
        [from, to],
    )?;
    db.execute("DELETE FROM read_markers WHERE server_user_id = ? AND conversation_id IN (SELECT conversation_id FROM read_markers WHERE server_user_id = ?)", [to, from])?;
    db.execute("UPDATE read_markers SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    for (table, column) in AUTHOR_COLUMNS {
        db.execute(&format!("UPDATE {table} SET {column} = ? WHERE {column} = ?"), [to, from])?;
    }
    merge_reactions(db, from, to)?;
    crate::admin::carry_contacts(db, guest_gryt, account_gryt)?;
    // `carryMlsDevicesForward`: where both hold one device id, the account's row is kept.
    db.execute("DELETE FROM mls_devices WHERE server_user_id = ? AND device_id IN (SELECT device_id FROM mls_devices WHERE server_user_id = ?)", [from, to])?;
    db.execute("UPDATE mls_devices SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    db.execute("UPDATE OR IGNORE mls_removed_devices SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    db.execute("DELETE FROM mls_removed_devices WHERE server_user_id = ?", [from])?;
    db.execute("UPDATE mls_key_packages SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    db.execute("UPDATE mls_welcomes SET server_user_id = ? WHERE server_user_id = ?", [to, from])?;
    let at = crate::time::iso(now);
    let owner_moved = db.execute("UPDATE server_config SET owner_gryt_user_id = ?, updated_at = ? WHERE owner_gryt_user_id = ?", [account_gryt, &at, guest_gryt])? > 0;
    db.execute("DELETE FROM roles WHERE server_user_id = ?", [from])?;
    if owner_moved {
        db.execute("INSERT INTO roles (server_user_id, role, created_at, updated_at) VALUES (?, 'owner', ?, ?) ON CONFLICT(server_user_id, role) DO NOTHING", [to, &at, &at])?;
    }
    // The stricter moderation state wins, or saying yes would shed a mute.
    let (muted, expires) = stronger_mute(&account, &guest, now);
    let earliest = match (account.created_at.as_str(), guest.created_at.as_str()) {
        ("", b) => b,
        (a, "") => a,
        (a, b) => a.min(b),
    };
    db.execute(
        "UPDATE users SET is_active = ?, created_at = ?, last_seen = ?, is_server_muted = ?, server_mute_expires_at = ?, is_server_deafened = ? WHERE server_user_id = ?",
        params![
            i64::from(account.active || guest.active),
            earliest,
            if account.last_seen > guest.last_seen { &account.last_seen } else { &guest.last_seen },
            i64::from(muted),
            expires,
            i64::from(account.deafened || guest.deafened),
            to
        ],
    )?;
    db.execute("UPDATE refresh_tokens SET revoked = 1 WHERE gryt_user_id = ? AND revoked = 0", [guest_gryt])?;
    db.execute("DELETE FROM push_devices WHERE server_user_id = ?", [from])?;
    db.execute("DELETE FROM dm_key_asks WHERE server_user_id = ?", [from])?;
    db.execute("DELETE FROM users WHERE server_user_id = ?", [from])?;
    Ok(Some(Merge { guest_server_user_id: from.into(), account_server_user_id: to.into(), owner_moved, conversation_ids }))
}

/// Reactions are JSON on the message; somebody who reacted as both counts once.
fn merge_reactions(db: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    let rows: Vec<(String, String, String)> = db
        .prepare("SELECT conversation_id, message_id, reactions FROM messages WHERE reactions LIKE ?")?
        .query_map([format!("%{from}%")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (conversation_id, message_id, raw) in rows {
        let Ok(Value::Array(mut list)) = serde_json::from_str::<Value>(&raw) else { continue };
        let mut touched = false;
        for r in list.iter_mut() {
            let Some(users) = r.get("users").and_then(Value::as_array).filter(|u| u.iter().any(|v| v == from)) else { continue };
            let mut next: Vec<Value> = Vec::new();
            for u in users {
                let u = if u == from { Value::from(to) } else { u.clone() };
                if !next.contains(&u) {
                    next.push(u);
                }
            }
            let amount = next.len();
            r["users"] = Value::Array(next);
            r["amount"] = amount.into();
            touched = true;
        }
        if touched {
            db.execute("UPDATE messages SET reactions = ? WHERE conversation_id = ? AND message_id = ?", [Value::Array(list).to_string(), conversation_id, message_id])?;
        }
    }
    Ok(())
}

/// `strongerMute`: no expiry beats any expiry, else the later one.
fn stronger_mute(a: &Member, b: &Member, now: i64) -> (bool, Option<String>) {
    let live = |m: &&Member| m.muted && m.mute_expires.as_deref().is_none_or(|e| e.is_empty() || crate::time::parse_iso(e).is_some_and(|t| t > now));
    let muted: Vec<&Member> = [a, b].into_iter().filter(live).collect();
    if muted.is_empty() {
        return (false, None);
    }
    if muted.iter().any(|m| m.mute_expires.as_deref().is_none_or(str::is_empty)) {
        return (true, None);
    }
    (true, muted.iter().filter_map(|m| m.mute_expires.clone()).max())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(muted: bool, expires: Option<&str>) -> Member {
        Member { sid: String::new(), active: true, created_at: String::new(), last_seen: String::new(), muted, mute_expires: expires.map(String::from), deafened: false }
    }

    #[test]
    fn the_stricter_mute_wins() {
        let now = crate::time::parse_iso("2026-01-01T00:00:00.000Z").unwrap();
        let (soon, later, past) = (Some("2026-01-02T00:00:00.000Z"), Some("2026-02-01T00:00:00.000Z"), Some("2025-01-01T00:00:00.000Z"));
        assert_eq!(stronger_mute(&m(false, None), &m(false, None), now), (false, None));
        assert_eq!(stronger_mute(&m(true, soon), &m(true, later), now), (true, later.map(String::from)));
        assert_eq!(stronger_mute(&m(true, soon), &m(true, None), now), (true, None));
        assert_eq!(stronger_mute(&m(true, past), &m(false, None), now), (false, None));
    }
}
