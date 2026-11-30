#![cfg(feature = "linked-voice")]

use futures_util::SinkExt;
use gryt_core::protocol::VoiceGrant;
use gryt_core::sfu::{self, ClientJoin, Envelope, PERIOD_FRAMES};
use gryt_session::voice::{Linked, VoiceEngine};
use gryt_voice_engine::tone;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

const PUBLIC: u16 = 5940;
const CONTROL: u16 = 5941;
const AUDIO_UDP: u16 = 5942;
const AUDIO_TRANSPORT: u16 = 5943;

fn engine() -> (Box<dyn VoiceEngine>, Receiver<String>) {
    let (tx, rx) = channel();
    let engine = Linked::new(move |line| {
        let _ = tx.send(line.to_string());
    })
    .expect("gryt-voice-engine was built without GRYT_VOICE_SRC");
    (Box::new(engine), rx)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_linked_engines_hear_each_others_tone_through_the_sfu() {
    let env = [
        ("PORT", PUBLIC.to_string()),
        ("SFU_CONTROL_PORT", CONTROL.to_string()),
        ("SFU_CONTROL_HOST", "127.0.0.1".into()),
        ("AUDIO_UDP_PORT", AUDIO_UDP.to_string()),
        ("AUDIO_TRANSPORT_PORT", AUDIO_TRANSPORT.to_string()),
        ("ICE_ADVERTISE_IP", "127.0.0.1".into()),
        ("SFU_METRICS_PORT", "0".into()),
        ("DEBUG", "false".into()),
        ("SFU_REQUIRE_CLIENT_TOKEN", "false".into()),
    ];
    let cfg = gryt_sfu::config::Config::from(&env.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).unwrap();
    tokio::spawn(gryt_sfu::http::run(cfg));
    tokio::time::sleep(Duration::from_millis(500)).await;

    let (mut server, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{CONTROL}/server")).await.unwrap();
    let register = serde_json::json!({ "server_id": "srv", "server_password": "sec", "room_id": "srv_voice" });
    server.send(Message::Text(Envelope::new("server_register", &register).unwrap().encode().unwrap().into())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut calls = Vec::new();
    for (user, hz) in [("a", 440), ("b", 660)] {
        let grant = VoiceGrant {
            room_id: "srv_voice".into(),
            join_token: ClientJoin {
                room_id: "srv_voice".into(),
                server_id: "srv".into(),
                server_password: "sec".into(),
                user_id: user.into(),
                ..Default::default()
            },
            sfu_url: format!("ws://127.0.0.1:{PUBLIC}"),
            sfu_urls: vec![],
        };
        let (udp, link) = sfu::join(&grant).await.unwrap();
        tokio::spawn(link.keep_alive());
        let (engine, lines) = engine();
        engine.command(&format!("mic tone:{hz}"));
        engine.command(&udp.start_line(PERIOD_FRAMES));
        engine.command("sending 1");
        calls.push((engine, lines));
    }

    tokio::time::sleep(Duration::from_secs(4)).await;
    let heard = |mic: &str| tone::heard(mic).unwrap_or(0.0);
    let (a, b) = (heard("tone:440"), heard("tone:660"));
    assert!((a - 660.0).abs() < 5.0, "a sends 440 and should hear 660, heard {a}");
    assert!((b - 440.0).abs() < 5.0, "b sends 660 and should hear 440, heard {b}");

    for (engine, lines) in &calls {
        let lines: Vec<String> = lines.try_iter().collect();
        assert_eq!(lines.first().map(String::as_str), Some("started 1"));
        let report = lines.iter().rev().find(|l| l.starts_with("r ")).expect("no report line");
        assert!(report.starts_with("r 0 "), "route should be the first offered address: {report}");
        engine.command("stop");
    }
}
