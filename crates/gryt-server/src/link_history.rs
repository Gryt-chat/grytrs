use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::{Method, Request, Response, StatusCode};
use serde_json::{Value, json};

use crate::http::{Res, State, full, json};

const MIB: usize = 1024 * 1024;
const CHUNK_MAX: usize = 2 * MIB + 4096;
const USER_MAX: usize = 256 * MIB;
const TRANSFERS_PER_USER: usize = 2;
const SLOTS: f64 = 4096.0;
const TTL: Duration = Duration::from_secs(3600);
const BUCKET: &str = "link-history";

struct Transfer {
    owner: String,
    slots: HashMap<u32, usize>,
    bytes: usize,
    expires: Instant,
}

static TRANSFERS: Mutex<Option<HashMap<String, Transfer>>> = Mutex::new(None);

fn path(state: &State, id: &str, n: u32) -> std::path::PathBuf {
    state.cfg.data_dir.join(BUCKET).join(id).join(n.to_string())
}

pub(crate) fn clear_on_start(state: &State) {
    let _ = std::fs::remove_dir_all(state.cfg.data_dir.join(BUCKET));
}

fn sweep(state: &State, all: &mut HashMap<String, Transfer>) {
    let now = Instant::now();
    let gone: Vec<String> = all.iter().filter(|(_, t)| t.expires <= now).map(|(id, _)| id.clone()).collect();
    for id in gone {
        drop_transfer(state, all, &id);
    }
}

fn drop_transfer(state: &State, all: &mut HashMap<String, Transfer>, id: &str) {
    if let Some(t) = all.remove(id) {
        for n in t.slots.keys() {
            let _ = std::fs::remove_file(path(state, id, *n));
        }
    }
}

fn make_room(all: &HashMap<String, Transfer>, keep: &str, adding: usize, max: usize) -> Option<Vec<String>> {
    let mut total: usize = all.values().map(|t| t.bytes).sum::<usize>() + adding;
    let mut oldest: Vec<(&String, &Transfer)> = all.iter().filter(|(id, _)| id.as_str() != keep).collect();
    oldest.sort_by_key(|(_, t)| t.expires);
    let mut evict = Vec::new();
    for (id, t) in oldest {
        if total <= max {
            break;
        }
        total -= t.bytes;
        evict.push(id.clone());
    }
    (total <= max).then_some(evict)
}

