use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use serde_json::json;

use gryt_core::tab_book::{PAGE, PAGE_WITH_PAST, TREE};

use crate::http::{Res, State, full, json};
use crate::upload_post::{error, unread};

const MAX_STEP: usize = 8 * 1024 * 1024;
const MAX_PICTURE: usize = 16 * 1024 * 1024;
const MAX_PICTURES: usize = 256 * 1024 * 1024;
const MAX_STEPS: usize = 400;
const WAIT: Duration = Duration::from_secs(20);
const MAX_TABS: usize = 50;
// An app asks again well before this, as long as it shows the page.
const WANTED: Duration = Duration::from_secs(45);
const MAX_ASKED: usize = 1000;

// The shared browser's page on its way from the browser to the apps. It's never read here, and never written down.
#[derive(Default)]
pub(crate) struct Relay {
    inner: Mutex<Inner>,
    more: tokio::sync::Notify,
    // For the browser, which waits for what the apps want.
    wish: tokio::sync::Notify,
}

#[derive(Default)]
struct Inner {
    // Whose pages these are, so what an old browser still sends can't end up with a new one's people.
    room: String,
    last: u64,
    // Each tab somebody looks at. Its first step is always a whole page.
    tabs: HashMap<u32, VecDeque<(u64, Bytes)>>,
    pictures: HashMap<String, Bytes>,
    order: VecDeque<String>,
    // What the apps want that the browser only sends when it's asked: trees, and files that aren't here. The number grows with each new one.
    wishes: u64,
    trees: HashMap<u32, Instant>,
    files: HashMap<String, Instant>,
}

impl Inner {
    fn step(&mut self, room: &str, tab: u32, whole: bool, b: Bytes) -> bool {
        if b.is_empty() || self.room != room {
            return false;
        }
        if !self.tabs.contains_key(&tab) && self.tabs.len() >= MAX_TABS {
            // The one that was heard from longest ago goes.
            let old = self.tabs.iter().filter(|(t, _)| ![PAGE, PAGE_WITH_PAST].contains(t)).min_by_key(|(_, s)| s.back().map(|(n, _)| *n)).map(|(t, _)| *t);
            old.map(|t| self.tabs.remove(&t));
        }
        let steps = self.tabs.entry(tab).or_default();
        if whole {
            steps.clear();
        }
        if !whole && (steps.is_empty() || steps.len() >= MAX_STEPS) {
            return false;
        }
        self.last += 1;
        steps.push_back((self.last, b));
        true
    }

    // The last step's number, then each step with its length in front. Someone who missed too much starts from the whole page.
    fn after(&self, tab: u32, seen: u64) -> Option<Bytes> {
        let steps = self.tabs.get(&tab)?;
        let (first, last) = (steps.front()?.0, steps.back()?.0);
        if last == seen {
            return None;
        }
        let from = if seen >= first && seen < last { seen + 1 } else { first };
        let mut out = last.to_be_bytes().to_vec();
        for (_, b) in steps.iter().filter(|(n, _)| *n >= from) {
            out.extend_from_slice(&(b.len() as u32).to_be_bytes());
            out.extend_from_slice(b);
        }
        Some(out.into())
    }

