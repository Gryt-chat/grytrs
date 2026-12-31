use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hyper::{Method, StatusCode};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::http::{Res, State, json};
use crate::safe_fetch::Limit;

const ANSWER_MAX: usize = 2 * 1024 * 1024;
const PAGE: usize = 24;
const FURTHEST: usize = 4999;
const FAVORITES_MAX: i64 = 200;
// A new Giphy key only allows 100 searches an hour, so the same one isn't asked for twice in a while.
const FRESH: Duration = Duration::from_secs(20 * 60);
const KEPT: usize = 200;

// So one person can't use up the server's whole hour.
const EACH_AN_HOUR: usize = 25;

static ASKED: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());
// The gifs people were shown, by their page, so a posted one needs nothing more from Giphy's site.
static SHOWN: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());
const SHOWN_MAX: usize = 3000;

static ANSWERS: Mutex<Vec<(String, Value, Instant)>> = Mutex::new(Vec::new());

pub(crate) fn looks_right(key: &str) -> bool {
    (16..=200).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(crate) fn key(state: &State, db: &Connection) -> Option<String> {
    let own: Option<String> = db.query_row("SELECT giphy_key FROM server_config WHERE id = 'config'", [], |r| r.get(0)).optional().ok().flatten().flatten();
    own.or_else(|| state.cfg.giphy_key.clone()).filter(|k| looks_right(k))
}

fn address(key: &str, words: &str, from: usize) -> String {
    let mut to = url::Url::parse(if words.is_empty() { "https://api.giphy.com/v1/gifs/trending" } else { "https://api.giphy.com/v1/gifs/search" }).expect("a fixed address");
    to.query_pairs_mut().append_pair("api_key", key).append_pair("limit", &PAGE.to_string()).append_pair("offset", &from.to_string()).append_pair("rating", "pg-13");
    if !words.is_empty() {
        to.query_pairs_mut().append_pair("q", words);
    }
    to.into()
}

fn from_giphy(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h == "giphy.com" || h.ends_with(".giphy.com")))
}

// What the app needs of each: the page to post, a small moving picture with its size, and the whole one.
fn list(answer: &Value) -> Vec<Value> {
    let side = |v: &Value| v.as_str().and_then(|s| s.parse::<u32>().ok()).or_else(|| v.as_u64().map(|n| n as u32)).filter(|n| (1..=4096).contains(n));
    let one = |g: &Value| {
        let small = &g["images"]["fixed_width"];
        let page = g["url"].as_str().filter(|u| from_giphy(u))?;
        let picture = small["webp"].as_str().or_else(|| small["url"].as_str()).filter(|u| from_giphy(u))?;
        let words = g["alt_text"].as_str().filter(|t| !t.is_empty()).or_else(|| g["title"].as_str()).unwrap_or_default();
        let whole = &g["images"]["original"];
        let big = whole["webp"].as_str().or_else(|| whole["url"].as_str()).filter(|u| from_giphy(u)).zip(side(&whole["width"])).zip(side(&whole["height"]));
        let ((big, wide), tall) = big.unwrap_or(((picture, side(&small["width"])?), side(&small["height"])?));
        Some(json!({ "page": page, "picture": picture, "width": side(&small["width"])?, "height": side(&small["height"])?, "big": big, "bigWidth": wide, "bigHeight": tall, "alt": words.chars().take(300).collect::<String>() }))
    };
    answer["data"].as_array().into_iter().flatten().filter_map(one).collect()
}

fn remember(gifs: &Value) {
    let mut shown = SHOWN.lock().unwrap();
    for g in gifs.as_array().into_iter().flatten() {
        let Some(page) = g["page"].as_str().and_then(crate::link_preview::normalise) else { continue };
        shown.retain(|(p, _)| *p != page);
        shown.push((page, g.clone()));
    }
    let over = shown.len().saturating_sub(SHOWN_MAX);
    shown.drain(..over);
}

fn find_shown(page: &str) -> Option<Value> {
    SHOWN.lock().unwrap().iter().rev().find(|(p, _)| p == page).map(|(_, g)| g.clone())
}

// The picture, its size and what's in it, for the page of a gif somebody was shown.
pub(crate) fn shown(page: &str) -> Option<(String, u64, u64, String)> {
    let g = find_shown(page)?;
    Some((g["big"].as_str()?.into(), g["bigWidth"].as_u64()?, g["bigHeight"].as_u64()?, g["alt"].as_str().unwrap_or_default().into()))
}

