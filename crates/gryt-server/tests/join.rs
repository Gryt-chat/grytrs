use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(env: &[(&str, &str)]) -> (Ws, String) {
    let (ws, addr, _) = serve(env, None).await;
    (ws, addr)
}

fn scratch() -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("gryt-server-join-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

async fn serve(env: &[(&str, &str)], data: Option<&std::path::Path>) -> (Ws, String, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let mut map: std::collections::HashMap<String, String> = env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    map.entry("DATA_DIR".into()).or_insert_with(|| scratch().to_string_lossy().into());
    map.entry("METRICS_PORT".into()).or_insert_with(|| "0".into());
    let cfg = gryt_server::Config::from_map(&map);
    let db = data.map(|d| gryt_server::db::open(d).unwrap());
    tokio::spawn(gryt_server::serve(listener, cfg, db));
    let url = format!("ws://{addr}/socket.io/?EIO=4&transport=websocket");
    (open(&url).await, addr, url)
}

async fn open(url: &str) -> Ws {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    assert!(next(&mut ws).await.starts_with("0{"));
    ws.send(Message::text("40")).await.unwrap();
    assert!(next(&mut ws).await.starts_with("40{\"sid\""));
    assert!(next(&mut ws).await.starts_with("42[\"server:info\""));
    ws
}

async fn next(ws: &mut Ws) -> String {
    match ws.next().await.unwrap().unwrap() {
        Message::Text(t) => t.to_string(),
        m => panic!("{m:?}"),
    }
}

async fn until(ws: &mut Ws, last: &str) -> Vec<(String, Value)> {
    let mut seen = Vec::new();
    loop {
        let v: Value = serde_json::from_str(next(ws).await.strip_prefix("42").unwrap()).unwrap();
        seen.push((v[0].as_str().unwrap().to_string(), v[1].clone()));
        if v[0] == last {
            return seen;
        }
    }
}

fn names(seen: &[(String, Value)]) -> Vec<&str> {
    seen.iter().map(|(e, _)| e.as_str()).collect()
}

async fn emit(ws: &mut Ws, event: &str, data: Value) -> (String, Value) {
    ws.send(Message::text(format!("42{}", json!([event, data])))).await.unwrap();
    let frame = next(ws).await;
    let v: Value = serde_json::from_str(frame.strip_prefix("42").unwrap()).unwrap();
    (v[0].as_str().unwrap().to_string(), v[1].clone())
}

#[tokio::test]
async fn join_hands_out_a_challenge_for_this_host() {
    let (mut ws, addr) = connect(&[("GRYT_IDENTITY_TIERS", "local,account")]).await;
    let (event, data) = emit(&mut ws, "server:join", json!({ "nickname": " Kari " })).await;
    assert_eq!(event, "server:challenge");
    assert_eq!(data["nonce"].as_str().unwrap().len(), 43);
    assert_eq!(data["serverHost"], addr);
    assert_eq!(data["identityTiers"], json!(["local", "account"]));
}

#[tokio::test]
async fn join_refusals_match_the_ts_wording() {
    let (mut ws, _) = connect(&[]).await;
    let (event, data) = emit(&mut ws, "server:join", json!({ "nickname": "x".repeat(51) })).await;
    assert_eq!((event.as_str(), data), ("server:error", json!({ "error": "invalid_nickname", "message": "Nickname too long (max 50)." })));
    let (_, data) = emit(&mut ws, "server:join", json!({ "nickname": 5 })).await;
    assert_eq!(data["error"], "join_failed");

    let (mut ws, _) = connect(&[("GRYT_AUTH_MODE", "sometimes")]).await;
    let (_, data) = emit(&mut ws, "server:join", json!({})).await;
    assert_eq!(data, json!({ "error": "auth_misconfigured", "message": "Unsupported GRYT_AUTH_MODE \"sometimes\"." }));
}

async fn join_as(ws: &mut Ws, id: &gryt_core::identity::Identity, nickname: &str) -> (String, Value) {
    let (e, ch) = emit(ws, "server:join", json!({ "nickname": nickname })).await;
    assert_eq!(e, "server:challenge", "{ch}");
    let assertion = id.assertion(ch["serverHost"].as_str().unwrap(), ch["nonce"].as_str().unwrap()).unwrap();
    emit(ws, "server:verify", json!({ "certificate": id.certificate().unwrap(), "assertion": assertion })).await
}

#[tokio::test]
async fn the_first_person_owns_the_server_and_the_next_needs_an_invite() {
    let dir = scratch();
    let (mut ws, addr, url) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("JWT_SECRET", "s")], Some(&dir)).await;
    let owner = gryt_core::identity::Identity::generate();
    let (event, joined) = join_as(&mut ws, &owner, "Kari").await;
    assert_eq!(event, "server:joined", "{joined}");
    assert_eq!((joined["isOwner"].clone(), joined["setupRequired"].clone(), joined["nickname"].clone()), (json!(true), json!(true), json!("Kari")));
    let keys: Vec<&str> = joined.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["accessToken", "fileToken", "fileKey", "refreshToken", "nickname", "avatarFileId", "avatarWorn", "cardStyle", "bio", "pronouns", "statusLine", "isOwner", "setupRequired"]);
    let after = until(&mut ws, "chat:new").await;
    assert_eq!(names(&after), ["server:setup_required", "server:details", "server:info", "server:clients", "members:list", "chat:new"]);
    assert_eq!(after[5].1["sender_server_id"], "system");
    let list = after[4].1.as_array().unwrap();
    assert_eq!((list.len(), &list[0]["nickname"], &list[0]["role"], &list[0]["status"]), (1, &json!("Kari"), &json!("owner"), &json!("online")));
    let access = gryt_server::auth::tokens::verify_access_token(joined["accessToken"].as_str().unwrap(), "s", now_s(), false);
    assert_eq!(access.unwrap().server_host, addr);

    let (event, data) = emit(&mut ws, "token:refresh", json!({ "refreshToken": joined["refreshToken"] })).await;
    assert_eq!(event, "token:refreshed", "{data}");
    let (event, data) = emit(&mut ws, "token:refresh", json!({ "accessToken": data["accessToken"] })).await;
    assert_eq!(event, "token:refreshed", "{data}");
    let (_, data) = emit(&mut ws, "token:refresh", json!({ "accessToken": "junk" })).await;
    assert_eq!(data, "Invalid access token");

    let mut other = open(&url).await;
    let (_, data) = join_as(&mut other, &gryt_core::identity::Identity::generate(), "Nils").await;
    assert_eq!(data["error"], "invite_required");
    let (_, data) = join_as(&mut other, &gryt_core::identity::Identity::generate(), "[bot] Nils").await;
    assert_eq!(data["error"], "nickname_reserved");
    let (_, data) = emit(&mut other, "server:verify", json!({})).await;
    assert_eq!(data["error"], "challenge_expired");

    let db = gryt_server::db::open(&dir).unwrap();
    db.execute("INSERT INTO bans (gryt_user_id, banned_by_server_user_id, created_at) VALUES (?, 'x', '')", [owner.subject()]).unwrap();
    let (_, data) = emit(&mut ws, "token:refresh", json!({ "refreshToken": joined["refreshToken"] })).await;
    assert_eq!(data, json!({ "error": "banned", "message": "You are banned from this server." }));
    let (_, data) = join_as(&mut ws, &owner, "Kari").await;
    assert_eq!(data, json!({ "error": "join_refused", "message": "Sorry, you can't join this server." }));
}

