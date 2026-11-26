//! A socket.io session over a real WebSocket, frame by frame.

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

/// A connected socket, the address and the URL, so a test can open a second socket.
async fn serve(env: &[(&str, &str)], data: Option<&std::path::Path>) -> (Ws, String, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let cfg = gryt_server::Config::from_map(&env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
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
    ws
}

async fn next(ws: &mut Ws) -> String {
    match ws.next().await.unwrap().unwrap() {
        Message::Text(t) => t.to_string(),
        m => panic!("{m:?}"),
    }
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
    let (_, ch) = emit(ws, "server:join", json!({ "nickname": nickname })).await;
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
    let setup: Value = serde_json::from_str(next(&mut ws).await.strip_prefix("42").unwrap()).unwrap();
    assert_eq!(setup[0], "server:setup_required");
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