// The small ones are fetched before the app asks, as it will for every one of them.
fn fetch_ahead(gifs: &Value) {
    for url in gifs.as_array().into_iter().flatten().take(PAGE).filter_map(|g| g["picture"].as_str().map(String::from)) {
        tokio::spawn(async move { drop(crate::link_preview::fetch_url(&url).await) });
    }
}

fn may_ask(asked: &mut Vec<(String, Instant)>, who: &str, now: Instant) -> bool {
    asked.retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(3600));
    let fits = asked.iter().filter(|(w, _)| w == who).count() < EACH_AN_HOUR;
    if fits {
        asked.push((who.into(), now));
    }
    fits
}

fn known(asked: &str) -> Option<Value> {
    ANSWERS.lock().unwrap().iter().find(|(q, _, at)| q == asked && at.elapsed() < FRESH).map(|(_, v, _)| v.clone())
}

fn keep(asked: String, answer: Value) {
    let mut all = ANSWERS.lock().unwrap();
    all.retain(|(q, _, at)| *q != asked && at.elapsed() < FRESH);
    if all.len() >= KEPT {
        all.remove(0);
    }
    all.push((asked, answer, Instant::now()));
}

async fn ask(key: &str, words: &str, from: usize) -> Result<Value, &'static str> {
    let got = crate::safe_fetch::get(&address(key, words, from), "application/json", Limit::Refuse(ANSWER_MAX)).await.map_err(|_| "unreachable")?;
    match got.status {
        200..=299 => {}
        401 | 403 => return Err("bad_key"),
        429 => return Err("busy"),
        _ => return Err("unreachable"),
    }
    let answer: Value = serde_json::from_slice(&got.body).map_err(|_| "unreachable")?;
    let gifs = list(&answer);
    let total = answer["pagination"]["total_count"].as_u64().unwrap_or(0) as usize;
    let next = (from + PAGE < total && from + PAGE <= FURTHEST && !gifs.is_empty()).then_some(from + PAGE);
    Ok(json!({ "gifs": gifs, "next": next }))
}

fn allowed(state: &State, db: &Connection, auth: Option<&str>, host: &str) -> Result<String, Res> {
    let p = crate::api::bearer(state, db, auth, host)?;
    crate::api::may(db, &p, "use_link_previews")?;
    Ok(p.server_user_id)
}

// Remembered and fetched ahead, with ids the app can ask this server for instead of Giphy's addresses.
fn told(mut gifs: Value) -> Value {
    remember(&gifs);
    fetch_ahead(&gifs);
    for g in gifs.as_array_mut().into_iter().flatten() {
        for k in ["picture", "big"] {
            g[k] = crate::link_preview::remember_url(g[k].as_str().unwrap_or_default()).into();
        }
    }
    gifs
}

fn favorites_of(db: &Connection, who: &str) -> rusqlite::Result<Vec<Value>> {
    let mut all = db.prepare("SELECT gif FROM gif_favorites WHERE server_user_id = ? ORDER BY added_at DESC, rowid DESC")?;
    let all = all.query_map([who], |r| r.get::<_, String>(0))?;
    all.filter_map(|g| g.map(|g| serde_json::from_str(&g).ok()).transpose()).collect()
}