fn now_s() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

#[tokio::test]
async fn an_account_only_server_refuses_a_local_key() {
    let dir = scratch();
    let (mut ws, _, _) = serve(&[], Some(&dir)).await;
    let (_, data) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    assert_eq!(data, json!({ "error": "identity_tier_refused", "tier": "local", "message": "This server requires a Gryt account to join." }));
}

#[tokio::test]
async fn a_saved_token_restores_the_session_and_info_shows_the_version() {
    let dir = scratch();
    let (mut ws, addr, url) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("SERVER_VERSION", "9.9.9")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let token = joined["accessToken"].as_str().unwrap().to_string();

    let (event, info) = emit(&mut ws, "server:info", json!(null)).await;
    assert_eq!((event.as_str(), info["version"].clone(), info["members"].clone()), ("server:info", json!("9.9.9"), json!("1")));
    let keys: Vec<&str> = info.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["name", "description", "members", "version", "identityTiers", "joinPolicy", "encryptedDirectMessages", "mls"]);

    let mut other = open(&url).await;
    let (event, key) = emit(&mut other, "session:restore", json!({ "accessToken": token })).await;
    assert_eq!(event, "file:key");
    assert_eq!(key["user"], joined["fileKey"]["user"]);
    let mut after = until(&mut other, "server:info").await;
    after.retain(|(e, _)| e != "server:clients");
    assert_eq!(names(&after), ["server:details", "server:info"]);
    assert_eq!(after[1].1["version"], "9.9.9");
    assert_eq!(after[0].1["server_info"]["engine"], "rust");
    let (event, both) = until(&mut ws, "server:clients").await.pop().unwrap();
    assert_eq!((event.as_str(), both.as_object().unwrap().len()), ("server:clients", 2));

    let get = |auth: Option<String>| {
        let addr = addr.clone();
        async move {
            let mut s = tokio::net::TcpStream::connect(&addr).await.unwrap();
            let auth = auth.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
            tokio::io::AsyncWriteExt::write_all(&mut s, format!("GET /info HTTP/1.1\r\nHost: {addr}\r\n{auth}Connection: close\r\n\r\n").as_bytes()).await.unwrap();
            let mut out = String::new();
            tokio::io::AsyncReadExt::read_to_string(&mut s, &mut out).await.unwrap();
            serde_json::from_str::<Value>(out.split("\r\n\r\n").nth(1).unwrap()).unwrap()
        }
    };
    let public = get(None).await;
    assert_eq!((public["members"].clone(), public.get("version")), (json!("1"), None));
    assert_eq!(get(Some(token.clone())).await["version"], "9.9.9");
    gryt_server::db::open(&dir).unwrap().execute_batch("UPDATE server_config SET discoverable = 0, display_name = 'Hytta'").unwrap();
    assert_eq!(get(None).await, json!({ "error": "not_found" }));
    assert_eq!(get(Some(token)).await["name"], "Hytta");
}

#[tokio::test]
async fn server_discoverable_false_hides_a_server_whose_database_says_discoverable() {
    let dir = scratch();
    gryt_server::db::members::seed_server_config(&gryt_server::db::open(&dir).unwrap(), 0, None, None, true).unwrap();
    let (_ws, addr, _) = serve(&[("SERVER_DISCOVERABLE", "false")], Some(&dir)).await;
    let flag: i64 = gryt_server::db::open(&dir).unwrap().query_row("SELECT discoverable FROM server_config", [], |r| r.get(0)).unwrap();
    assert_eq!(flag, 1);
    let mut s = tokio::net::TcpStream::connect(&addr).await.unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut s, format!("GET /info HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
    let mut out = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut s, &mut out).await.unwrap();
    assert!(out.starts_with("HTTP/1.1 404"), "{out}");
}

#[tokio::test]
async fn an_invite_link_says_who_sent_it_even_on_a_hidden_server() {
    let dir = scratch();
    let (_ws, addr, _) = serve(&[], Some(&dir)).await;
    gryt_server::db::open(&dir).unwrap().execute_batch(
        "UPDATE server_config SET discoverable = 0, display_name = 'Hytta';
         INSERT INTO users (gryt_user_id, server_user_id, nickname, created_at, last_seen) VALUES ('g1', 'u1', 'Kari', '', '');
         INSERT INTO invites (code, created_by_server_user_id, max_uses, uses_remaining, created_at) VALUES ('abc', 'u1', 2, 2, '');",
    ).unwrap();
    let get = |path: &'static str| {
        let addr = addr.clone();
        async move {
            let mut s = tokio::net::TcpStream::connect(&addr).await.unwrap();
            tokio::io::AsyncWriteExt::write_all(&mut s, format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
            let mut out = String::new();
            tokio::io::AsyncReadExt::read_to_string(&mut s, &mut out).await.unwrap();
            let status: u16 = out[9..12].parse().unwrap();
            (status, serde_json::from_str::<Value>(out.split("\r\n\r\n").nth(1).unwrap()).unwrap())
        }
    };
    assert_eq!(get("/api/invites/ABC").await, (200, json!({ "code": "abc", "serverName": "Hytta", "inviter": "Kari", "expiresAt": null, "usesRemaining": 2 })));
    assert_eq!(get("/api/invites/nope").await, (404, json!({ "error": "not_found" })));
}

