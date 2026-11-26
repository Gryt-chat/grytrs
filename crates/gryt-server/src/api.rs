//! The middleware the REST routes share: `httpRateLimit`, `requireBearerToken` and
//! `ensurePermission`. Each gives the refusal to send, or lets the request through.

use hyper::StatusCode;
use hyper::header::HeaderValue;
use rusqlite::Connection;
use serde_json::json;

use crate::auth::tokens::TokenPayload;
use crate::http::{Res, State, json};
use crate::rate::Rule;

const fn per_minute(limit: usize, ban_ms: Option<i64>) -> Rule {
    Rule { limit, window_ms: 60_000, ban_ms, score_per_action: 0.0, max_score: 0.0, score_decay_ms: 0 }
}

/// Chat files. A Discord import sends hundreds in one go, and each is capped by size.
pub(crate) const CHAT_UPLOAD: Rule = per_minute(300, Some(30_000));
pub(crate) const LINK_HISTORY: Rule = per_minute(300, Some(30_000));
/// No ban: a ban is what took the emoji list down with the writes.
pub(crate) const EMOJI_WRITE: Rule = per_minute(150, None);
pub(crate) const FILE: Rule = per_minute(240, None);
pub(crate) const PUBLIC: Rule = per_minute(60, None);
pub(crate) const API: Rule = per_minute(240, None);
/// Writing bytes to disk, which costs storage rather than only time.
/// Each call turns one request into an outbound one.
pub(crate) const OUTBOUND: Rule = per_minute(20, Some(60_000));
pub(crate) const UPLOAD: Rule = per_minute(30, Some(30_000));

/// Keyed on address alone: most routes are reachable without a token.
pub(crate) fn limited(state: &State, ip: &str, event: &str, rule: &Rule) -> Option<Res> {
    let v = crate::rate::check_as(state, event, None, Some(ip), rule);
    if v.allowed {
        return None;
    }
    let ms = v.retry_after_ms.unwrap_or(0);
    let mut res = json(StatusCode::TOO_MANY_REQUESTS, &json!({ "error": "rate_limited", "message": "Too many requests. Try again shortly.", "retryAfterMs": ms }));
    let secs = ((ms as f64 / 1000.0).ceil() as i64).max(1);
    res.headers_mut().insert("retry-after", HeaderValue::from(secs));
    Some(res)
}

fn refuse(status: StatusCode, error: &str, message: &str) -> Res {
    json(status, &json!({ "error": error, "message": message }))
}

/// `requireBearerToken`. A stale server token version lets the request through when the
/// config can't be read; the ban and membership check refuses instead.
pub(crate) fn bearer(state: &State, db: &Connection, header: Option<&str>, host: &str) -> Result<TokenPayload, Res> {
    let Some(h) = header.filter(|h| !h.is_empty()) else { return Err(refuse(StatusCode::UNAUTHORIZED, "auth_required", "Missing Authorization header.")) };
    let Some(token) = crate::http::bearer(Some(h)) else { return Err(refuse(StatusCode::UNAUTHORIZED, "auth_required", "Invalid Authorization header format.")) };
    let now = crate::time::now_ms();
    let Some(p) = crate::auth::tokens::verify_access_token(token, &state.cfg.jwt_secret, now / 1000, false) else {
        return Err(refuse(StatusCode::UNAUTHORIZED, "token_invalid", "Invalid or expired access token."));
    };
    if p.server_host != host {
        return Err(refuse(StatusCode::FORBIDDEN, "forbidden", "Token not valid for this server."));
    }
    if let Ok(cfg) = crate::db::members::server_config(db)
        && p.token_version != cfg.map_or(0, |c| c.token_version)
    {
        return Err(refuse(StatusCode::UNAUTHORIZED, "token_stale", "Session stale. Please rejoin the server."));
    }
    match crate::db::members::check_session(db, &p.gryt_user_id, &p.server_user_id, now) {
        Ok(Ok(u)) if p.user_token_version.unwrap_or(0) != u.token_version => Err(refuse(StatusCode::UNAUTHORIZED, "token_revoked", "Session ended. Please sign in again.")),
        Ok(Ok(_)) => Ok(p),
        Ok(Err((code, message))) => Err(refuse(StatusCode::FORBIDDEN, code, message)),
        Err(_) => Err(refuse(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "Could not verify membership.")),
    }
}

/// `ensurePermission`: names the permission rather than a role, since roles are editable.
pub(crate) fn may(db: &Connection, p: &TokenPayload, permission: &str) -> Result<(), Res> {
    if p.server_user_id.is_empty() {
        return Err(json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required" })));
    }
    if crate::permissions::effective_standing(db, &p.server_user_id, Some(&p.gryt_user_id)).has(permission) {
        return Ok(());
    }
    Err(json(StatusCode::FORBIDDEN, &json!({ "error": "forbidden", "message": format!("You do not have permission to do that ({permission})."), "permission": permission })))
}