// False when there's no room for another.
fn add_favorite(db: &Connection, who: &str, page: &str, gif: &Value) -> rusqlite::Result<bool> {
    let (had, count): (bool, i64) = db.query_row("SELECT coalesce(max(page = ?2), 0), count(*) FROM gif_favorites WHERE server_user_id = ?1", [who, page], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if !had && count < FAVORITES_MAX {
        db.execute("INSERT INTO gif_favorites (server_user_id, page, gif, added_at) VALUES (?, ?, ?, ?)", [who, page, &gif.to_string(), &crate::time::iso_now()])?;
    }
    Ok(had || count < FAVORITES_MAX)
}

// One that was posted, from the preview of its page.
fn from_card(page: &str, card: &serde_json::Map<String, Value>) -> Option<Value> {
    let picture = card.get("image")?.as_str().filter(|u| from_giphy(u))?;
    let side = |k: &str| card.get(k).and_then(Value::as_u64).filter(|n| (1..=4096).contains(n));
    let (width, height) = (side("imageWidth")?, side("imageHeight")?);
    let words = ["imageAlt", "title"].iter().find_map(|k| card.get(*k)?.as_str()).unwrap_or_default();
    Some(json!({ "page": page, "picture": picture, "width": width, "height": height, "big": picture, "bigWidth": width, "bigHeight": height, "alt": words.chars().take(300).collect::<String>() }))
}

fn page_of(asked: &str) -> Option<String> {
    crate::link_preview::normalise(asked).filter(|p| p.len() <= 500 && from_giphy(p) && gryt_core::links::is_gif(p))
}

// Only the page is taken from the app, and the pictures are looked up here.
pub(crate) async fn favorites(state: &Arc<State>, method: &Method, auth: Option<&str>, host: &str, query: Option<&str>, ip: &str) -> Res {
    let refuse = |status: StatusCode, error: &str, message: &str| json(status, &json!({ "error": error, "message": message }));
    let broken = || json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" }));
    let Some(db) = &state.db else { return broken() };
    let who = match allowed(state, &db.lock().unwrap(), auth, host) {
        Ok(who) => who,
        Err(res) => return res,
    };
    let page = crate::uploads::query(query).remove("page").flatten().and_then(|p| page_of(&p));
    let changed = match (method, page) {
        (&Method::PUT | &Method::DELETE, None) => return refuse(StatusCode::BAD_REQUEST, "bad_page", "Only gifs from GIPHY can be favorites."),
        (&Method::PUT, Some(page)) => {
            let mut gif = find_shown(&page);
            if gif.is_none() {
                if let Some(res) = crate::api::limited(state, ip, "http:outbound", &crate::api::OUTBOUND) {
                    return res;
                }
                gif = crate::link_preview::card(state, &page).await.and_then(|card| from_card(&page, &card));
            }
            let Some(gif) = gif else { return refuse(StatusCode::BAD_GATEWAY, "unreachable", "Couldn't get that gif from GIPHY.") };
            add_favorite(&db.lock().unwrap(), &who, &page, &gif)
        }
        (&Method::DELETE, Some(page)) => db.lock().unwrap().execute("DELETE FROM gif_favorites WHERE server_user_id = ? AND page = ?", [&who, &page]).map(|_| true),
        _ => Ok(true),
    };
    if let Ok(false) = changed {
        return refuse(StatusCode::CONFLICT, "full", "You have 200 favorite gifs. Remove one to add another.");
    }
    let gifs = changed.and_then(|_| favorites_of(&db.lock().unwrap(), &who));
    match gifs {
        Ok(gifs) => json(StatusCode::OK, &json!({ "gifs": told(gifs.into()) })),
        Err(e) => {
            eprintln!("[gifs] favorites failed {e}");
            broken()
        }
    }
}

// The server asks and fetches, so Giphy never meets the people here.
pub(crate) async fn get(state: &Arc<State>, auth: Option<&str>, host: &str, query: Option<&str>, ip: &str) -> Res {
    let (key, who) = {
        let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
        let db = db.lock().unwrap();
        let who = match allowed(state, &db, auth, host) {
            Ok(who) => who,
            Err(res) => return res,
        };
        (key(state, &db), who)
    };
    let Some(key) = key else { return json(StatusCode::NOT_FOUND, &json!({ "error": "no_key", "message": "This server has no Giphy key" })) };
    let q = crate::uploads::query(query);
    let text = |k: &str| q.get(k).cloned().flatten().unwrap_or_default();
    let words: String = text("q").trim().to_lowercase().chars().take(50).collect();
    let from = text("from").parse().unwrap_or(0).min(FURTHEST);
    let asked = format!("{key} {from} {words}");
    let answer = match known(&asked) {
        Some(answer) => Ok(answer),
        None => {
            if let Some(res) = crate::api::limited(state, ip, "http:outbound", &crate::api::OUTBOUND) {
                return res;
            }
            if !may_ask(&mut ASKED.lock().unwrap(), &who, Instant::now()) {
                return json(StatusCode::TOO_MANY_REQUESTS, &json!({ "error": "enough", "message": "That's a lot of gif searches. Try again in a while." }));
            }
            ask(&key, &words, from).await.inspect(|answer| keep(asked, answer.clone()))
        }
    };
    match answer {
        Ok(mut answer) => {
            answer["gifs"] = told(answer["gifs"].take());
            json(StatusCode::OK, &answer)
        }
        Err(why) => json(StatusCode::BAD_GATEWAY, &json!({ "error": why, "message": "Giphy didn't answer the search" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_gifs_from_giphy_are_passed_on() {
        let gif = |page: &str, picture: &str, width: Value| json!({ "url": page, "title": "Owl GIF", "alt_text": "", "images": { "fixed_width": { "webp": picture, "width": width, "height": "113" } } });
        let (page, picture) = ("https://giphy.com/gifs/owl-1", "https://media2.giphy.com/media/1/200w.webp?cid=x");
        let answer = json!({ "data": [
            gif(page, picture, "200".into()),
            gif("https://giphy.com.example/gifs/owl", picture, "200".into()),
            gif(page, "http://media2.giphy.com/1.webp", "200".into()),
            gif(page, picture, "0".into()),
        ] });
        assert_eq!(list(&answer), [json!({ "page": page, "picture": picture, "width": 200, "height": 113, "big": picture, "bigWidth": 200, "bigHeight": 113, "alt": "Owl GIF" })]);
        remember(&json!(list(&answer)));
        assert_eq!((shown(page), shown("https://giphy.com/gifs/other")), (Some((picture.into(), 200, 113, "Owl GIF".into())), None));
    }

    #[test]
    fn a_search_is_one_address_whatever_is_typed() {
        let to = address("k1", "a&api_key=b #c", 24);
        assert_eq!(to, "https://api.giphy.com/v1/gifs/search?api_key=k1&limit=24&offset=24&rating=pg-13&q=a%26api_key%3Db+%23c");
        assert!(address("k1", "", 0).starts_with("https://api.giphy.com/v1/gifs/trending?"));
        assert!(looks_right("abcDEF1234567890") && !looks_right("short") && !looks_right("abcDEF1234567890&x=1"));
    }

    #[test]
    fn favorites_are_kept_per_person_newest_first_up_to_a_limit() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("db/schema.sql")).unwrap();
        let add = |who: &str, page: &str| add_favorite(&db, who, page, &json!({ "page": page })).unwrap();
        let pages = |who: &str| favorites_of(&db, who).unwrap().iter().map(|g| g["page"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(add("mia", "a") && add("mia", "b") && add("mia", "a") && add("tor", "c"));
        assert_eq!((pages("mia"), pages("tor")), (vec!["b".to_string(), "a".into()], vec!["c".to_string()]));
        assert!((2..FAVORITES_MAX).all(|n| add("mia", &n.to_string())));
        assert!(!add("mia", "one more") && add("mia", "a") && add("tor", "d"));
        assert_eq!(pages("mia").len(), 200);
    }

    #[test]
    fn a_favorite_is_a_giphy_page_with_a_giphy_picture() {
        assert_eq!(page_of("https://giphy.com/gifs/owl-1#x").as_deref(), Some("https://giphy.com/gifs/owl-1"));
        for bad in ["http://giphy.com/gifs/owl-1", "https://giphy.com.example/gifs/owl-1", "https://tenor.com/view/owl-1", "https://giphy.com/", "owl"] {
            assert_eq!(page_of(bad), None, "{bad}");
        }
        let card = |image: &str, width: u64| json!({ "image": image, "imageWidth": width, "imageHeight": 90, "title": "Owl" }).as_object().unwrap().clone();
        let got = from_card("p", &card("https://i.giphy.com/1.webp", 100)).unwrap();
        assert_eq!((&got["picture"], &got["bigWidth"], &got["alt"]), (&json!("https://i.giphy.com/1.webp"), &json!(100), &json!("Owl")));
        assert!(from_card("p", &card("https://example.com/1.webp", 100)).is_none() && from_card("p", &card("https://i.giphy.com/1.webp", 0)).is_none());
    }

    #[test]
    fn one_person_cant_use_up_everybodys_searches() {
        let (mut asked, now) = (Vec::new(), Instant::now());
        assert!((0..EACH_AN_HOUR).all(|_| may_ask(&mut asked, "mia", now)));
        assert!(!may_ask(&mut asked, "mia", now) && may_ask(&mut asked, "tor", now));
        assert!(may_ask(&mut asked, "mia", now + Duration::from_secs(3601)));
    }

    #[test]
    fn the_key_is_kept_but_never_told() {
        let dir = std::env::temp_dir().join(format!("gryt-giphy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        crate::db::members::seed_server_config(&db, 0, None, None, true).unwrap();
        let mut cfg = crate::Config::from_map(&Default::default());
        cfg.data_dir = dir.clone();
        let state = State::new(cfg, Some(db));
        let db = state.db.as_ref().unwrap().lock().unwrap();
        let set = |v: Value| crate::settings::apply(&db, &json!({ "giphyKey": v }), None, "client").unwrap();
        let view = || crate::settings::read_view_as(&state, &db, "s", true).unwrap().unwrap();
        assert_eq!((key(&state, &db), &view()["giphyKeySet"]), (None, &json!(false)));
        set("abcDEF1234567890".into());
        assert_eq!((key(&state, &db).as_deref(), &view()["giphyKeySet"]), (Some("abcDEF1234567890"), &json!(true)));
        assert!(!Value::Object(view()).to_string().contains("abcDEF1234567890"));
        set("not a key".into());
        assert!(key(&state, &db).is_some(), "junk changes nothing");
        set(Value::Null);
        assert_eq!(key(&state, &db), None);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