#[tokio::test]
async fn identify_proves_one_key_across_restarts() {
    use gryt_core::server_pins::{Decision, Pins};
    let dir = scratch();
    let env = [("DATA_DIR", dir.to_str().unwrap()), ("EXTERNAL_HOST", "chat.test")];
    let (mut ws, _) = connect(&env).await;
    assert_eq!(emit(&mut ws, "server:identify", json!({})).await.1, json!({ "error": "invalid_nonce" }));
    assert_eq!(emit(&mut ws, "server:identify", json!({ "clientNonce": "é".repeat(257) })).await.1, json!({ "error": "invalid_nonce" }));

    let mut pins = Pins::default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let (event, data) = emit(&mut ws, "server:identify", json!({ "clientNonce": "a" })).await;
    assert_eq!((event.as_str(), &data["vouches"]), ("server:identity", &json!([])));
    let first = pins.evaluate("chat.test", data["proof"].as_str(), "a", &[], now).unwrap();
    assert!(matches!(first, Decision::Pin { .. }), "{first:?}");
    pins.apply("chat.test", &first, now);

    let (mut ws, _) = connect(&env).await;
    let (_, data) = emit(&mut ws, "server:identify", json!({ "clientNonce": "b" })).await;
    let again = pins.evaluate("chat.test", data["proof"].as_str(), "b", &[], now).unwrap();
    assert!(matches!(again, Decision::Trusted { moved_from: None, .. }), "{again:?}");
}

#[tokio::test]
async fn details_seed_the_sidebar_and_a_paused_plan_keeps_only_the_owner() {
    let dir = scratch();
    let (mut ws, _, url) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("SFU_PUBLIC_HOST", "ws://sfu.test")], Some(&dir)).await;
    let (_, _) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let (event, d) = emit(&mut ws, "server:details", json!(null)).await;
    assert_eq!(event, "server:details");
    let ids: Vec<&str> = d["channels"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["general", "random", "voice"]);
    assert_eq!(d["sidebar_items"][0], json!({ "id": "sb_ch_general", "kind": "channel", "position": 10, "channelId": "general" }));
    assert_eq!((&d["server_info"]["role"], &d["server_info"]["is_owner"], &d["sfu_host"]), (&json!("owner"), &json!(true), &json!("ws://sfu.test")));
    let clients: Vec<&Value> = d["clients"].as_object().unwrap().values().collect();
    assert_eq!((clients.len(), &clients[0]["nickname"], clients[0].get("accessToken")), (1, &json!("Kari"), None));

    let mut other = open(&url).await;
    assert_eq!(emit(&mut other, "server:details", json!(null)).await.1["error"], "join_required");
    gryt_server::db::open(&dir).unwrap().execute("UPDATE server_config SET plan_mode = 'paused'", []).unwrap();
    let (event, data) = emit(&mut other, "server:join", json!({ "nickname": "Nils" })).await;
    assert_eq!((event.as_str(), &data["error"], &data["event"]), ("server:plan_mode", &json!("paused"), &json!("server:join")));
    other.send(Message::text(format!("42{}", json!(["chat:send", { "conversationId": "general", "accessToken": "x", "text": "hi", "nonce": "n-1" }])))).await.unwrap();
    let refused: Value = serde_json::from_str(next(&mut other).await.strip_prefix("42").unwrap()).unwrap();
    assert_eq!((&refused[0], &refused[1]["error"], &refused[2]), (&json!("chat:error"), &json!("paused"), &json!({ "nonce": "n-1" })));
    assert_eq!(emit(&mut ws, "server:details", json!(null)).await.0, "server:details");
}