fn valid_id(id: &str) -> bool {
    (22..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn slot(raw: &str) -> Option<u32> {
    let n = crate::polls::js_number(&Value::String(raw.into()));
    (n.fract() == 0.0 && (0.0..SLOTS).contains(&n)).then_some(n as u32)
}

fn error(code: &str) -> Res {
    let status = match code {
        "not_found" => StatusCode::NOT_FOUND,
        "too_large" => StatusCode::PAYLOAD_TOO_LARGE,
        "too_many" => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_REQUEST,
    };
    json(status, &json!({ "error": code }))
}

fn empty(status: StatusCode) -> Res {
    let mut r = Response::new(full(Bytes::new()));
    *r.status_mut() = status;
    r
}

fn put(state: &State, owner: &str, id: &str, n: Option<u32>, body: &[u8]) -> Result<(), &'static str> {
    let (true, Some(n)) = (valid_id(id), n) else { return Err("bad_request") };
    if body.is_empty() || body.len() > CHUNK_MAX {
        return Err("too_large");
    }
    let mut lock = TRANSFERS.lock().unwrap();
    let all = lock.get_or_insert_default();
    sweep(state, all);
    if all.get(id).is_some_and(|t| t.owner != owner) {
        return Err("not_found");
    }
    let held: Vec<&Transfer> = all.values().filter(|t| t.owner == owner).collect();
    if !all.contains_key(id) && held.len() >= TRANSFERS_PER_USER {
        return Err("too_many");
    }
    let previous = all.get(id).and_then(|t| t.slots.get(&n).copied()).unwrap_or(0);
    let total = held.iter().map(|t| t.bytes).sum::<usize>() - previous + body.len();
    if total > USER_MAX {
        return Err("too_large");
    }
    let server_max = state.cfg.link_history_max_mb.saturating_mul(MIB);
    let Some(evict) = make_room(all, id, body.len().saturating_sub(previous), server_max) else { return Err("too_large") };
    for old in evict {
        drop_transfer(state, all, &old);
    }
    let file = path(state, id, n);
    std::fs::create_dir_all(file.parent().expect("a chunk has a folder")).and_then(|()| std::fs::write(&file, body)).map_err(|_| "write_failed")?;
    let t = all.entry(id.into()).or_insert_with(|| Transfer { owner: owner.into(), slots: HashMap::new(), bytes: 0, expires: Instant::now() + TTL });
    t.slots.insert(n, body.len());
    t.bytes = t.bytes + body.len() - previous;
    Ok(())
}

pub(crate) async fn route(state: &State, req: Request<Incoming>, rest: &str) -> Res {
    let (parts, body) = req.into_parts();
    let header = |k: &str| parts.headers.get(k).and_then(|v| v.to_str().ok());
    let host = header("host").unwrap_or("unknown").to_string();
    let guard = |r: Res| crate::metrics::mark(r, crate::metrics::Counted::Within("/api/link-history"));
    let owner = {
        let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
        let db = db.lock().unwrap();
        let p = match crate::api::bearer(state, &db, header("authorization"), &host) {
            Ok(p) => p,
            Err(res) => return guard(res),
        };
        if p.server_user_id.is_empty() {
            return guard(json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required" })));
        }
        if crate::storage::disabled() {
            return guard(json(StatusCode::SERVICE_UNAVAILABLE, &json!({ "error": "s3_disabled", "message": "File uploads are turned off on this server. Let whoever runs it know if you need them." })));
        }
        if crate::db::members::server_config(&db).ok().flatten().is_some_and(|c| !c.link_history_enabled) {
            return guard(json(StatusCode::FORBIDDEN, &json!({ "error": "link_history_off" })));
        }
        p.server_user_id
    };
    let segments: Vec<String> = rest.trim_start_matches('/').trim_end_matches('/').split('/').filter(|s| !s.is_empty()).map(crate::http::percent_decode).collect();
    let cannot = || crate::http::cannot(&parts.method, &format!("/api/link-history{rest}"));
    match (&parts.method, segments.as_slice()) {
        (&Method::PUT, [id, n]) => {
            let bytes = match crate::json_body::read_raw(&parts.headers, body, CHUNK_MAX).await {
                Ok(b) => b,
                Err(res) => return res,
            };
            match put(state, &owner, id, slot(n), &bytes) {
                Ok(()) => empty(StatusCode::NO_CONTENT),
                Err("write_failed") => json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": "Internal Server Error" })),
                Err(code) => error(code),
            }
        }
        (&Method::GET | &Method::HEAD, [id, n]) => {
            let found = {
                let mut lock = TRANSFERS.lock().unwrap();
                let all = lock.get_or_insert_default();
                sweep(state, all);
                slot(n).filter(|n| all.get(id).is_some_and(|t| t.owner == owner && t.slots.contains_key(n)))
            };
            let Some(n) = found else { return error("not_found") };
            match std::fs::read(path(state, id, n)) {
                Ok(b) => {
                    let tag = crate::http::etag(&b);
                    let len = b.len();
                    let mut r = Response::new(full(Bytes::from(b)));
                    r.headers_mut().insert("content-type", HeaderValue::from_static("application/octet-stream"));
                    r.headers_mut().insert("content-length", HeaderValue::from(len));
                    r.headers_mut().insert("etag", HeaderValue::from_str(&tag).expect("base64 and hex"));
                    r
                }
                Err(e) => json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "ENOENT", "message": e.to_string() })),
            }
        }
        (&Method::DELETE, [id, n]) => {
            let mut lock = TRANSFERS.lock().unwrap();
            let all = lock.get_or_insert_default();
            let size = slot(n).and_then(|n| all.get_mut(id.as_str()).filter(|t| t.owner == owner).and_then(|t| t.slots.remove(&n).map(|s| (t, n, s))));
            match size {
                Some((t, n, s)) => {
                    t.bytes -= s;
                    let _ = std::fs::remove_file(path(state, id, n));
                    empty(StatusCode::NO_CONTENT)
                }
                None => empty(StatusCode::NOT_FOUND),
            }
        }
        (&Method::DELETE, [id]) => {
            let mut lock = TRANSFERS.lock().unwrap();
            let all = lock.get_or_insert_default();
            if all.get(id.as_str()).is_none_or(|t| t.owner != owner) {
                return empty(StatusCode::NOT_FOUND);
            }
            drop_transfer(state, all, id);
            empty(StatusCode::NO_CONTENT)
        }
        _ => cannot(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer(bytes: usize, secs: u64) -> Transfer {
        Transfer { owner: "u".into(), slots: HashMap::new(), bytes, expires: Instant::now() + Duration::from_secs(secs) }
    }

    #[test]
    fn a_full_server_drops_the_oldest_transfers_first() {
        let all: HashMap<String, Transfer> = [("old".to_string(), transfer(40, 10)), ("new".to_string(), transfer(40, 20)), ("mine".to_string(), transfer(10, 5))].into_iter().collect();
        assert_eq!(make_room(&all, "mine", 5, 100), Some(vec![]));
        assert_eq!(make_room(&all, "mine", 20, 100), Some(vec!["old".to_string()]));
        assert_eq!(make_room(&all, "mine", 60, 100), Some(vec!["old".to_string(), "new".to_string()]));
        assert_eq!(make_room(&all, "mine", 95, 100), None);
    }
}
