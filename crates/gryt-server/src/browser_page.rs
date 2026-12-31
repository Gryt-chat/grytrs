use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use serde_json::json;

use crate::http::{Res, State, full, json};
use crate::upload_post::{error, unread};

const MAX_STEP: usize = 8 * 1024 * 1024;
const MAX_PICTURE: usize = 16 * 1024 * 1024;
const MAX_PICTURES: usize = 256 * 1024 * 1024;
const MAX_STEPS: usize = 400;
const WAIT: Duration = Duration::from_secs(20);
// Someone who asked this recently is still looking.
const LOOKING: Duration = Duration::from_secs(30);

// The shared browser's page on its way from the browser to the apps. It's never read here, and never written down.
#[derive(Default)]
pub(crate) struct Relay {
    inner: Mutex<Inner>,
    more: tokio::sync::Notify,
}

#[derive(Default)]
struct Inner {
    // Whose page this is, so what an old one still sends can't end up with a new one's people.
    room: String,
    last: u64,
    // The first is always a whole page.
    steps: VecDeque<(u64, Bytes)>,
    pictures: HashMap<String, Bytes>,
    order: VecDeque<String>,
    looked: Option<Instant>,
}

impl Inner {
    fn step(&mut self, room: &str, whole: bool, b: Bytes) -> bool {
        if b.is_empty() || self.room != room {
            return false;
        }
        if whole {
            self.steps.clear();
        }
        if !whole && (self.steps.is_empty() || self.steps.len() >= MAX_STEPS) {
            return false;
        }
        self.last += 1;
        self.steps.push_back((self.last, b));
        true
    }

    // The last step's number, then each step with its length in front. Someone who missed too much starts from the whole page.
    fn after(&self, seen: u64) -> Option<Bytes> {
        if self.last == seen || self.steps.is_empty() {
            return None;
        }
        let first = self.steps[0].0;
        let from = if seen >= first && seen < self.last { seen + 1 } else { first };
        let mut out = self.last.to_be_bytes().to_vec();
        for (_, b) in self.steps.iter().filter(|(n, _)| *n >= from) {
            out.extend_from_slice(&(b.len() as u32).to_be_bytes());
            out.extend_from_slice(b);
        }
        Some(out.into())
    }

    fn picture(&mut self, room: &str, id: &str, b: Bytes) -> bool {
        if self.room != room {
            return false;
        }
        if self.pictures.insert(id.into(), b).is_none() {
            self.order.push_back(id.into());
        }
        while self.pictures.values().map(Bytes::len).sum::<usize>() > MAX_PICTURES
            && let Some(old) = self.order.pop_front()
        {
            self.pictures.remove(&old);
        }
        true
    }
}

impl Relay {
    // A new room starts empty, and none at all forgets everything. The count goes on, so nobody takes a new page for an old one.
    pub(crate) fn settle(&self, room: Option<String>) {
        let mut i = self.inner.lock().unwrap();
        let room = room.unwrap_or_default();
        if i.room != room {
            *i = Inner { room, last: i.last + 1, ..Default::default() };
            self.more.notify_waiters();
        }
    }
}

fn plain(status: StatusCode, b: Bytes) -> Res {
    let mut res = Res::new(full(b));
    *res.status_mut() = status;
    for (k, v) in [("content-type", "application/octet-stream"), ("cache-control", "no-store")] {
        res.headers_mut().insert(k, v.parse().expect("a plain header"));
    }
    res
}

fn member(state: &State, req: &Request<Incoming>, host: &str) -> Result<String, Res> {
    let Some(db) = &state.db else { return Err(error(StatusCode::SERVICE_UNAVAILABLE, "unavailable", "Unavailable")) };
    let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok());
    crate::api::bearer(state, &db.lock().unwrap(), auth, host).map(|p| p.server_user_id)
}