#[tokio::test]
async fn history_pages_hide_nothing_they_should_show_and_prune_empty_messages() {
    let dir = scratch();
    let (mut ws, _, url) = serve(&[("GRYT_IDENTITY_TIERS", "local")], Some(&dir)).await;
    join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let db = gryt_server::db::open(&dir).unwrap();
    db.execute("DELETE FROM messages WHERE sender_server_id = 'system'", []).unwrap();
    let me: String = db.query_row("SELECT server_user_id FROM users", [], |r| r.get(0)).unwrap();
    for (id, at, text, files) in [("a", "01", Some("hi"), None), ("b", "02", Some(" "), Some(r#"["gone"]"#)), ("c", "03", Some("there"), None)] {
        db.execute(
            "INSERT INTO messages (conversation_id, message_id, sender_server_id, text, attachments, created_at) VALUES ('general', ?, ?, ?, ?, ?)",
            rusqlite::params![id, me, text, files, format!("2026-11-01T00:00:{at}.000Z")],
        )
        .unwrap();
    }
    let (event, h) = emit(&mut ws, "chat:fetch", json!({ "conversationId": "general", "limit": 2 })).await;
    assert_eq!(event, "chat:history", "{h}");
    let ids: Vec<&str> = h["items"].as_array().unwrap().iter().map(|m| m["message_id"].as_str().unwrap()).collect();
    assert_eq!((ids, &h["hasMore"], &h["items"][0]["sender_nickname"]), (vec!["c"], &json!(false), &json!("Kari")));
    let left: i64 = db.query_row("SELECT count(*) FROM messages WHERE message_id = 'b'", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0, "a message with no text and no files left is deleted on read, as TS does");

    let mut stranger = open(&url).await;
    let (_, refusal) = emit(&mut stranger, "chat:fetch", json!({ "conversationId": "general" })).await;
    assert_eq!(refusal["error"], "unidentified");
}

#[tokio::test]
async fn a_send_reaches_readers_once_and_a_resend_only_echoes() {
    let dir = scratch();
    let (mut ws, _, url) = serve(&[("GRYT_IDENTITY_TIERS", "local")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "members:list").await;
    let token = joined["accessToken"].clone();
    let mut other = open(&url).await;
    emit(&mut other, "session:restore", json!({ "accessToken": token })).await;
    until(&mut other, "server:info").await;
    until(&mut ws, "server:clients").await;

    let send = json!({ "conversationId": "general", "accessToken": token, "text": " hi ", "nonce": "n1" });
    let (event, mine) = emit(&mut ws, "chat:send", send.clone()).await;
    assert_eq!((event.as_str(), &mine["text"], &mine["nonce"], &mine["sender_nickname"]), ("chat:new", &json!("hi"), &json!("n1"), &json!("Kari")));
    let (_, theirs) = until(&mut other, "chat:new").await.pop().unwrap();
    assert_eq!((theirs.get("nonce"), &theirs["message_id"]), (None, &mine["message_id"]));

    let (_, again) = emit(&mut ws, "chat:send", send).await;
    assert_eq!(again["message_id"], mine["message_id"]);
    let db = gryt_server::db::open(&dir).unwrap();
    let rows: i64 = db.query_row("SELECT count(*) FROM messages WHERE text = 'hi'", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 1);

    let poll = json!({ "conversationId": "general", "accessToken": token, "poll": { "question": "q" }, "nonce": "n2" });
    ws.send(Message::text(format!("42{}", json!(["chat:send", poll])))).await.unwrap();
    let refusal: Value = serde_json::from_str(next(&mut ws).await.strip_prefix("42").unwrap()).unwrap();
    assert_eq!((&refusal[0], &refusal[1]["error"], &refusal[2]), (&json!("chat:error"), &json!("poll_options"), &json!({ "nonce": "n2" })));
}

fn frames(out: &[gryt_core::session::Action]) -> Vec<String> {
    out.iter().filter_map(|a| match a { gryt_core::session::Action::Send(f) => Some(f.clone()), _ => None }).collect()
}

async fn session_proved_by(prover: &mut Ws, t: &mut Ws, t_addr: &str) -> (gryt_core::session::Session, String) {
    let pins = std::sync::Arc::new(std::sync::Mutex::new(gryt_core::server_pins::Pins::default()));
    let mut s = gryt_core::session::Session::new(gryt_core::identity::Identity::generate(), "Kari", t_addr).with_pins(pins);
    s.start();
    let identify = frames(&s.on_frame(r#"40{"sid":"a"}"#)).remove(0);
    prover.send(Message::text(identify)).await.unwrap();
    let join = frames(&s.on_frame(&next(prover).await)).remove(0);
    t.send(Message::text(join)).await.unwrap();
    (s, next(t).await)
}

#[tokio::test]
async fn a_join_relayed_from_another_server_is_refused() {
    let (dir_t, dir_m) = (scratch(), scratch());
    let (mut t, t_addr, t_url) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("DATA_DIR", dir_t.to_str().unwrap())], Some(&dir_t)).await;
    let (mut m, _, _) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("DATA_DIR", dir_m.to_str().unwrap())], Some(&dir_m)).await;

    let (mut s, challenge) = session_proved_by(&mut m, &mut t, &t_addr).await;
    assert!(challenge.contains(r#""serverKey":"#), "{challenge}");
    let out = s.on_frame(&challenge);
    assert!(frames(&out).is_empty(), "{out:?}");

    let mut t2 = open(&t_url).await;
    let (mut s, challenge) = session_proved_by(&mut m, &mut t2, &t_addr).await;
    let stripped = strip_server_key(&challenge);
    t2.send(Message::text(frames(&s.on_frame(&stripped)).remove(0))).await.unwrap();
    let (e, data) = until(&mut t2, "server:error").await.pop().unwrap();
    assert_eq!((e.as_str(), &data["reason"]), ("server:error", &json!("server_key_mismatch")));

    let mut t3 = open(&t_url).await;
    let mut prover = open(&t_url).await;
    let (mut s, challenge) = session_proved_by(&mut prover, &mut t3, &t_addr).await;
    t3.send(Message::text(frames(&s.on_frame(&challenge)).remove(0))).await.unwrap();
    let (e, data) = emit_reply(&mut t3).await;
    assert_eq!(e, "server:joined", "{data}");
}

fn strip_server_key(frame: &str) -> String {
    let mut v: Value = serde_json::from_str(frame.strip_prefix("42").unwrap()).unwrap();
    v[1].as_object_mut().unwrap().remove("serverKey");
    format!("42{v}")
}

async fn emit_reply(ws: &mut Ws) -> (String, Value) {
    let v: Value = serde_json::from_str(next(ws).await.strip_prefix("42").unwrap()).unwrap();
    (v[0].as_str().unwrap().to_string(), v[1].clone())
}

#[tokio::test]
async fn a_legacy_assertion_joins_until_the_key_is_required() {
    for (required, expected) in [("false", "server:joined"), ("true", "server:error")] {
        let dir = scratch();
        let (mut ws, _, _) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("DATA_DIR", dir.to_str().unwrap()), ("GRYT_REQUIRE_SERVER_KEY", required)], Some(&dir)).await;
        let (e, data) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
        assert_eq!(e, expected, "{data}");
    }
}

async fn fake_sfu() -> (String, tokio::sync::mpsc::UnboundedReceiver<Value>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("ws://{}", listener.local_addr().unwrap());
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        while let Some(Ok(Message::Text(t))) = ws.next().await {
            let v: Value = serde_json::from_str(&t).unwrap();
            if v["event"] == "user_capabilities" {
                let _ = tx.send(serde_json::from_str(v["data"].as_str().unwrap()).unwrap());
            }
        }
    });
    (host, rx)
}