    fn picture(&mut self, room: &str, id: &str, b: Bytes) -> bool {
        if self.room != room {
            return false;
        }
        self.files.remove(id);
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

    // True when the browser hasn't heard of it.
    fn want(&mut self, tab: u32, file: &str, now: Instant) -> bool {
        let fresh = |t: &Instant| now.duration_since(*t) < WANTED;
        let new = if !file.is_empty() {
            self.files.len() < MAX_ASKED && !self.files.insert(file.into(), now).is_some_and(|t| fresh(&t))
        } else {
            tab & TREE != 0 && ![PAGE, PAGE_WITH_PAST].contains(&tab) && !self.trees.insert(tab, now).is_some_and(|t| fresh(&t))
        };
        self.wishes += u64::from(new);
        new
    }

    fn wanted(&mut self, room: &str, now: Instant) -> serde_json::Value {
        if self.room != room {
            return json!({ "n": self.wishes, "trees": [], "files": [] });
        }
        self.trees.retain(|_, t| now.duration_since(*t) < WANTED);
        self.files.retain(|_, t| now.duration_since(*t) < WANTED);
        json!({ "n": self.wishes, "trees": self.trees.keys().map(|t| t & !TREE).collect::<Vec<_>>(), "files": self.files.keys().collect::<Vec<_>>() })
    }
}

// One for each browser, by who it is on this server.
#[derive(Default)]
pub(crate) struct Relays(Mutex<HashMap<String, Arc<Relay>>>);

impl Relays {
    pub(crate) fn of(&self, host: &str) -> Arc<Relay> {
        self.0.lock().unwrap().entry(host.into()).or_default().clone()
    }
}

impl Relay {
    // A new room starts empty, and none at all forgets everything. The count goes on, so nobody takes a new page for an old one.
    pub(crate) fn settle(&self, room: Option<String>) {
        let mut i = self.inner.lock().unwrap();
        let room = room.unwrap_or_default();
        if i.room != room {
            *i = Inner { room, last: i.last + 1, wishes: i.wishes + 1, ..Default::default() };
            self.more.notify_waiters();
            self.wish.notify_waiters();
        }
    }

