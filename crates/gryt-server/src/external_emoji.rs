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

pub(crate) async fn get(state: &State, query: Option<&str>, host: &str) -> Res {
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
    let image = if enabled && is_external_emoji_url(&src) { crate::link_preview::load(&crate::link_preview::remember_url(&src)).await } else { None };
    match image {
        Some((body, ty)) => crate::link_preview::serve(body, &ty),
        None => json(StatusCode::NOT_FOUND, &json!({ "error": "not_found" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::jws::{b64url, b64url_decode};
    use hmac::Mac;

    const SRC: &str = "https://other.example/api/emojis/img/kek?v=f1";
    const HOST: &str = "127.0.0.1:5001";

    fn state() -> (State, String) {
        let dir = std::env::temp_dir().join(format!("gryt-server-extemoji-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let db = crate::db::open(&dir).unwrap();
        let now = crate::time::now_ms();
        crate::db::members::create_server_config_if_not_exists(&db, now).unwrap();
        let user = crate::db::members::upsert_user(&db, "acct-reader", "reader", None, now).unwrap();
        let cfg = crate::Config::from_map(&[("JWT_SECRET".to_string(), "s".repeat(64))].into_iter().collect());
        (State::new(cfg, Some(db)), user.server_user_id)
    }

    fn signed(state: &State, sid: &str, src: &str, signed_for: &str) -> String {
        let payload = crate::auth::tokens::TokenPayload { gryt_user_id: "acct-reader".into(), server_user_id: sid.into(), nickname: "reader".into(), server_host: HOST.into(), token_version: 0, user_token_version: Some(0) };
        let fk = crate::auth::tokens::file_url_key(&payload, &state.cfg.jwt_secret, crate::time::now_ms());
        let expires = crate::time::now_ms() / 1000 + 300;
        let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(&b64url_decode(fk["key"].as_str().unwrap()).unwrap()).unwrap();
        mac.update(format!("file-url\n{}\nfull\n{expires}", file_id(signed_for)).as_bytes());
        let s = b64url(&mac.finalize().into_bytes());
        url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs([("src", src), ("u", sid), ("k", &fk["until"].to_string()), ("e", &expires.to_string()), ("s", &s)])
            .finish()
    }

    #[tokio::test]
    async fn needs_a_link_signed_for_that_src_and_the_server_switch() {
        let (state, sid) = state();
        let status = async |q: String| get(&state, Some(&q), HOST).await.status();
        assert_eq!(status(format!("src={SRC}")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(status(signed(&state, &sid, SRC, "https://other.example/api/emojis/img/other")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(status(signed(&state, &sid, SRC, SRC)).await, StatusCode::NOT_FOUND);
        state.db.as_ref().unwrap().lock().unwrap().execute_batch("UPDATE server_config SET external_emojis = 1").unwrap();
        let other = "https://other.example/api/uploads/files/abc";
        assert_eq!(status(signed(&state, &sid, other, other)).await, StatusCode::NOT_FOUND);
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
