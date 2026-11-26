//! A socket.io session over a real WebSocket, frame by frame.

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(env: &[(&str, &str)]) -> (Ws, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let cfg = gryt_server::Config::from_map(&env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
    tokio::spawn(gryt_server::serve(listener, cfg, None));
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/socket.io/?EIO=4&transport=websocket")).await.unwrap();
    assert!(next(&mut ws).await.starts_with("0{"));
    ws.send(Message::text("40")).await.unwrap();
    assert!(next(&mut ws).await.starts_with("40{\"sid\""));
    (ws, addr)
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
