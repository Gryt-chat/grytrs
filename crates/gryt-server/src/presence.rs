//! `presence:activity`, `profile:update` and `avatar:updated` from `socket/handlers/members.ts`,
//! with the text rules in `utils/activityText.ts`, `richActivity.ts`, `memberCard.ts` and
//! `wornString.ts`.

use rusqlite::Connection;
use serde_json::{Map, Value, json};

use crate::http::State;
use crate::socket::Conn;

const MAX_ACTIVITY_LENGTH: usize = 96;
const RICH_TYPES: [&str; 5] = ["playing", "listening", "watching", "competing", "using"];
const STARTED_AT_MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const STARTED_AT_FUTURE_SLACK_MS: i64 = 60 * 1000;

/// Newlines, tabs and the invisible or direction-changing characters that let a short
/// string cover somebody else's row.
fn is_trick(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}' | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// `cleanLine`: one line, spaces collapsed, cut to `max` with the ellipsis counted.
pub(crate) fn clean_line(value: Option<&Value>, max: usize) -> Option<String> {
    let s = value?.as_str()?;
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars().map(|c| if is_trick(c) { ' ' } else { c }) {
        if crate::js::is_space(c) {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    if out.is_empty() {
        return None;
    }
    if crate::js::len(&out) <= max {
        return Some(out);
    }
    Some(format!("{}…", crate::js::slice(&out, max - 1).trim_end_matches(crate::js::is_space)))
}

pub(crate) fn normalise_activity(value: Option<&Value>) -> Option<String> {
    clean_line(value, MAX_ACTIVITY_LENGTH)
}

/// `checkButtonUrl`: http or https, no credentials, and a public-looking name, never an address.
fn button_url(value: Option<&Value>) -> Option<String> {
    let s = value?.as_str().filter(|s| crate::js::len(s) <= 512)?;
    let url = url::Url::parse(crate::js::trim(s)).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str().filter(|h| !h.is_empty())?.to_lowercase();
    // isBlockedPreviewHost's names; its address checks are covered by refusing every address below.
    if ["localhost", "localhost.localdomain", "metadata.google.internal", "instance-data"].contains(&host.as_str()) || host.ends_with(".localhost") || host.ends_with(".internal") {
        return None;
    }
    if !matches!(url.host(), Some(url::Host::Domain(_))) || !host.contains('.') {
        return None;
    }
    Some(url.as_str().into())
}

fn whole(v: Option<&Value>) -> Option<i64> {
    v?.as_f64().filter(|n| n.fract() == 0.0 && (1.0..=999.0).contains(n)).map(|n| n as i64)
}

/// `normaliseRichActivity`: None when there's no card to draw, which includes one with no name.
pub(crate) fn normalise_rich(value: Option<&Value>, now: i64) -> Option<Value> {
    let r = value?.as_object()?;
    let name = clean_line(r.get("name"), 64)?;
    let kind = r.get("type").and_then(Value::as_str).filter(|t| RICH_TYPES.contains(t)).unwrap_or("playing");
    let mut card = Map::new();
    card.insert("type".into(), kind.into());
    card.insert("name".into(), name.into());
    for (k, max) in [("details", 128), ("state", 128)] {
        if let Some(v) = clean_line(r.get(k), max) {
            card.insert(k.into(), v.into());
        }
    }
    if let Some(ms) = r.get("startedAt").and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| n.floor() as i64)
        && ms <= now + STARTED_AT_FUTURE_SLACK_MS
        && ms >= now - STARTED_AT_MAX_AGE_MS
    {
        card.insert("startedAt".into(), ms.min(now).into());
    }
    if let Some(p) = r.get("party").and_then(Value::as_object)
        && let Some(size) = whole(p.get("size"))
    {
        let party = match whole(p.get("max")) {
            Some(max) if max >= size => json!({ "size": size, "max": max }),
            _ => json!({ "size": size }),
        };
        card.insert("party".into(), party);
    }
    if let Some(list) = r.get("buttons").and_then(Value::as_array) {
        let buttons: Vec<Value> = list
            .iter()
            .take(2)
            .filter_map(Value::as_object)
            .filter_map(|b| Some(json!({ "label": clean_line(b.get("label"), 32)?, "url": button_url(b.get("url"))? })))
            .collect();
        if !buttons.is_empty() {
            card.insert("buttons".into(), buttons.into());
        }
    }
    if let Some(id) = r.get("appId").and_then(Value::as_str).filter(|s| (17..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())) {
        card.insert("appId".into(), id.into());
    }
    Some(Value::Object(card))
}

pub(crate) fn socket_may(state: &State, db: &Connection, conn: &Conn, permission: &str) -> bool {
    let c = state.clients.lock().unwrap().get(&conn.id).cloned();
    let Some(c) = c else { return false };
    let Some(sid) = c.server_user_id.filter(|s| !s.is_empty() && !s.starts_with("temp_")) else { return false };
    crate::permissions::effective_standing(db, &sid, c.gryt_user_id.as_deref()).has(permission)
}

/// Held on the connection, so it stops being true when the app closes. Empty clears it.
pub(crate) fn activity(state: &State, conn: &Conn, p: &Value) {
    let Some(sid) = state.clients.lock().unwrap().get(&conn.id).map(|c| c.server_user_id.clone()) else { return };
    if sid.is_none_or(|s| s.is_empty() || s.starts_with("temp_")) {
        return;
    }
    let rich = normalise_rich(p.get("rich"), crate::time::now_ms());
    let line = match (p.get("activity"), &rich) {
        (None, Some(r)) => normalise_activity(r.get("name")),
        (a, _) => normalise_activity(a),
    };
    let card = line.as_ref().and(rich);
    // On the way up only: losing the permission mustn't leave a status nobody can take off.
    if line.is_some() {
        if crate::rate::bare(state, conn, "presence:activity", &crate::rate::ACTIVITY) {
            return;
        }
        let Some(db) = &state.db else { return };
        if !socket_may(state, &db.lock().unwrap(), conn, "set_activity") {
            return conn.emit("server:error", json!({ "error": "forbidden", "message": "You cannot set a status on this server.", "permission": "set_activity" }));
        }
    }
    {
        let mut clients = state.clients.lock().unwrap();
        let Some(c) = clients.get_mut(&conn.id) else { return };
        if c.activity == line && c.rich_activity == card {
            return;
        }
        c.activity = line;
        c.rich_activity = card;
    }
    crate::members::announce(state);
}

enum Worn {
    Unchanged,
    Clear,
    Set(String),
    Invalid,
}

/// `readWornUpdate`: shape only, so a cosmetic newer than this server still reaches everybody.
fn worn_update(v: Option<&Value>) -> Worn {
    match v {
        None => Worn::Unchanged,
        Some(Value::Null) => Worn::Clear,
        Some(Value::String(s)) => {
            let t = crate::js::trim(s).to_lowercase();
            let n = crate::js::len(&t);
            if n == 0 {
                Worn::Clear
            } else if n > 64 || n % 2 != 0 || !t.as_bytes().chunks(2).all(|p| p == b"--" || p.iter().all(u8::is_ascii_lowercase)) {
                Worn::Invalid
            } else {
                Worn::Set(t)
            }
        }
        Some(_) => Worn::Invalid,
    }
}

/// `readCardUpdate`: a field left out is left alone, and null clears it.
fn card_update(p: &Value) -> Vec<(&'static str, Option<String>)> {
    let mut out = Vec::new();
    if let Some(v) = p.get("cardStyle") {
        out.push(("card_style", crate::card::normalise(v).map(|s| s.to_string())));
    }
    for (key, column, max) in [("bio", "bio", 190), ("pronouns", "pronouns", 40), ("statusLine", "status_line", 80)] {
        if p.get(key).is_some() {
            out.push((column, clean_line(p.get(key), max)));
        }
    }
    out
}

fn profile(db: &Connection, sid: &str, fallback: Option<&str>) -> rusqlite::Result<Value> {
    let user = crate::db::members::user_by_server_id(db, sid)?;
    let mut v = json!({
        "nickname": user.as_ref().map(|u| u.nickname.clone()).or(fallback.map(String::from)),
        "avatarFileId": user.as_ref().and_then(|u| u.avatar_file_id.clone()),
        "avatarWorn": user.as_ref().and_then(|u| u.avatar_worn.clone()),
    });
    if let Some(u) = &user {
        for (k, f) in crate::card::fields(u.card_style.as_deref(), u.bio.as_deref(), u.pronouns.as_deref(), u.status_line.as_deref()).as_object().unwrap() {
            v[k] = f.clone();
        }
    }
    Ok(v)
}

/// Also how a client asks for its own profile back, so a name is only checked when one is set.
pub(crate) fn profile_update(state: &State, conn: &Conn, p: &Value) {
    // TS holds a record for every connected socket, so one that never joined lands here too.
    let client = state.clients.lock().unwrap().get(&conn.id).cloned().unwrap_or_default();
    let Some(sid) = client.server_user_id.clone().filter(|s| !s.is_empty() && !s.starts_with("temp_")) else {
        return conn.emit("profile:error", "Not authenticated".into());
    };
    let Some(db) = &state.db else { return conn.emit("profile:error", "Failed to update profile".into()) };
    let refuse = |m: &str| conn.emit("profile:error", m.into());
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        let card = card_update(p);
        if !card.is_empty() && crate::rate::bare(state, conn, "profile:card", &crate::rate::ACTIVITY) {
            return Ok(false);
        }
        let sets_text = card.iter().any(|(c, v)| *c != "card_style" && v.is_some());
        if sets_text && !socket_may(state, &db, conn, "set_activity") {
            refuse("You cannot set a bio, pronouns or a status line on this server.");
            return Ok(false);
        }
        let nickname = p.get("nickname").and_then(Value::as_str).map(|n| crate::js::slice(crate::js::trim(n), 20).to_string());
        if let Some(name) = nickname.filter(|n| !n.is_empty()) {
            if crate::auth::identity::looks_like_a_bot_name(&name) {
                refuse("Names that start with \"bot\" are reserved.");
                return Ok(false);
            }
            if !crate::permissions::effective_standing(&db, &sid, client.gryt_user_id.as_deref()).has("change_nickname") {
                refuse("You do not have permission to change your nickname here.");
                return Ok(false);
            }
            db.execute(
                "UPDATE users SET nickname = ?, nickname_change_count = nickname_change_count + 1, nickname_changed_at = ? WHERE server_user_id = ? AND nickname <> ?",
                rusqlite::params![name, crate::time::iso_now(), sid, name],
            )?;
            if let Some(c) = state.clients.lock().unwrap().get_mut(&conn.id) {
                c.nickname = Some(name);
            }
        }
        // TS writes the name before reading this, so a bad avatar keeps the rename (GRYT-2299).
        let worn = match worn_update(p.get("avatarWorn")) {
            Worn::Invalid => {
                refuse("That avatar could not be read.");
                return Ok(false);
            }
            Worn::Set(w) => Some(Some(w)),
            Worn::Clear => Some(None),
            Worn::Unchanged => None,
        };
        if let Some(w) = worn {
            db.execute("UPDATE users SET avatar_worn = ? WHERE server_user_id = ?", rusqlite::params![w, sid])?;
        }
        if !card.is_empty() {
            let set: Vec<String> = card.iter().map(|(c, _)| format!("{c} = ?")).collect();
            let mut args: Vec<Option<String>> = card.into_iter().map(|(_, v)| v).collect();
            args.push(Some(sid.clone()));
            db.execute(&format!("UPDATE users SET {} WHERE server_user_id = ?", set.join(", ")), rusqlite::params_from_iter(args))?;
        }
        let fallback = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.nickname.clone());
        conn.emit("profile:updated", profile(&db, &sid, fallback.as_deref())?);
        Ok(true)
    })();
    match done {
        Ok(true) => crate::members::announce(state),
        Ok(false) => {}
        Err(e) => {
            eprintln!("profile:update failed {e}");
            refuse("Failed to update profile");
        }
    }
}