    // What the apps want, once that's more than the browser knows of. Said again after a while, as some of it isn't wanted any more.
    async fn wishes(&self, room: &str, known: u64) -> serde_json::Value {
        let until = tokio::time::Instant::now() + WAIT;
        loop {
            let wish = self.wish.notified();
            tokio::pin!(wish);
            wish.as_mut().enable();
            {
                let mut i = self.inner.lock().unwrap();
                if i.wishes != known || tokio::time::Instant::now() >= until {
                    return i.wanted(room, Instant::now());
                }
            }
            let _ = tokio::time::timeout_at(until, wish).await;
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
    let tab = asked("tab").parse().unwrap_or(0);
    if !picture.is_empty() && (picture.len() != 64 || !picture.bytes().all(|b| b.is_ascii_hexdigit())) {
        return unread(req, error(StatusCode::NOT_FOUND, "not_found", "No such picture"));
    }
    if req.method() == Method::POST {
        if !crate::browser::hosts(state).contains(&who) {
            return unread(req, error(StatusCode::FORBIDDEN, "forbidden", "Only the shared browser sends pages."));
        }
        let most = if picture.is_empty() { MAX_STEP } else { MAX_PICTURE };
        let Ok(body) = http_body_util::Limited::new(req.into_body(), most).collect().await else {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "too_big", "Too big");
        };
        let relay = state.browser_page.of(&who);
        let mut i = relay.inner.lock().unwrap();
        let took = if picture.is_empty() { i.step(&asked("room"), tab, asked("whole") == "1", body.to_bytes()) } else { i.picture(&asked("room"), picture, body.to_bytes()) };
        drop(i);
        relay.more.notify_waiters();
        return json(StatusCode::OK, &json!({ "took": took }));
    }
    if let Ok(known) = asked("asked").parse() {
        if !crate::browser::hosts(state).contains(&who) {
            return error(StatusCode::FORBIDDEN, "forbidden", "Only the shared browser is told this.");
        }
        let relay = state.browser_page.of(&who);
        return json(StatusCode::OK, &relay.wishes(&asked("room"), known).await);
    }
    let gone = || error(StatusCode::FORBIDDEN, "forbidden", "You're not in the shared browser.");
    let named = Some(asked("host")).filter(|h| !h.is_empty());
    let Some(its) = state.browser.seen_by(&who, named.as_deref()) else { return gone() };
    // The history of a private browser is only for its owner.
    let tab = match tab {
        PAGE | PAGE_WITH_PAST if state.browser.sees_past(&who, &its) => PAGE_WITH_PAST,
        PAGE_WITH_PAST => PAGE,
        t => t,
    };
    let relay = state.browser_page.of(&its);
    let seen = asked("after").parse().unwrap_or(0);
    let until = tokio::time::Instant::now() + WAIT;
    loop {
        let more = relay.more.notified();
        tokio::pin!(more);
        // Listening starts before looking, or a step in between would be missed.
        more.as_mut().enable();
        {
            let mut i = relay.inner.lock().unwrap();
            let here = if picture.is_empty() { i.after(tab, seen) } else { i.pictures.get(picture).cloned() };
            // Whoever shows a tree goes on wanting it. A file is only wanted when it isn't here.
            if (picture.is_empty() || here.is_none()) && i.want(tab, picture, Instant::now()) {
                relay.wish.notify_waiters();
            }
            // The page comes before its pictures, so those are waited for as well.
            if let Some(b) = here {
                return plain(StatusCode::OK, b);
            }
        }
        if tokio::time::timeout_at(until, more).await.is_err() {
            return plain(StatusCode::NO_CONTENT, Bytes::new());
        }
        // The wait can be long enough to be taken out of the browser.
        if state.browser.seen_by(&who, Some(&its)).is_none() {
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
        assert!(!i.step("public", 1, false, "b".into()), "there's no page to change yet");
        assert!(i.step("public", 1, true, "whole".into()) && i.step("public", 1, false, "b".into()) && i.step("public", 1, false, "c".into()));
        assert_eq!(parts(i.after(1, 0)), ["whole", "b", "c"]);
        assert_eq!((parts(i.after(1, 1)), parts(i.after(1, 2))), (vec!["b".to_string(), "c".into()], vec!["c".to_string()]));
        assert_eq!((i.after(1, 3), parts(i.after(1, 99)).len()), (None, 3), "from before the server started again");
        i.step("public", 2, true, "other tab".into());
        assert_eq!((parts(i.after(2, 0)), i.after(1, 3)), (vec!["other tab".to_string()], None));
        i.step("public", 1, true, "new".into());
        assert_eq!(parts(i.after(1, 2)), ["new"]);
    }

    #[test]
    fn the_browser_hears_once_what_the_apps_want() {
        let (mut i, t) = (Inner { room: "public".into(), ..Default::default() }, Instant::now());
        assert!(!i.want(7, "", t) && !i.want(PAGE_WITH_PAST, "", t), "pages come without being asked for");
        assert!(i.want(7 | TREE, "", t) && !i.want(7 | TREE, "", t) && i.want(7, "abc", t) && !i.want(7, "abc", t));
        assert_eq!(i.wanted("public", t), json!({ "n": 2, "trees": [7], "files": ["abc"] }));
        assert_eq!(i.wanted("mia", t)["trees"], json!([]), "another room's wishes");
        i.picture("public", "abc", "p".into());
        assert_eq!(i.wanted("public", t)["files"], json!([]));
        let later = t + WANTED;
        assert_eq!(i.wanted("public", later)["trees"], json!([]), "nobody has asked for a while");
        assert!(i.want(7 | TREE, "", later));
    }

    #[tokio::test]
    async fn the_browser_waits_until_somebody_wants_something() {
        let r = Arc::new(Relay::default());
        r.settle(Some("public".into()));
        let n = r.wishes("public", 0).await["n"].as_u64().unwrap();
        let (o, waits) = (r.clone(), tokio::time::Duration::from_millis(50));
        let job = tokio::spawn(async move { o.wishes("public", n).await });
        tokio::time::sleep(waits).await;
        assert!(!job.is_finished());
        assert!(r.inner.lock().unwrap().want(3 | TREE, "", Instant::now()));
        r.wish.notify_waiters();
        assert_eq!(job.await.unwrap()["trees"], json!([3]));
    }

    #[test]
    fn a_page_never_reaches_the_next_rooms_people() {
        let r = Relay::default();
        r.settle(Some("mia".into()));
        r.inner.lock().unwrap().step("mia", 1, true, "private".into());
        r.inner.lock().unwrap().picture("mia", "a", "p".into());
        r.settle(Some("public".into()));
        let mut i = r.inner.lock().unwrap();
        assert!(i.after(1, 0).is_none() && i.pictures.is_empty());
        assert!(!i.step("mia", 1, true, "late".into()) && !i.picture("mia", "a", "late".into()));
        assert!(i.after(1, 0).is_none());
        i.step("public", 1, true, "p".into());
        assert_eq!(parts(i.after(1, 1)), ["p"], "the count went on");
    }
}