pub(crate) async fn handle(state: &State, req: Request<Incoming>, host: &str, picture: &str) -> Res {
    use http_body_util::BodyExt;
    let who = match member(state, &req, host) {
        Ok(w) => w,
        Err(res) => return unread(req, res),
    };
    let query = crate::uploads::query(req.uri().query());
    let asked = |k: &str| query.get(k).cloned().flatten().unwrap_or_default();
    let relay = &state.browser_page;
    if !picture.is_empty() && (picture.len() != 64 || !picture.bytes().all(|b| b.is_ascii_hexdigit())) {
        return unread(req, error(StatusCode::NOT_FOUND, "not_found", "No such picture"));
    }
    if req.method() == Method::POST {
        if crate::browser::host_id(state).as_ref() != Some(&who) {
            return unread(req, error(StatusCode::FORBIDDEN, "forbidden", "Only the shared browser sends pages."));
        }
        let most = if picture.is_empty() { MAX_STEP } else { MAX_PICTURE };
        let Ok(body) = http_body_util::Limited::new(req.into_body(), most).collect().await else {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "too_big", "Too big");
        };
        let mut i = relay.inner.lock().unwrap();
        let took = if picture.is_empty() { i.step(&asked("room"), asked("whole") == "1", body.to_bytes()) } else { i.picture(&asked("room"), picture, body.to_bytes()) };
        let looking = i.looked.is_some_and(|at| at.elapsed() < LOOKING);
        drop(i);
        relay.more.notify_waiters();
        return json(StatusCode::OK, &json!({ "took": took, "looking": looking }));
    }
    let gone = || error(StatusCode::FORBIDDEN, "forbidden", "You're not in the shared browser.");
    if !state.browser.may_join(&who) {
        return gone();
    }
    let seen = asked("after").parse().unwrap_or(0);
    let until = tokio::time::Instant::now() + WAIT;
    loop {
        let more = relay.more.notified();
        tokio::pin!(more);
        // Listening starts before looking, or a step in between would be missed.
        more.as_mut().enable();
        {
            let mut i = relay.inner.lock().unwrap();
            i.looked = Some(Instant::now());
            // The page comes before its pictures, so those are waited for as well.
            if let Some(b) = if picture.is_empty() { i.after(seen) } else { i.pictures.get(picture).cloned() } {
                return plain(StatusCode::OK, b);
            }
        }
        if tokio::time::timeout_at(until, more).await.is_err() {
            return plain(StatusCode::NO_CONTENT, Bytes::new());
        }
        // The wait can be long enough to be taken out of the browser.
        if !state.browser.may_join(&who) {
            return gone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(b: Option<Bytes>) -> Vec<String> {
        let (mut b, mut out) = (b.unwrap_or_default(), vec![]);
        let _ = b.split_to(b.len().min(8));
        while !b.is_empty() {
            let n = u32::from_be_bytes(b.split_to(4)[..].try_into().unwrap()) as usize;
            out.push(String::from_utf8(b.split_to(n).to_vec()).unwrap());
        }
        out
    }

    #[test]
    fn everyone_gets_what_they_havent_seen() {
        let mut i = Inner { room: "public".into(), ..Default::default() };
        assert!(!i.step("public", false, "b".into()), "there's no page to change yet");
        assert!(i.step("public", true, "whole".into()) && i.step("public", false, "b".into()) && i.step("public", false, "c".into()));
        assert_eq!(parts(i.after(0)), ["whole", "b", "c"]);
        assert_eq!((parts(i.after(1)), parts(i.after(2))), (vec!["b".to_string(), "c".into()], vec!["c".to_string()]));
        assert_eq!((i.after(3), parts(i.after(99)).len()), (None, 3), "from before the server started again");
        i.step("public", true, "new".into());
        assert_eq!(parts(i.after(2)), ["new"]);
    }

    #[test]
    fn a_page_never_reaches_the_next_rooms_people() {
        let r = Relay::default();
        r.settle(Some("mia".into()));
        r.inner.lock().unwrap().step("mia", true, "private".into());
        r.inner.lock().unwrap().picture("mia", "a", "p".into());
        r.settle(Some("public".into()));
        let mut i = r.inner.lock().unwrap();
        assert!(i.after(0).is_none() && i.pictures.is_empty());
        assert!(!i.step("mia", true, "late".into()) && !i.picture("mia", "a", "late".into()));
        assert!(i.after(0).is_none());
        i.step("public", true, "p".into());
        assert_eq!(parts(i.after(1)), ["p"], "the count went on");
    }
}
