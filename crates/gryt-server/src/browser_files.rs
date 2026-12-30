use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hyper::body::Incoming;
use hyper::{Request, StatusCode};
use serde_json::json;

use crate::http::{Res, State, json};
use crate::upload_post::{Form, error, read_form, unread};

const KEPT: Duration = Duration::from_secs(600);
const MAX_WAITING: usize = 20;
const MAX_WAITING_BYTES: u64 = 200 * 1024 * 1024;
const MAX_FILE: i64 = 100 * 1024 * 1024;
const MAX_TOTAL: u64 = 512 * 1024 * 1024;

struct Waiting {
    from: String,
    to: String,
    form: Form,
    size: u64,
    at: Instant,
}

#[derive(Default)]
pub(crate) struct Handoffs(std::sync::Mutex<HashMap<String, Waiting>>);

impl Handoffs {
    fn sweep(&self, now: Instant) {
        self.0.lock().unwrap().retain(|_, o| now.saturating_duration_since(o.at) < KEPT);
    }

    fn keep(&self, id: String, w: Waiting) -> bool {
        let size = w.size;
        let mut all = self.0.lock().unwrap();
        all.retain(|_, o| w.at.saturating_duration_since(o.at) < KEPT);
        let bytes = |mine: bool| all.values().filter(|o| !mine || o.from == w.from).map(|o| o.size).sum::<u64>();
        let held = bytes(false);
        if bytes(true) + size > MAX_WAITING_BYTES || all.values().filter(|o| o.from == w.from).count() >= MAX_WAITING || held + size > MAX_TOTAL {
            return false;
        }
        all.insert(id, w);
        true
    }

    fn take(&self, id: &str, who: &str, now: Instant) -> Option<Form> {
        let mut all = self.0.lock().unwrap();
        all.retain(|_, o| now.saturating_duration_since(o.at) < KEPT);
        all.get(id).filter(|w| w.to == who)?;
        all.remove(id).map(|w| w.form)
    }
}

fn member(state: &State, auth: Option<&str>, host: &str, upload: bool) -> Result<(String, i64), Res> {
    let Some(db) = &state.db else { return Err(error(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "Unavailable")) };
    let db = db.lock().unwrap();
    let p = crate::api::bearer(state, &db, auth, host)?;
    if upload {
        crate::api::may(&db, &p, "attach_files")?;
    }
    let set = crate::db::members::server_config(&db).ok().flatten().and_then(|c| c.upload_max_bytes).filter(|m| *m > 0);
    Ok((p.server_user_id, set.unwrap_or(MAX_FILE).min(MAX_FILE)))
}

fn auth_of(req: &Request<Incoming>) -> Option<String> {
    req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(String::from)
}

pub(crate) async fn post(state: Arc<State>, req: Request<Incoming>, host: String) -> Res {
    let to = crate::uploads::query(req.uri().query()).get("to").cloned().flatten().filter(|t| !t.is_empty());
    let (from, max) = match member(&state, auth_of(&req).as_deref(), &host, true) {
        Ok(m) => m,
        Err(res) => return unread(req, res),
    };
    if !state.browser.may_use(&from) {
        return unread(req, error(StatusCode::FORBIDDEN, "forbidden", "You can't use the browser right now."));
    }
    let Some(to) = to else { return unread(req, error(StatusCode::BAD_REQUEST, "invalid_request", "Who is the file for?")) };
    let form = match read_form(req, max).await {
        Ok(f) => f,
        Err(res) => return res,
    };
    let Some(size) = form.file().map(|f| f.size) else { return error(StatusCode::BAD_REQUEST, "invalid_file", "file is required") };
    let id = crate::db::members::random_uuid();
    if !state.browser_files.keep(id.clone(), Waiting { from, to, form, size, at: Instant::now() }) {
        return error(StatusCode::TOO_MANY_REQUESTS, "too_many_files", "Too many files are waiting. Try again in a few minutes.");
    }
    tokio::spawn(async move {
        tokio::time::sleep(KEPT).await;
        state.browser_files.sweep(Instant::now());
    });
    json(StatusCode::OK, &json!({ "fileId": id }))
}

pub(crate) fn get(state: &State, req: &Request<Incoming>, id: &str, host: &str) -> Res {
    let who = match member(state, auth_of(req).as_deref(), host, false) {
        Ok((who, _)) => who,
        Err(res) => return res,
    };
    let gone = || error(StatusCode::NOT_FOUND, "not_found", "File not found");
    let Some(form) = state.browser_files.take(id, &who, Instant::now()) else { return gone() };
    let Some(file) = form.file() else { return gone() };
    let Some(mut res) = crate::uploads::served(&file.path, None) else { return gone() };
    res.headers_mut().insert("content-type", "application/octet-stream".parse().expect("a plain header"));
    res.headers_mut().insert("cache-control", "no-store".parse().expect("a plain header"));
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(from: &str, to: &str, size: u64, at: Instant) -> Waiting {
        Waiting { from: from.into(), to: to.into(), form: Form::default(), size, at }
    }

    #[test]
    fn a_file_is_handed_over_once_and_only_to_its_browser() {
        let (h, t) = (Handoffs::default(), Instant::now());
        assert!(h.keep("a".into(), waiting("mia", "host", 1, t)));
        assert!(h.take("a", "leo", t).is_none());
        assert!(h.take("a", "host", t).is_some());
        assert!(h.take("a", "host", t).is_none());
    }

    #[test]
    fn a_file_nobody_fetched_is_dropped() {
        let (h, t) = (Handoffs::default(), Instant::now());
        h.keep("a".into(), waiting("mia", "host", 1, t));
        assert!(h.take("a", "host", t + KEPT).is_none());
        assert!(h.0.lock().unwrap().is_empty());
    }

    #[test]
    fn one_member_cannot_fill_the_disk() {
        let (h, t) = (Handoffs::default(), Instant::now());
        for i in 0..MAX_WAITING {
            assert!(h.keep(i.to_string(), waiting("mia", "host", 1, t)));
        }
        assert!(!h.keep("more".into(), waiting("mia", "host", 1, t)));
        assert!(h.keep("most".into(), waiting("leo", "host", MAX_WAITING_BYTES, t)));
        assert!(!h.keep("big".into(), waiting("leo", "host", 1, t)));
        assert!(h.keep("other".into(), waiting("ida", "host", MAX_WAITING_BYTES, t)));
        assert!(!h.keep("full".into(), waiting("tor", "host", MAX_WAITING_BYTES, t)));
    }
}