#[tokio::test]
async fn a_server_mute_takes_speak_away_at_the_sfu_and_unmute_gives_it_back() {
    let (sfu, mut caps) = fake_sfu().await;
    let dir = scratch();
    let env = [("GRYT_IDENTITY_TIERS", "local"), ("JWT_SECRET", "s"), ("SFU_WS_HOST", sfu.as_str()), ("SERVER_PASSWORD", "sfu-secret")];
    let (mut ws, _, url) = serve(&env, Some(&dir)).await;
    let (_, owner) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    let db = gryt_server::db::open(&dir).unwrap();
    db.execute_batch("UPDATE server_config SET join_policy = 'open'; INSERT INTO channels (channel_id, name, type, created_at, updated_at) VALUES ('talk', 'Talk', 'voice', '', '');").unwrap();

    let mut member = open(&url).await;
    let (event, joined) = join_as(&mut member, &gryt_core::identity::Identity::generate(), "Nils").await;
    assert_eq!(event, "server:joined", "{joined}");
    let sid = gryt_server::auth::tokens::verify_access_token(joined["accessToken"].as_str().unwrap(), "s", now_s(), false).unwrap().server_user_id;
    member.send(Message::text(format!("42{}", json!(["voice:room:request", "talk"])))).await.unwrap();
    until(&mut member, "voice:room:granted").await;
    member.send(Message::text(format!("42{}", json!(["voice:channel:joined", true])))).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;

    for muted in [true, false] {
        ws.send(Message::text(format!("42{}", json!(["server:mute", { "accessToken": owner["accessToken"], "targetServerUserId": sid, "muted": muted }])))).await.unwrap();
        until(&mut ws, "server:mute:success").await;
        let pushed = tokio::time::timeout(std::time::Duration::from_secs(2), caps.recv()).await.expect("no capability push").unwrap();
        assert_eq!((pushed["room_id"].as_str(), pushed["user_id"].as_str()), (Some(format!("{}_talk", pushed["server_id"].as_str().unwrap()).as_str()), Some(sid.as_str())));
        let speaks = pushed["capabilities"].as_array().unwrap().contains(&json!("speak"));
        assert_eq!(speaks, !muted, "{pushed}");
    }
}

async fn act(ws: &mut Ws, event: &str, data: Value, expect: &str) -> Value {
    ws.send(Message::text(format!("42{}", json!([event, data])))).await.unwrap();
    loop {
        let v: Value = serde_json::from_str(next(ws).await.strip_prefix("42").unwrap()).unwrap();
        assert_ne!(v[0], "chat:error", "{event}: {}", v[1]);
        if v[0] == expect {
            return v[1].clone();
        }
    }
}

async fn first_page(ws: &mut Ws) -> Vec<Value> {
    act(ws, "chat:fetch", json!({ "conversationId": "general" }), "chat:history").await["items"].as_array().unwrap().clone()
}

#[tokio::test]
async fn a_cached_first_page_follows_every_change() {
    let dir = scratch();
    let (mut ws, _, _) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("MESSAGE_CACHE_TTL_MS", "600000")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let token = joined["accessToken"].clone();
    let at = |id: &Value| json!({ "conversationId": "general", "messageId": id, "accessToken": token });
    let with = |mut v: Value, k: &str, x: Value| {
        v[k] = x;
        v
    };
    let find = |page: &[Value], id: &Value| page.iter().find(|m| &m["message_id"] == id).cloned();

    let before = first_page(&mut ws).await.len();
    let sent = act(&mut ws, "chat:send", json!({ "conversationId": "general", "accessToken": token, "text": "one" }), "chat:new").await;
    let id = sent["message_id"].clone();
    assert_eq!(first_page(&mut ws).await.len(), before + 1, "send");

    act(&mut ws, "chat:edit", with(at(&id), "text", json!("uno")), "chat:edited").await;
    assert_eq!(find(&first_page(&mut ws).await, &id).unwrap()["text"], "uno", "edit");

    act(&mut ws, "chat:react", with(at(&id), "reactionSrc", json!("👍")), "chat:reaction").await;
    assert!(find(&first_page(&mut ws).await, &id).unwrap()["reactions"].is_array(), "react");

    act(&mut ws, "chat:pin", with(at(&id), "pinned", json!(true)), "chat:pinned").await;
    assert!(find(&first_page(&mut ws).await, &id).unwrap()["pinned_at"].is_string(), "pin");

    let poll = json!({ "conversationId": "general", "accessToken": token, "poll": { "question": "q", "options": ["a", "b"] } });
    let poll_id = act(&mut ws, "chat:send", poll, "chat:new").await["message_id"].clone();
    let unvoted = find(&first_page(&mut ws).await, &poll_id).unwrap()["poll"].clone();
    act(&mut ws, "poll:vote", with(at(&poll_id), "choices", json!([0])), "poll:updated").await;
    assert_ne!(find(&first_page(&mut ws).await, &poll_id).unwrap()["poll"], unvoted, "vote");

    act(&mut ws, "chat:delete", at(&id), "chat:deleted").await;
    assert_eq!(find(&first_page(&mut ws).await, &id), None, "delete");
}

async fn http(addr: &str, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, Value) {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    tokio::io::AsyncWriteExt::write_all(&mut s, head.as_bytes()).await.unwrap();
    let mut out = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut s, &mut out).await.unwrap();
    let status = out.split(' ').nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(out.split("\r\n\r\n").nth(1).unwrap_or("null")).unwrap_or(Value::Null))
}

