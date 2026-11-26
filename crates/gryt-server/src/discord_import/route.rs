//! `routes/discordImport.ts`: `/api/imports/discord`, for the server's owner only.

use std::sync::Arc;

use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use serde_json::{Value, json};

use super::{folder, run, store};
use crate::http::{Res, State, json};

pub(crate) async fn route(state: &Arc<State>, req: Request<Incoming>, rest: &str) -> Res {
    let (parts, body) = req.into_parts();
    let segments: Vec<String> = rest.trim_matches('/').split('/').filter(|s| !s.is_empty()).map(crate::http::percent_decode).collect();
    // The app's JSON parser runs before the router's checks, and those before any route matches.
    let payload = if !matches!(parts.method, Method::GET | Method::HEAD) {
        match crate::json_body::read(&parts.headers, body, 2 * 1024 * 1024).await {
            Ok(v) => v,
            Err(res) => return crate::metrics::mark(res, crate::metrics::Counted::Not),
        }
    } else {
        Value::Null
    };
    let header = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok());
    let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
    let guard = |r: Res| crate::metrics::mark(r, crate::metrics::Counted::Within("/api/imports/discord"));
    let owner = {
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, header("authorization"), header("host").unwrap_or("unknown")) {
            Ok(p) => p,
            Err(res) => return guard(res),
        };
        if p.server_user_id.is_empty() {
            return guard(json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required" })));
        }
        // The owner only, never a permission: an import writes as other people.
        if !crate::permissions::effective_standing(&db, &p.server_user_id, Some(&p.gryt_user_id)).is_owner {
            return guard(json(StatusCode::FORBIDDEN, &json!({ "error": "forbidden", "message": "Only the server's owner can import from Discord." })));
        }
        p.server_user_id
    };
    let failed = |e: rusqlite::Error| {
        eprintln!("[DiscordImport] {e}");
        json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" }))
    };
    match (&parts.method, segments.as_slice()) {
        (&Method::GET, [f]) if f == "folders" => {
            let mut folders: Vec<String> = std::fs::read_dir(folder::imports_dir(&state.cfg.data_dir))
                .map(|d| d.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            folders.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            json(StatusCode::OK, &json!({ "folders": folders }))
        }
        (&Method::GET, []) => match store::list(&db.lock().unwrap()) {
            Ok(list) => json(StatusCode::OK, &json!({ "imports": list.iter().map(store::Record::view).collect::<Vec<_>>() })),
            Err(e) => failed(e),
        },
        (&Method::GET, [id]) => match store::get(&db.lock().unwrap(), id) {
            Ok(Some(r)) => json(StatusCode::OK, &r.view()),
            Ok(None) => json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })),
            Err(e) => failed(e),
        },
        (&Method::POST, []) => {
            let Some(name) = payload.get("folder").and_then(Value::as_str).filter(|f| folder::resolve(&state.cfg.data_dir, f).is_some()) else {
                return json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_folder", "message": "Put the export in a folder under DATA_DIR/imports on the server, then pass that folder's name." }));
            };
            let id = crate::db::members::random_uuid();
            let created = {
                let db = db.lock().unwrap();
                store::create(&db, &id, name, &owner).and_then(|()| store::get(&db, &id))
            };
            match created {
                Ok(Some(r)) => {
                    run::kick(state);
                    json(StatusCode::ACCEPTED, &r.view())
                }
                _ => json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "import_failed", "message": "The import couldn't be started." })),
            }
        }
        _ => crate::http::cannot(&parts.method, &format!("/api/imports/discord{rest}")),
    }
}
