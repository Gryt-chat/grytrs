//! `routes/management.ts` on its own listener: settings and usage for whoever runs the box,
//! started only when `GRYT_ADMIN_TOKEN` is set. shortcut: a refused body's page names the status,
//! as Express's does in production; in development Express prints the stack there instead.

use std::convert::Infallible;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rusqlite::Connection;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::http::{Res, State, json};

fn token() -> Option<String> {
    std::env::var("GRYT_ADMIN_TOKEN").ok().map(|t| crate::js::trim(&t).to_string()).filter(|t| !t.is_empty())
}

/// `requireAdminToken`: digests, so the comparison takes the same time whatever the length.
fn refused(header: Option<&str>, expected: &str) -> Option<Res> {
    let presented = header.and_then(|h| {
        let (scheme, rest) = h.split_at_checked(6)?;
        let rest = rest.strip_prefix(|c: char| crate::js::is_space(c))?;
        (scheme.eq_ignore_ascii_case("bearer") && !rest.is_empty()).then(|| crate::js::trim(rest))
    });
    let Some(presented) = presented.filter(|p| !p.is_empty()) else {
        return Some(json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required", "message": "Missing or malformed Authorization header." })));
    };
    let (a, b) = (Sha256::digest(presented.as_bytes()), Sha256::digest(expected.as_bytes()));
    let same = a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0;
    (!same).then(|| json(StatusCode::UNAUTHORIZED, &json!({ "error": "token_invalid", "message": "Invalid management token." })))
}

/// `usageNumbers`: stored bytes by what they were for, members, and messages a day for 30 days.
fn usage(state: &State, db: &Connection) -> rusqlite::Result<Value> {
    let since = crate::time::iso(crate::time::now_ms() - 30 * 24 * 60 * 60 * 1000);
    let mut by_kind = Map::new();
    let mut total = 0;
    let mut kinds = db.prepare(
        "SELECT CASE WHEN instr(s3_key, '/') > 0 THEN substr(s3_key, 1, instr(s3_key, '/') - 1) ELSE 'other' END AS kind, COALESCE(SUM(size), 0) AS bytes
           FROM files WHERE deleted_at IS NULL GROUP BY kind",
    )?;
    for row in kinds.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (kind, bytes) = row?;
        total += bytes;
        by_kind.insert(kind, bytes.into());
    }
    let (members, active): (i64, i64) =
        db.query_row("SELECT COUNT(*), COALESCE(SUM(CASE WHEN last_seen >= ? THEN 1 ELSE 0 END), 0) FROM users WHERE is_active = 1", [&since], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let days: Vec<Value> = db
        .prepare("SELECT substr(created_at, 1, 10) AS day, COUNT(*) FROM messages WHERE created_at >= ? GROUP BY day ORDER BY day")?
        .query_map([&since], |r| Ok(json!({ "day": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)? })))?
        .collect::<rusqlite::Result<_>>()?;
    let mut people: Vec<String> = Vec::new();
    for (id, c) in state.clients.lock().unwrap().iter() {
        let who = c.server_user_id.clone().unwrap_or_else(|| id.clone());
        if c.voice.has_joined_channel && !people.contains(&who) {
            people.push(who);
        }
    }
    Ok(json!({
        "storageBytes": { "total": total, "byKind": by_kind, "limit": crate::storage_admin::plan_storage_bytes() },
        "members": { "total": members, "active30d": active },
        "messagesPerDay": days,
        "voiceUsers": people.len(),
    }))
}

fn settings(state: &State, db: &Connection) -> rusqlite::Result<Option<Value>> {
    let server_id = std::env::var("SERVER_ID").unwrap_or_default();
    Ok(crate::settings::read_view_as(state, db, &server_id, false)?.map(Value::Object))
}

