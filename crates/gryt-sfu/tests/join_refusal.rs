use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

const PUBLIC: u16 = 6270;
const CONTROL: u16 = 6271;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_join_tells_the_client_no_more_than_that() {
    let env = [("PORT", PUBLIC.to_string()), ("SFU_CONTROL_PORT", CONTROL.to_string()), ("SFU_CONTROL_HOST", "127.0.0.1".into()), ("SFU_METRICS_PORT", "0".into()), ("AUDIO_TRANSPORT_PORT", "0".into()), ("DEBUG", "false".into())];
    let mut cfg = gryt_sfu::config::Config::from(&env.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).unwrap();
    cfg.public_host = "127.0.0.1".into();
    tokio::spawn(gryt_sfu::http::run(cfg));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{PUBLIC}")).await.unwrap();
    let join = json!({ "room_id": "nobody_voice", "server_id": "nobody", "user_token": "x", "user_id": "u" });
    ws.send(Message::Text(json!({ "event": "client_join", "data": join.to_string() }).to_string().into())).await.unwrap();
    let Ok(Some(Ok(Message::Text(t)))) = tokio::time::timeout(Duration::from_secs(2), ws.next()).await else { panic!("no answer to client_join") };
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!((v["event"].as_str(), v["data"].as_str()), (Some("room_error"), Some("Join validation failed")));
}
