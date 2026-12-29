use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use gryt_core::packs::{self, File};
use http_body_util::BodyExt;
use hyper::StatusCode;
use hyper::header::HeaderValue;
use serde_json::json;

use crate::external_emoji::{failed_recently, remember_failure};
use crate::http::{Res, State, json};

pub(crate) const FOLDER: &str = "theme-art";
// One home line carries the calls too, so the rest hear "busy" and go to GitHub.
pub(crate) const AT_ONCE: usize = 2;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn dir(state: &State) -> PathBuf {
    state.cfg.data_dir.join(FOLDER)
}

fn refuse(status: StatusCode, error: &str) -> Res {
    json(status, &json!({ "error": error }))
}

async fn refresh(dir: &std::path::Path, gap: Duration) {
    if packs::refresh(dir, gap).await {
        packs::tidy(dir, MAX_BYTES, Duration::MAX);
    }
}

pub(crate) async fn get(state: &State, sha256: &str, query: Option<&str>, host: &str, ip: &str) -> Res {
    let member = state.db.as_ref().is_some_and(|db| crate::uploads::signed_reader(state, &db.lock().unwrap(), &crate::uploads::query(query), &format!("theme-art:{sha256}"), false, host).flatten().is_some());
    if !member {
        return refuse(StatusCode::UNAUTHORIZED, "auth_required");
    }
    if packs::due(packs::DAY) {
        let dir = dir(state);
        tokio::spawn(async move { refresh(&dir, packs::DAY).await });
    }
    if packs::current().by_hash(sha256).is_none() {
        refresh(&dir(state), packs::HOUR).await;
    }
    match packs::current().by_hash(sha256) {
        Some(file) => hand_out(state, file, ip, packs::from_github).await,
        None => refuse(StatusCode::NOT_FOUND, packs::UNKNOWN),
    }
}

async fn hand_out(state: &State, file: &File, ip: &str, fetch: impl AsyncFn(&File) -> Result<Vec<u8>, String>) -> Res {
    let dir = dir(state);
    let body = {
        let _turn = packs::turn(&file.sha256).await;
        match packs::held(&dir, file) {
            Some(bytes) => bytes,
            None => {
                let failed = format!("theme-art:{}", file.sha256);
                if failed_recently(&failed) {
                    return refuse(StatusCode::BAD_GATEWAY, "unavailable");
                }
                if let Some(res) = crate::api::limited(state, ip, "http:outbound", &crate::api::OUTBOUND) {
                    return res;
                }
                match fetch(file).await {
                    Ok(bytes) => {
                        packs::keep(&dir, file, &bytes);
                        packs::tidy(&dir, MAX_BYTES, Duration::MAX);
                        bytes
                    }
                    Err(e) => {
                        eprintln!("[theme-art] {} {e}", file.sha256);
                        remember_failure(&failed);
                        return refuse(StatusCode::BAD_GATEWAY, "unavailable");
                    }
                }
            }
        }
    };
    let Ok(slot) = Arc::clone(&state.theme_art).try_acquire_owned() else { return refuse(StatusCode::SERVICE_UNAVAILABLE, "busy") };
    let len = body.len();
    // The slot goes along with the body, so it's held until the last byte is out or the reader leaves.
    let chunks = futures_util::stream::unfold((Bytes::from(body), slot), |(mut left, slot)| async move {
        let next = left.split_to(left.len().min(64 * 1024));
        (!next.is_empty()).then(|| (Ok(hyper::body::Frame::data(next)), (left, slot)))
    });
    let mut res = Res::new(http_body_util::StreamBody::new(chunks).boxed());
    let h = res.headers_mut();
    h.insert("content-type", HeaderValue::from_static("image/webp"));
    h.insert("content-length", HeaderValue::from(len));
    h.insert("cache-control", HeaderValue::from_static("private, max-age=31536000, immutable"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("content-security-policy", HeaderValue::from_static("default-src 'none'; sandbox"));
    res
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn picture(name: &str) -> (&'static File, Vec<u8>) {
        let name = format!("theme-art:/thumbs/{name}");
        let file = packs::built_in().file(&name).unwrap();
        (file, gryt_core::dm_theme_art::preview(&name, &file.sha256).unwrap().into_owned())
    }

    #[tokio::test]
    async fn only_a_signed_link_and_a_hash_in_the_index_get_a_picture() {
        let (state, sid) = crate::external_emoji::tests::state();
        let host = crate::external_emoji::tests::HOST;
        let (file, bytes) = picture("dunes-light.webp");
        packs::keep(&dir(&state), file, &bytes);
        let link = |sha: &str| crate::external_emoji::tests::signed_id(&state, &sid, &format!("theme-art:{sha}"));
        let ask = async |sha: &str, q: Option<String>| get(&state, sha, q.as_deref(), host, "203.0.113.20").await;
        assert_eq!(ask(&file.sha256, None).await.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(ask(&file.sha256, Some(link("other"))).await.status(), StatusCode::UNAUTHORIZED);
        let res = ask(&file.sha256, Some(link(&file.sha256))).await;
        assert_eq!((res.status(), res.headers()["cache-control"].to_str().unwrap()), (StatusCode::OK, "private, max-age=31536000, immutable"));
        assert_eq!(res.into_body().collect().await.unwrap().to_bytes(), bytes);
        let unknown = "0".repeat(64);
        // An index looked at just now isn't fetched again for a hash nobody knows.
        packs::refresh(std::path::Path::new("/nowhere"), packs::DAY).await;
        let res = ask(&unknown, Some(link(&unknown))).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert!(String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).contains(packs::UNKNOWN));
    }

    #[tokio::test]
    async fn many_at_once_are_one_fetch_and_the_third_reader_is_busy() {
        let (state, _) = crate::external_emoji::tests::state();
        let (file, bytes) = picture("dunes-dark.webp");
        let fetched = AtomicUsize::new(0);
        let fetch = async |_: &File| {
            fetched.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(bytes.clone())
        };
        let ask = || hand_out(&state, file, "203.0.113.21", &fetch);
        let (a, b, c) = tokio::join!(ask(), ask(), ask());
        assert_eq!(fetched.load(Ordering::Relaxed), 1);
        assert_eq!([&a, &b, &c].map(|r| r.status()), [StatusCode::OK, StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE]);
        a.into_body().collect().await.unwrap();
        drop(b);
        assert_eq!(ask().await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn a_failed_fetch_is_remembered() {
        let (state, _) = crate::external_emoji::tests::state();
        let (file, bytes) = picture("whale-dark.webp");
        assert_eq!(hand_out(&state, file, "203.0.113.22", async |_: &File| Err("offline".to_string())).await.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(hand_out(&state, file, "203.0.113.22", async |_: &File| Ok(bytes.clone())).await.status(), StatusCode::BAD_GATEWAY);
        assert!(!dir(&state).exists());
    }
}
