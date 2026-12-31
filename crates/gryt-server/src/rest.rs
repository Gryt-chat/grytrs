use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::http::{Res, State, json};

fn failed(e: rusqlite::Error) -> Res {
    eprintln!("{e}");
    json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ERR_SQLITE_ERROR", "message": e.to_string() }))
}

fn number(s: &str) -> f64 {
    match crate::js::trim(s) {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => crate::polls::js_number(&Value::String(s.into())),
    }
}

pub(crate) fn members(state: &State, auth: Option<&str>, host: &str, method: &Method, rest: &str) -> Res {
    let Some(db) = &state.db else { return failed(rusqlite::Error::InvalidQuery) };
    let db = db.lock().unwrap();
    let p = match crate::api::bearer(state, &db, auth, host) {
        Ok(p) => p,
        Err(res) => return crate::metrics::mark(res, crate::metrics::Counted::Within("/api/members")),
    };
    if !matches!(*method, Method::GET | Method::HEAD) || !matches!(rest, "" | "/") {
        return crate::http::cannot(method, &format!("/api/members{rest}"));
    }
    if let Err(res) = crate::api::may(&db, &p, "view_members") {
        return res;
    }
    let rows = db.prepare("SELECT server_user_id, nickname, last_seen, is_active FROM users").and_then(|mut st| {
        st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<i64>>(3)?)))?.collect::<rusqlite::Result<Vec<_>>>()
    });
    let rows = match rows {
        Ok(r) => r,
        Err(e) => return failed(e),
    };
    let seen = |s: Option<String>| match s.filter(|s| !s.is_empty()) {
        None => json!(crate::time::iso(0)),
        Some(s) => crate::time::parse_iso(&s).map_or(Value::Null, |ms| json!(crate::time::iso(ms))),
    };
    let items: Vec<Value> = rows.into_iter().filter(|r| r.3.is_some_and(|a| a != 0)).map(|(id, nick, last, _)| json!({ "serverUserId": id, "nickname": nick, "lastSeen": seen(last) })).collect();
    json(StatusCode::OK, &json!({ "items": items }))
}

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
        Some(true) => {
            let n = q["limit"].as_deref().map_or(f64::NAN, number);
            // SQLite reads a negative LIMIT as no limit; 1 matches chat:fetch.
            if n.is_nan() { n } else { n.clamp(1.0, 200.0) }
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
    match crate::send::voice_text(&db, &id) {
        Err(e) => return failed(e),
        Ok(Some(false)) => return json(StatusCode::FORBIDDEN, &json!({ "error": "text_disabled", "message": crate::send::VOICE_TEXT_OFF })),
        Ok(_) => {}
    }
    let before = match before {
        Some(None) => return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Invalid time value" })),
        Some(Some(ms)) => Some(crate::time::iso(ms)),
        None => None,
    };
    if !limit.is_finite() || limit.fract() != 0.0 {
        return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ERR_SQLITE_ERROR", "message": "datatype mismatch" }));
    }
    match crate::db::messages::list_messages(&db, &id, limit as i64, before.as_deref(), None, &Default::default()) {
        Ok(items) => {
            let now = crate::time::now_ms();
            let items: Vec<_> = items.into_iter().map(|m| crate::chat::poll_for_viewer(m, Some(&p.server_user_id), now)).collect();
            json(StatusCode::OK, &json!({ "items": items }))
        }
        Err(e) => failed(e),
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_limit_below_one_returns_one_message() {
        const HOST: &str = "127.0.0.1:5001";
        let dir = std::env::temp_dir().join(format!("gryt-server-rest-limit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let now = crate::time::now_ms();
        crate::db::members::create_server_config_if_not_exists(&db, now).unwrap();
        let sid = crate::db::members::upsert_user(&db, "acct-reader", "reader", None, now).unwrap().server_user_id;
        db.execute_batch("INSERT INTO conversations (conversation_id, kind, created_at) VALUES ('c1', 'dm', '2026-01-01T00:00:00.000Z')").unwrap();
        db.execute("INSERT INTO conversation_members (conversation_id, server_user_id, created_at) VALUES ('c1', ?, '2026-01-01T00:00:00.000Z')", [&sid]).unwrap();
        let cfg = crate::Config::from_map(&[("JWT_SECRET".to_string(), "s".repeat(64))].into_iter().collect());
        let state = crate::http::State::new(cfg, Some(db));
        for i in 0..5 {
            let row = [format!("m{i}"), sid.clone(), format!("2026-01-01T00:00:0{i}.000Z")];
            state.db.as_ref().unwrap().lock().unwrap().execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, created_at) VALUES ('c1', ?, ?, 'hi', ?)", row).unwrap();
            crate::message_cache::reset(&state);
        }
        let payload = crate::auth::tokens::TokenPayload { gryt_user_id: "acct-reader".into(), server_user_id: sid, nickname: "reader".into(), server_host: HOST.into(), token_version: 0, user_token_version: Some(0) };
        let auth = format!("Bearer {}", crate::auth::tokens::access_token(&payload, &state.cfg.jwt_secret, now / 1000));
        let items = async |q: &str| {
            let res = super::messages(&state, Some(&auth), HOST, &hyper::Method::GET, "/c1", Some(q));
            assert_eq!(res.status(), hyper::StatusCode::OK);
            let body = http_body_util::BodyExt::collect(res.into_body()).await.unwrap().to_bytes();
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["items"].as_array().unwrap().len()
        };
        assert_eq!(items("limit=2").await, 2);
        assert_eq!(items("limit=-1").await, 1);
        assert_eq!(items("limit=0").await, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
