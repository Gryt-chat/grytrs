use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use hyper::StatusCode;
use serde_json::json;

use crate::http::{Res, State, json};

pub(crate) fn file_id(src: &str) -> String {
    format!("external-emoji:{src}")
}

pub(crate) fn is_external_emoji_url(src: &str) -> bool {
    let Ok(url) = url::Url::parse(src) else { return false };
    let path = url.path().strip_prefix("/api/emojis/img/").unwrap_or("");
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query_pairs().all(|(k, _)| k == "v")
        && !path.is_empty()
        && !path.contains('/')
}

const FAILED_MAX: usize = 4000;

static FAILED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

pub(crate) fn failed_recently(src: &str) -> bool {
    FAILED.lock().unwrap().as_ref().and_then(|f| f.get(src)).is_some_and(|at| at.elapsed() < crate::link_preview::FAILED_FRESH)
}

pub(crate) fn remember_failure(src: &str) {
    let mut lock = FAILED.lock().unwrap();
    let failed = lock.get_or_insert_default();
    failed.retain(|_, at| at.elapsed() < crate::link_preview::FAILED_FRESH);
    if failed.len() < FAILED_MAX {
        failed.insert(src.to_string(), Instant::now());
    }
}

async fn fetch(state: &State, src: &str, ip: &str) -> Result<Option<(bytes::Bytes, String)>, Res> {
    if let Some(hit) = crate::link_preview::cached_url(src) {
        return Ok(Some(hit));
    }
    if failed_recently(src) {
        return Ok(None);
    }
    if let Some(res) = crate::api::limited(state, ip, "http:outbound", &crate::api::OUTBOUND) {
        return Err(res);
    }
    let got = crate::link_preview::fetch_url(src).await;
    if got.is_none() {
        remember_failure(src);
    }
    Ok(got)
}

pub(crate) async fn get(state: &State, query: Option<&str>, host: &str, ip: &str) -> Res {
    let q = crate::uploads::query(query);
    let src = q.get("src").cloned().flatten().unwrap_or_default();
    let enabled = {
        let Some(db) = &state.db else { return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error" })) };
        let db = db.lock().unwrap();
        if crate::uploads::signed_reader(state, &db, &q, &file_id(&src), false, host).flatten().is_none() {
            return json(StatusCode::UNAUTHORIZED, &json!({ "error": "auth_required", "message": "A signed link is required." }));
        }
        crate::db::members::server_config(&db).ok().flatten().is_some_and(|c| c.external_emojis_enabled)
    };
    if !enabled || !is_external_emoji_url(&src) {
        return json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" }));
    }
    match fetch(state, &src, ip).await {
        Err(res) => res,
        Ok(Some((body, ty))) => crate::link_preview::serve(body, &ty),
        Ok(None) => json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::auth::jws::{b64url, b64url_decode};
    use hmac::Mac;

    const SRC: &str = "https://other.example/api/emojis/img/kek?v=f1";
    pub(crate) const HOST: &str = "127.0.0.1:5001";

    pub(crate) fn state() -> (State, String) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("gryt-server-extemoji-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let now = crate::time::now_ms();
        crate::db::members::create_server_config_if_not_exists(&db, now).unwrap();
        let user = crate::db::members::upsert_user(&db, "acct-reader", "reader", None, now).unwrap();
        let mut cfg = crate::Config::from_map(&[("JWT_SECRET".to_string(), "s".repeat(64))].into_iter().collect());
        cfg.data_dir = dir;
        (State::new(cfg, Some(db)), user.server_user_id)
    }

    fn signed(state: &State, sid: &str, src: &str, signed_for: &str) -> String {
        format!("{}&{}", url::form_urlencoded::Serializer::new(String::new()).append_pair("src", src).finish(), signed_id(state, sid, &file_id(signed_for)))
    }

    pub(crate) fn signed_id(state: &State, sid: &str, id: &str) -> String {
        let payload = crate::auth::tokens::TokenPayload { gryt_user_id: "acct-reader".into(), server_user_id: sid.into(), nickname: "reader".into(), server_host: HOST.into(), token_version: 0, user_token_version: Some(0) };
        let fk = crate::auth::tokens::file_url_key(&payload, &state.cfg.jwt_secret, crate::time::now_ms());
        let expires = crate::time::now_ms() / 1000 + 300;
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(&b64url_decode(fk["key"].as_str().unwrap()).unwrap()).unwrap();
        mac.update(format!("file-url\n{id}\nfull\n{expires}").as_bytes());
        let s = b64url(&mac.finalize().into_bytes());
        url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([("u", sid), ("k", &fk["until"].to_string()), ("e", &expires.to_string()), ("s", &s)])
            .finish()
    }

    #[tokio::test]
    async fn needs_a_link_signed_for_that_src_and_the_server_switch() {
        let (state, sid) = state();
        let status = async |q: String| get(&state, Some(&q), HOST, "203.0.113.9").await.status();
        assert_eq!(status(format!("src={SRC}")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(status(signed(&state, &sid, SRC, "https://other.example/api/emojis/img/other")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(status(signed(&state, &sid, SRC, SRC)).await, StatusCode::NOT_FOUND);
        state.db.as_ref().unwrap().lock().unwrap().execute_batch("UPDATE server_config SET external_emojis = 1").unwrap();
        let other = "https://other.example/api/uploads/files/abc";
        assert_eq!(status(signed(&state, &sid, other, other)).await, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_recent_failure_answers_before_the_outbound_limit() {
        let (state, _) = state();
        let ip = "203.0.113.10";
        while crate::api::limited(&state, ip, "http:outbound", &crate::api::OUTBOUND).is_none() {}
        let failed = "https://failed.example/api/emojis/img/kek";
        remember_failure(failed);
        assert!(matches!(fetch(&state, failed, ip).await, Ok(None)));
        let fresh = fetch(&state, "https://fresh.example/api/emojis/img/kek", ip).await;
        assert_eq!(fresh.err().map(|r| r.status()), Some(StatusCode::TOO_MANY_REQUESTS));
    }

    #[test]
    fn only_another_servers_emoji_image_is_proxied() {
        assert!(is_external_emoji_url("https://other.example/api/emojis/img/kek"));
        assert!(is_external_emoji_url("http://other.example:5001/api/emojis/img/kek"));
        assert!(is_external_emoji_url("https://other.example/api/emojis/img/kek?v=f1"));
        for src in [
            "",
            "not a url",
            "ftp://other.example/api/emojis/img/kek",
            "https://other.example/api/emojis/img/kek/more",
            "https://other.example/api/emojis/img/",
            "https://other.example/api/uploads/files/abc",
            "https://other.example/api/emojis/img/kek?x=1",
            "https://user:pass@other.example/api/emojis/img/kek",
            "https://other.example/anything.png",
        ] {
            assert!(!is_external_emoji_url(src), "{src}");
        }
    }
}