#[tokio::test]
async fn refused_requests_are_answered_before_their_body_is_read() {
    let dir = scratch();
    let (mut ws, addr, url) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("JWT_SECRET", "s")], Some(&dir)).await;
    let (_, owner) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    gryt_server::db::open(&dir).unwrap().execute_batch("UPDATE server_config SET join_policy = 'open'").unwrap();
    let mut other = open(&url).await;
    let (event, member) = join_as(&mut other, &gryt_core::identity::Identity::generate(), "Nils").await;
    assert_eq!(event, "server:joined", "{member}");
    let (owner, member) = (owner["accessToken"].as_str().unwrap(), member["accessToken"].as_str().unwrap());

    for path in ["/api/discord/link", "/api/discord/bridge/x", "/api/imports/discord", "/api/emojis/owl"] {
        let method = if path.starts_with("/api/emojis") { "PATCH" } else { "POST" };
        assert_eq!(http(&addr, method, path, None, "{nope").await.0, 401, "{path}");
    }
    for path in ["/api/discord/bridge/x", "/api/imports/discord"] {
        assert_eq!(http(&addr, "POST", path, Some(member), "{nope").await.0, 403, "{path}");
    }
    assert_eq!(http(&addr, "POST", "/api/discord/link", Some(member), "{nope").await.0, 400);
    assert_eq!(http(&addr, "POST", "/api/imports/discord", Some(owner), "{nope").await.0, 400);

    let same = r#"{"name":"owl"}"#;
    assert_eq!(http(&addr, "PATCH", "/api/emojis/owl", Some(member), same).await.0, 403);
    assert_eq!(http(&addr, "PATCH", "/api/emojis/owl", Some(owner), same).await.1["error"], "not_found");
}

async fn wait_for(ws: &mut Ws, event: &str, data: Value, expect: &str) -> Value {
    ws.send(Message::text(format!("42{}", json!([event, data])))).await.unwrap();
    until(ws, expect).await.pop().unwrap().1
}