async fn handle(state: &Arc<State>, req: Request<Incoming>, expected: &str) -> Res {
    let path = req.uri().path().to_string();
    let Some(rest) = crate::http::mounted(&path, "/management").map(|r| r.trim_end_matches('/').to_string()) else {
        return crate::http::cannot(req.method(), &path);
    };
    let (parts, body) = req.into_parts();
    // This app has no JSON error handler, so a refused body gets Express's own page.
    let body = match crate::json_body::read(&parts.headers, body, 64 * 1024).await {
        Ok(v) => v,
        Err(res) => return crate::http::error_page(&parts.method, res.status(), res.status().canonical_reason().unwrap_or("Error")),
    };
    if let Some(res) = refused(parts.headers.get("authorization").and_then(|v| v.to_str().ok()), expected) {
        return res;
    }
    let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
    let fail = |code: &str, message: &str, e: rusqlite::Error| {
        eprintln!("management: {code} {e}");
        json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": code, "message": message }))
    };
    match (&parts.method, rest.to_lowercase().as_str()) {
        (&Method::GET | &Method::HEAD, "/settings") => {
            let db = db.lock().unwrap();
            let read = crate::db::members::create_server_config_if_not_exists(&db, crate::time::now_ms()).and_then(|_| settings(state, &db));
            match read {
                Ok(Some(v)) => json(StatusCode::OK, &v),
                Ok(None) => fail("settings_read_failed", "Could not read settings.", rusqlite::Error::QueryReturnedNoRows),
                Err(e) => fail("settings_read_failed", "Could not read settings.", e),
            }
        }
        (&Method::PATCH, "/settings") => {
            let patch = if body.is_object() { body } else { json!({}) };
            let applied = crate::settings::apply(&db.lock().unwrap(), &patch, None, "management");
            if let Err(e) = applied {
                return fail("settings_update_failed", "Could not update settings.", e);
            }
            crate::details::broadcast_ui_update(state);
            match settings(state, &db.lock().unwrap()) {
                Ok(Some(v)) => json(StatusCode::OK, &v),
                Ok(None) => fail("settings_update_failed", "Could not update settings.", rusqlite::Error::QueryReturnedNoRows),
                Err(e) => fail("settings_update_failed", "Could not update settings.", e),
            }
        }
        (&Method::GET | &Method::HEAD, "/usage") => match usage(state, &db.lock().unwrap()) {
            Ok(v) => json(StatusCode::OK, &v),
            Err(e) => fail("usage_read_failed", "Could not read usage.", e),
        },
        (&Method::GET | &Method::HEAD, "/health") => json(StatusCode::OK, &json!({ "ok": true })),
        _ => crate::http::cannot(&parts.method, &path),
    }
}

/// Its own listener, because the main port binds to `HOST`. Publish it to loopback only.
pub(crate) fn start(state: &Arc<State>) {
    let Some(expected) = token() else { return };
    let port: u16 = std::env::var("GRYT_ADMIN_PORT").ok().filter(|p| !p.is_empty()).and_then(|p| p.parse().ok()).unwrap_or(5099);
    let state = state.clone();
    tokio::spawn(async move {
        let listener = match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
            Ok(l) => l,
            Err(e) => return eprintln!("Management API could not listen on {port}: {e}"),
        };
        eprintln!("Management API listening on {port} (publish it to 127.0.0.1 only)");
        let expected: Arc<str> = expected.into();
        while let Ok((stream, _)) = listener.accept().await {
            let (state, expected) = (state.clone(), expected.clone());
            tokio::spawn(async move {
                let svc = service_fn(move |req| {
                    let (state, expected) = (state.clone(), expected.clone());
                    async move { Ok::<_, Infallible>(crate::http::with_validators(req, |req| async move { handle(&state, req, &expected).await }).await) }
                });
                let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), svc).await;
            });
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_token_is_read_as_express_does() {
        let ok = |h: &str| super::refused(Some(h), "s3cret").is_none();
        assert!(ok("Bearer s3cret") && ok("bearer   s3cret  ") && ok("BEARER\ts3cret"));
        assert!(!ok("Bearer s3cre") && !ok("Bearers3cret") && !ok("Basic s3cret") && !ok("Bearer "));
        assert!(super::refused(None, "s3cret").is_some());
    }
}
