//! The small REST routers: `routes/members.ts` and `routes/messages.ts`. Both mounts check the
//! token before matching a route, so an unknown path under them is a 401 first and a 404 after.

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::http::{Res, State, json};

fn failed(e: rusqlite::Error) -> Res {
    eprintln!("{e}");
    json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ERR_SQLITE_ERROR", "message": e.to_string() }))
}

/// `Number(v)`, with the `Infinity` spellings `js_number` leaves out.
fn number(s: &str) -> f64 {
    match crate::js::trim(s) {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => crate::polls::js_number(&Value::String(s.into())),
    }
}

/// `GET /api/members`: every active member, in row order.
pub(crate) fn members(state: &State, auth: Option<&str>, host: &str, method: &Method, rest: &str) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let db = db.lock().unwrap();
    if let Err(res) = crate::api::bearer(state, &db, auth, host) {
        return crate::metrics::mark(res, crate::metrics::Counted::Within("/api/members"));
    }
    if !matches!(*method, Method::GET | Method::HEAD) || !matches!(rest, "" | "/") {
        return crate::http::cannot(method, &format!("/api/members{rest}"));
    }
    let rows = db.prepare("SELECT server_user_id, nickname, last_seen, is_active FROM users").and_then(|mut st| {
        st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<i64>>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()
    });
    let rows = match rows {
        Ok(r) => r,
        Err(e) => return failed(e),
    };
    // `fromIso`: empty is the epoch, and text a Date can't read goes out as null.
    let seen = |s: Option<String>| match s.filter(|s| !s.is_empty()) {
        None => json!(crate::time::iso(0)),
        Some(s) => crate::time::parse_iso(&s).map_or(Value::Null, |ms| json!(crate::time::iso(ms))),
    };
    let items: Vec<Value> = rows.into_iter().filter(|r| r.3.is_some_and(|a| a != 0)).map(|(id, nick, last, _)| json!({ "serverUserId": id, "nickname": nick, "lastSeen": seen(last) })).collect();
    json(StatusCode::OK, &json!({ "items": items }))
}

/// `GET /api/messages/:conversationId`: a page of the conversation's top level, after the same
/// access check as the socket.
pub(crate) fn messages(state: &State, auth: Option<&str>, host: &str, method: &Method, rest: &str, query: Option<&str>) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let db = db.lock().unwrap();
    let p = match crate::api::bearer(state, &db, auth, host) {
        Ok(p) => p,
        Err(res) => return crate::metrics::mark(res, crate::metrics::Counted::Within("/api/messages")),
    };
    let id = rest.strip_prefix('/').map(|r| r.strip_suffix('/').unwrap_or(r)).filter(|id| !id.is_empty() && !id.contains('/'));
    let (true, Some(id)) = (matches!(*method, Method::GET | Method::HEAD), id) else { return crate::http::cannot(method, &format!("/api/messages{rest}")) };
    let id = crate::http::percent_decode(id);
    let q = crate::uploads::query(query);
    let truthy = |k: &str| q.get(k).map(|v| v.as_deref().is_none_or(|v| !v.is_empty()));
    let limit = match truthy("limit") {
        // `Math.min` keeps a NaN, where `f64::min` would drop it.
        Some(true) => {
            let n = q["limit"].as_deref().map_or(f64::NAN, number);
            if n.is_nan() { n } else { n.min(200.0) }
        }
        _ => 50.0,
    };
    let before = match truthy("before") {
        Some(true) => Some(q["before"].as_deref().and_then(crate::time::parse_iso)),
        _ => None,
    };
    match crate::chat::conversation_access(&db, &id, &p.server_user_id) {
        Err(e) => return failed(e),
        Ok(Err(refusal)) => {
            let status = match refusal["error"].as_str() {
                Some("unauthenticated") => StatusCode::UNAUTHORIZED,
                Some("unavailable") => StatusCode::SERVICE_UNAVAILABLE,
                _ => StatusCode::NOT_FOUND,
            };
            return json(status, &json!({ "error": refusal["error"], "message": refusal["message"] }));
        }
        Ok(Ok(_)) => {}
    }
    let before = match before {
        Some(None) => return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Invalid time value" })),
        Some(Some(ms)) => Some(crate::time::iso(ms)),
        None => None,
    };
    // SQLite refuses a LIMIT that isn't a whole number, as it does when TS binds one.
    if !limit.is_finite() || limit.fract() != 0.0 {
        return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ERR_SQLITE_ERROR", "message": "datatype mismatch" }));
    }
    match crate::db::messages::list_messages(&db, &id, limit as i64, before.as_deref()) {
        Ok(items) => json(StatusCode::OK, &json!({ "items": items })),
        Err(e) => failed(e),
    }
}