#[tokio::test]
async fn a_new_member_reads_the_rules_and_agrees_before_writing() {
    let dir = scratch();
    let (mut ws, _, url) = serve(&[("GRYT_IDENTITY_TIERS", "local")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let owner = joined["accessToken"].clone();
    let made = wait_for(&mut ws, "server:channels:upsert", json!({ "accessToken": owner, "channelId": "chan_readme", "name": "Readme", "type": "text", "layout": "readme" }), "server:details").await;
    let book = |d: &Value| d["channels"].as_array().unwrap().iter().find(|c| c["id"] == "chan_readme").cloned().unwrap();
    assert_eq!((&book(&made)["layout"], &book(&made)["canSend"]), (&json!("readme"), &json!(false)));

    let page = json!({ "accessToken": owner, "channelId": "chan_readme", "title": "Rules", "kind": "rules", "text": "1. Be nice", "poll": { "question": "Fair?", "options": ["Yes", "No"] } });
    let id = wait_for(&mut ws, "readme:save", page, "readme:saved").await["pageId"].clone();
    let set = json!({ "accessToken": owner, "channelId": "chan_readme", "gate": { "pageId": id, "on": true }, "defaults": { "toc": false }, "own": { id.as_str().unwrap(): { "pic": true } }, "banner": { "value": { "scene": "city" } } });
    until(&mut ws, "server:details").await;
    let after = book(&wait_for(&mut ws, "readme:set", set, "server:details").await)["readme"].clone();
    assert_eq!((&after["defaults"], &after["banner"]), (&json!({ "toc": false }), &json!({ "scene": "city" })));
    assert_eq!((&after["pages"][0]["title"], &after["pages"][0]["gate"], &after["pages"][0]["own"]), (&json!("Rules"), &json!(true), &json!({ "pic": true })));

    gryt_server::db::open(&dir).unwrap().execute_batch("UPDATE server_config SET join_policy = 'open'").unwrap();
    let mut other = open(&url).await;
    let (event, joined) = join_as(&mut other, &gryt_core::identity::Identity::generate(), "Nils").await;
    assert_eq!(event, "server:joined", "{joined}");
    let me = joined["accessToken"].clone();
    let details = wait_for(&mut other, "server:details", json!(null), "server:details").await;
    assert_eq!(details["server_info"]["agree_first"], json!({ "channelId": "chan_readme", "pageId": id }));
    let general = |d: &Value| d["channels"].as_array().unwrap().iter().find(|c| c["id"] == "general").cloned().unwrap();
    assert_eq!(general(&details)["canSend"], false);
    let hello = json!({ "conversationId": "general", "accessToken": me, "text": "hi" });
    assert_eq!(wait_for(&mut other, "chat:send", hello.clone(), "chat:error").await["error"], "agree_first");
    assert_eq!(wait_for(&mut other, "readme:save", json!({ "accessToken": me, "channelId": "chan_readme", "title": "x" }), "server:error").await["error"], "forbidden");
    let read = wait_for(&mut other, "readme:get", json!({ "accessToken": me, "channelId": "chan_readme" }), "readme:pages").await;
    assert_eq!((&read["messages"][0]["text"], &read["messages"][0]["poll"]["question"]), (&json!("1. Be nice"), &json!("Fair?")));

    let freed = wait_for(&mut other, "readme:agree", json!({ "accessToken": me, "pageId": id }), "server:details").await;
    assert_eq!((&freed["server_info"]["agree_first"], &general(&freed)["canSend"]), (&json!(null), &json!(true)));
    assert_eq!(wait_for(&mut other, "chat:send", hello, "chat:new").await["text"], "hi");
    let book_send = json!({ "conversationId": "chan_readme", "accessToken": me, "text": "hi" });
    assert_eq!(wait_for(&mut other, "chat:send", book_send, "chat:error").await["error"], "readme_channel");

    let on_page = json!({ "conversationId": "chan_readme", "messageId": id, "accessToken": owner, "text": "x" });
    for event in ["chat:edit", "chat:delete"] {
        assert_eq!(wait_for(&mut ws, event, on_page.clone(), "chat:error").await["error"], "readme_page", "{event}");
    }
    let topic = json!({ "conversationId": "chan_readme", "accessToken": owner, "title": "x" });
    assert_eq!(wait_for(&mut ws, "forum:topic:create", topic, "forum:error").await["error"], "readme_channel");

    let mut third = open(&url).await;
    let (_, joined) = join_as(&mut third, &gryt_core::identity::Identity::generate(), "Mia").await;
    let react = json!({ "conversationId": "chan_readme", "messageId": id, "accessToken": joined["accessToken"], "reactionSrc": "👍" });
    until(&mut third, "members:list").await;
    let freed = wait_for(&mut third, "chat:react", react, "server:details").await;
    assert_eq!(freed["server_info"]["agree_first"], json!(null), "a reaction agrees too");
}

#[tokio::test]
async fn an_edit_can_drop_and_add_files() {
    let dir = scratch();
    let (mut ws, _, _) = serve(&[("GRYT_IDENTITY_TIERS", "local")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let token = joined["accessToken"].clone();
    let db = gryt_server::db::open(&dir).unwrap();
    let me: String = db.query_row("SELECT server_user_id FROM users", [], |r| r.get(0)).unwrap();
    for f in ["f1", "f2", "f3"] {
        db.execute("INSERT INTO files (file_id, s3_key, original_name, mime, uploaded_by_server_user_id, created_at) VALUES (?, ?, 'a.png', 'image/png', ?, 'x')", [f, f, &me]).unwrap();
    }
    let sent = act(&mut ws, "chat:send", json!({ "conversationId": "general", "accessToken": token, "text": "two", "attachments": ["f1", "f2"] }), "chat:new").await;
    let at = json!({ "conversationId": "general", "messageId": sent["message_id"], "accessToken": token });
    let carried = |db: &rusqlite::Connection| -> Vec<String> {
        db.prepare("SELECT file_id FROM message_attachments ORDER BY file_id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };

    let mut edit = at.clone();
    edit["text"] = json!("");
    edit["attachments"] = json!(["f1"]);
    let edited = act(&mut ws, "chat:edit", edit.clone(), "chat:edited").await;
    assert_eq!((&edited["attachments"], &edited["text"]), (&json!(["f1"]), &Value::Null));
    assert_eq!(carried(&db), ["f1"]);

    edit["attachments"] = json!(["f1", "f3"]);
    act(&mut ws, "chat:edit", edit.clone(), "chat:edited").await;
    assert_eq!(carried(&db), ["f1", "f3"]);

    edit["attachments"] = json!(["f1", "nope"]);
    let (event, refusal) = emit(&mut ws, "chat:edit", edit.clone()).await;
    assert_eq!((event.as_str(), refusal.as_str()), ("chat:error", Some("Attachment not found: nope")));

    edit["attachments"] = json!([]);
    let (event, refusal) = emit(&mut ws, "chat:edit", edit).await;
    assert_eq!((event.as_str(), refusal.as_str()), ("chat:error", Some("Edited message cannot be empty")));

    let mut text_only = at;
    text_only["text"] = json!("still here");
    let kept = act(&mut ws, "chat:edit", text_only, "chat:edited").await;
    assert_eq!(kept["attachments"], json!(["f1", "f3"]), "no attachments key leaves the files alone");
}

#[tokio::test]
async fn a_sealed_message_is_edited_only_by_a_new_seal() {
    let dir = scratch();
    let (mut ws, _, _) = serve(&[("GRYT_IDENTITY_TIERS", "local")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let token = joined["accessToken"].clone();
    let db = gryt_server::db::open(&dir).unwrap();
    let me: String = db.query_row("SELECT server_user_id FROM users", [], |r| r.get(0)).unwrap();
    db.execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, sealed, created_at) VALUES ('general', 'sealed-1', ?, NULL, '{\"old\":1}', 'x')", [&me]).unwrap();
    let at = json!({ "conversationId": "general", "messageId": "sealed-1", "accessToken": token });

    let mut plain = at.clone();
    plain["text"] = json!("in the clear");
    let (event, refusal) = emit(&mut ws, "chat:edit", plain).await;
    assert_eq!((event.as_str(), refusal["error"].as_str()), ("chat:error", Some("sealed_not_editable")));

    let mut both = at.clone();
    both["text"] = json!("x");
    both["sealed"] = json!("{\"new\":1}");
    let (event, refusal) = emit(&mut ws, "chat:edit", both).await;
    assert_eq!((event.as_str(), refusal.as_str()), ("chat:error", Some("A message is sealed or it is not.")));

    let mut resealed = at;
    resealed["text"] = json!("");
    resealed["sealed"] = json!("{\"new\":1}");
    let edited = act(&mut ws, "chat:edit", resealed, "chat:edited").await;
    assert_eq!((&edited["sealed"], &edited["text"]), (&json!("{\"new\":1}"), &Value::Null));
    assert!(edited["edited_at"].is_string());

    let sent = act(&mut ws, "chat:send", json!({ "conversationId": "general", "accessToken": token, "text": "plain" }), "chat:new").await;
    let sneaky = json!({ "conversationId": "general", "messageId": sent["message_id"], "accessToken": token, "text": "", "sealed": "{}" });
    let (event, refusal) = emit(&mut ws, "chat:edit", sneaky).await;
    assert_eq!((event.as_str(), refusal.as_str()), ("chat:error", Some("A message is sealed or it is not.")));
}

#[tokio::test]
async fn an_edit_is_held_to_what_a_new_message_is() {
    let dir = scratch();
    let (mut ws, addr, url) = serve(&[("GRYT_IDENTITY_TIERS", "local"), ("JWT_SECRET", "s")], Some(&dir)).await;
    let (_, joined) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let db = gryt_server::db::open(&dir).unwrap();
    db.execute_batch("UPDATE server_config SET join_policy = 'open', profanity_mode = 'block'").unwrap();
    let mut other = open(&url).await;
    join_as(&mut other, &gryt_core::identity::Identity::generate(), "Nils").await;
    until(&mut other, "members:list").await;
    until(&mut ws, "chat:new").await;
    let token = joined["accessToken"].clone();
    let id_of = |nick: &str| db.query_row("SELECT server_user_id, gryt_user_id FROM users WHERE nickname = ?", [nick], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap();
    let ((me, _), (peer, peer_gryt)) = (id_of("Kari"), id_of("Nils"));

    let sent = act(&mut ws, "chat:send", json!({ "conversationId": "general", "accessToken": token, "text": "hi" }), "chat:new").await;
    let refused = wait_for(&mut ws, "chat:edit", json!({ "conversationId": "general", "messageId": sent["message_id"], "accessToken": token, "text": "shit" }), "chat:error").await;
    assert_eq!(refused, "Message blocked: contains profanity.");

    db.execute_batch("INSERT INTO conversations (conversation_id, kind, created_at) VALUES ('dm_x', 'dm', '2026-01-01T00:00:00.000Z')").unwrap();
    for sid in [&me, &peer] {
        db.execute("INSERT INTO conversation_members (conversation_id, server_user_id, created_at) VALUES ('dm_x', ?, '2026-01-01T00:00:00.000Z')", [sid]).unwrap();
    }
    db.execute("INSERT INTO messages (conversation_id, message_id, sender_server_id, text, created_at) VALUES ('dm_x', 'm1', ?, 'hi', '2026-01-01T00:00:00.000Z')", [&me]).unwrap();
    let edit = |text: &str| json!({ "conversationId": "dm_x", "messageId": "m1", "accessToken": token, "text": text });
    db.execute("INSERT OR REPLACE INTO contact_prefs (gryt_user_id, messages, calls, updated_at) VALUES (?, 'nobody', 'nobody', 'x')", [&peer_gryt]).unwrap();
    assert_eq!(wait_for(&mut ws, "chat:edit", edit("hello"), "chat:error").await["error"], "contact_refused");
    db.execute("UPDATE contact_prefs SET messages = 'everyone' WHERE gryt_user_id = ?", [&peer_gryt]).unwrap();
    assert_eq!(act(&mut ws, "chat:edit", edit("hello"), "chat:edited").await["text"], "hello");
    assert_eq!(until(&mut other, "chat:edited").await.pop().unwrap().1["text"], "hello");
    db.execute_batch("UPDATE server_config SET allow_dms = 0").unwrap();
    assert_eq!(wait_for(&mut ws, "chat:edit", edit("again"), "chat:error").await["error"], "dms_disabled");

    db.execute("UPDATE messages SET poll = ? WHERE message_id = 'm1'", [json!({ "question": "q", "options": ["a", "b"], "anonymous": true, "votes": { &me: [0], &peer: [1] } }).to_string()]).unwrap();
    let (status, page) = http(&addr, "GET", "/api/messages/dm_x", token.as_str(), "").await;
    assert_eq!(status, 200);
    assert!(page["items"][0]["poll"].is_object() && !page.to_string().contains(&format!("\"{peer}\"")), "{page}");
    assert_eq!(http(&addr, "GET", "/api/members", token.as_str(), "").await.0, 200);
}

#[tokio::test]
async fn moving_a_channel_is_checked_however_its_id_is_written() {
    let dir = scratch();
    let (mut ws, _, url) = serve(&[("GRYT_IDENTITY_TIERS", "local")], Some(&dir)).await;
    let (_, owner) = join_as(&mut ws, &gryt_core::identity::Identity::generate(), "Kari").await;
    until(&mut ws, "chat:new").await;
    let db = gryt_server::db::open(&dir).unwrap();
    db.execute_batch(
        "UPDATE server_config SET join_policy = 'open';
         INSERT INTO role_definitions (role_id, name, rank, permissions, created_at, updated_at) VALUES ('tidy', 'Tidy', 50, '[\"manage_sidebar\",\"manage_bots\"]', 'x', 'x');
         INSERT INTO channel_permission_scopes (scope_id, created_at, updated_at) VALUES ('shut', 'x', 'x'), ('wide', 'x', 'x');
         INSERT INTO channel_permission_rules (scope_id, role_id, permission, effect, created_at) VALUES ('shut', 'member', 'read_messages', 'deny', 'x');
         INSERT INTO sidebar_items (item_id, kind, position, label, permission_scope_id, created_at, updated_at) VALUES ('f1', 'folder', 1, 'Shut', 'shut', 'x', 'x'), ('f2', 'folder', 2, 'Wide', 'wide', 'x', 'x');
         INSERT INTO channels (channel_id, name, type, created_at, updated_at) VALUES ('chan_x', 'x', 'text', 'x', 'x');
         INSERT INTO sidebar_items (item_id, kind, position, channel_id, parent_item_id, created_at, updated_at) VALUES ('i1', 'channel', 3, 'chan_x', 'f1', 'x', 'x');
         INSERT INTO bots (registration_id, bot_id, nickname, requested_permissions, granted_permissions, rank, status, created_at, updated_at) VALUES ('r1', 'bot:x', 'Owl', '[]', '[]', 90, 'approved', 'x', 'x');",
    )
    .unwrap();
    let mut other = open(&url).await;
    let (_, joined) = join_as(&mut other, &gryt_core::identity::Identity::generate(), "Nils").await;
    until(&mut other, "members:list").await;
    db.execute("INSERT INTO roles (server_user_id, role, created_at, updated_at) SELECT server_user_id, 'tidy', 'x', 'x' FROM users WHERE nickname = 'Nils'", []).unwrap();
    let token = joined["accessToken"].clone();
    for (kind, channel, parent) in [("channel", "chan_x", "f2"), ("Channel", "chan_x", "f2"), ("channel", " chan_x ", "f2"), ("other", "chan_x", " f2 ")] {
        let item = json!({ "accessToken": token, "itemId": "i1", "kind": kind, "channelId": channel, "parentItemId": parent });
        assert_eq!(wait_for(&mut other, "server:sidebar:item:upsert", item, "server:error").await["permission"], "manage_channels", "{kind} {channel:?} {parent:?}");
    }
    let refused = wait_for(&mut other, "server:bots:decide", json!({ "accessToken": token, "botId": "bot:x", "decision": "denied" }), "server:error").await;
    assert_eq!(refused["error"], "forbidden", "{refused}");
    let status = |db: &rusqlite::Connection| db.query_row("SELECT status FROM bots", [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(status(&db), "approved");
    act(&mut ws, "server:bots:decide", json!({ "accessToken": owner["accessToken"], "botId": "bot:x", "decision": "denied" }), "server:bots").await;
    assert_eq!(status(&db), "denied");
}