pub(crate) fn avatar_updated(state: &State, conn: &Conn) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    if let (Some(sid), Some(db)) = (client.as_ref().and_then(|c| c.server_user_id.clone()).filter(|s| !s.is_empty() && !s.starts_with("temp_")), &state.db) {
        match profile(&db.lock().unwrap(), &sid, client.as_ref().and_then(|c| c.nickname.as_deref())) {
            Ok(v) => conn.emit("profile:updated", v),
            Err(e) => return eprintln!("avatar:updated failed {e}"),
        }
    }
    crate::members::broadcast_member_list(state);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn activity_text_is_one_short_line() {
        let a = |v: &str| super::normalise_activity(Some(&json!(v)));
        assert_eq!(a("  two\u{200b}words\n\tand  more "), Some("two words and more".into()));
        assert_eq!(a(" \u{200b} "), None);
        let long = a(&format!("{}  tail", "x".repeat(94))).unwrap();
        assert_eq!(long, format!("{}…", "x".repeat(94)));
    }

    #[test]
    fn card_links_are_public_names_only() {
        let u = |v: &str| super::button_url(Some(&json!(v)));
        assert_eq!(u(" https://Example.COM/a b "), Some("https://example.com/a%20b".into()));
        for bad in ["ftp://x.com", "https://u:p@x.com", "http://192.168.1.1", "http://[::1]/", "http://router/", "http://a.localhost", "http://x.internal", "http://1.2.3"] {
            assert_eq!(u(bad), None, "{bad}");
        }
    }
}
