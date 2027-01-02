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
    start_sfu(PUBLIC, CONTROL, AUDIO_TRANSPORT, Some(AUDIO_UDP)).await;
    hear_each_other(PUBLIC, CONTROL, [440, 660], "r 0 ").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_udp_they_hear_each_other_over_the_websocket() {
    start_sfu(5950, 5951, 5953, None).await;
    // The route after the only address, which is how the engine says it's on the WebSocket.
    hear_each_other(5950, 5951, [550, 770], "r 1 ").await;
}

// The Go SFU as most hosts run it: ICE_ADVERTISE_IP and no AUDIO_UDP_PORT. GO_SFU=<public port>,<control port>
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a Go SFU that's running"]
async fn the_go_sfu_is_heard_without_udp() {
    let at = std::env::var("GO_SFU").expect("GO_SFU");
    let (public, control) = at.split_once(',').expect("two ports");
    hear_each_other(public.parse().unwrap(), control.parse().unwrap(), [480, 720], "r 1 ").await;
}

async fn start_sfu(public: u16, control: u16, transport: u16, udp: Option<u16>) {
    let env = [
        ("PORT", public.to_string()),
        ("SFU_CONTROL_PORT", control.to_string()),
        ("SFU_CONTROL_HOST", "127.0.0.1".into()),
        ("AUDIO_UDP_PORT", udp.unwrap_or(0).to_string()),
        ("AUDIO_TRANSPORT_PORT", transport.to_string()),
        ("ICE_ADVERTISE_IP", "127.0.0.1".into()),
        ("SFU_METRICS_PORT", "0".into()),
        ("DEBUG", "false".into()),
        ("SFU_REQUIRE_CLIENT_TOKEN", "false".into()),
    ];
    let cfg = gryt_sfu::config::Config::from(&env.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).unwrap();
    tokio::spawn(gryt_sfu::http::run(cfg));
    tokio::time::sleep(Duration::from_millis(500)).await;
}

async fn hear_each_other(public: u16, control: u16, tones: [u32; 2], route: &str) {
    let (mut server, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{control}/server")).await.unwrap();
    let register = serde_json::json!({ "server_id": "srv", "server_password": "sec", "room_id": "srv_voice" });
    server.send(Message::Text(Envelope::new("server_register", &register).unwrap().encode().unwrap().into())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut calls = Vec::new();
    for (user, hz) in [("a", tones[0]), ("b", tones[1])] {
        let grant = VoiceGrant {
            room_id: "srv_voice".into(),
            join_token: ClientJoin {
                room_id: "srv_voice".into(),
                server_id: "srv".into(),
                server_password: "sec".into(),
                user_id: user.into(),
                ..Default::default()
            },
            sfu_url: format!("ws://127.0.0.1:{public}"),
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

    tokio::time::sleep(Duration::from_secs(6)).await;
    let heard = |hz: u32| tone::heard(&format!("tone:{hz}")).unwrap_or(0.0);
    for (own, other) in [(tones[0], tones[1]), (tones[1], tones[0])] {
        let got = heard(own);
        assert!((got - other as f32).abs() < 5.0, "the one that sends {own} should hear {other}, heard {got}");
    }

    for (engine, lines) in &calls {
        let lines: Vec<String> = lines.try_iter().collect();
        assert_eq!(lines.first().map(String::as_str), Some("started 1"));
        let report = lines.iter().rev().find(|l| l.starts_with("r ")).expect("no report line");
        assert!(report.starts_with(route), "the route should be {route}: {report}");
        engine.command("stop");
    }
}

fn summary(mic: &str) -> String {
    let p = tone::probe(mic).unwrap_or_default();
    let mut l = p.latency_ms.clone();
    l.sort_by(f64::total_cmp);
    let at = |q: f64| l.get(((l.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(f64::NAN);
    let (mut gaps, mut gap_slices, mut worst, mut run, mut seen_loud) = (0, 0, 0, 0, false);
    for &v in &p.envelope {
        if v < 0.05 {
            run += 1;
        } else {
            if seen_loud && run > 0 && run < 34 {
                gaps += 1;
                gap_slices += run;
                worst = worst.max(run);
            }
            run = 0;
            seen_loud = true;
        }
    }
    let secs = p.envelope.len() as f64 * 0.0025;
    eprintln!("{mic}: {gaps} dropouts in {secs:.1} s, {:.1} ms silent in total, worst {:.1} ms", gap_slices as f64 * 2.5, worst as f64 * 2.5);
    format!(
        "{mic}: {} onsets, latency min {:.1} median {:.1} p90 {:.1} max {:.1} ms; {} of {} in-burst windows dropped, longest {} windows, loudest {:.3}",
        l.len(), at(0.0), at(0.5), at(0.9), at(1.0), p.drops, p.windows, p.longest_drop, p.max_rms
    )
}


struct Net { delay_ms: f64, jitter_ms: f64, loss: f64 }

fn net() -> Net {
    let f = |k: &str| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    Net { delay_ms: f("NET_DELAY_MS"), jitter_ms: f("NET_JITTER_MS"), loss: f("NET_LOSS") / 100.0 }
}

// One relay per engine: what it sends goes to the SFU, and back, each packet held for delay plus a random share of jitter.
fn relay(sfu: std::net::SocketAddr, n: &Net, seed: u64) -> std::net::SocketAddr {
    use std::net::UdpSocket;
    let front = UdpSocket::bind("127.0.0.1:0").unwrap();
    let back = UdpSocket::bind("127.0.0.1:0").unwrap();
    back.connect(sfu).unwrap();
    let addr = front.local_addr().unwrap();
    let client = std::sync::Arc::new(std::sync::Mutex::new(None::<std::net::SocketAddr>));
    let (delay, jitter, loss) = (n.delay_ms, n.jitter_ms, n.loss);
    let pipe = move |from: UdpSocket, to: UdpSocket, up: bool, client: std::sync::Arc<std::sync::Mutex<Option<std::net::SocketAddr>>>, mut x: u64| {
        let (tx, rx) = channel::<(std::time::Instant, Vec<u8>)>();
        let c2 = client.clone();
        std::thread::spawn(move || {
            let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(std::time::Instant, Vec<u8>)>> = Default::default();
            loop {
                while let Ok(item) = rx.try_recv() {
                    heap.push(std::cmp::Reverse(item));
                }
                std::thread::sleep(Duration::from_micros(500));
                while heap.peek().is_some_and(|std::cmp::Reverse((t, _))| *t <= std::time::Instant::now()) {
                    let std::cmp::Reverse((_, data)) = heap.pop().unwrap();
                    if up {
                        let _ = to.send(&data);
                    } else if let Some(c) = *c2.lock().unwrap() {
                        let _ = to.send_to(&data, c);
                    }
                }
            }
        });
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            loop {
                let Ok((len, src)) = from.recv_from(&mut buf) else { continue };
                if up {
                    *client.lock().unwrap() = Some(src);
                }
                x ^= x << 13; x ^= x >> 7; x ^= x << 17;
                let r = (x % 1_000_000) as f64 / 1_000_000.0;
                if r < loss { continue }
                x ^= x << 13; x ^= x >> 7; x ^= x << 17;
                let j = (x % 1_000_000) as f64 / 1_000_000.0 * jitter;
                let _ = tx.send((std::time::Instant::now() + Duration::from_secs_f64((delay + j) / 2000.0), buf[..len].to_vec()));
            }
        });
    };
    pipe(front.try_clone().unwrap(), back.try_clone().unwrap(), true, client.clone(), seed | 1);
    pipe(back, front, false, client, (seed << 1) | 1);
    addr
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "measurement, run with --ignored --nocapture"]
async fn probe_latency_and_dropouts_through_the_sfu() {
    let (public, control, udp_port, transport) = (5950u16, 5951u16, 5952u16, 5953u16);
    let env = [
        ("PORT", public.to_string()),
        ("SFU_CONTROL_PORT", control.to_string()),
        ("SFU_CONTROL_HOST", "127.0.0.1".into()),
        ("AUDIO_UDP_PORT", udp_port.to_string()),
        ("AUDIO_TRANSPORT_PORT", transport.to_string()),
        ("ICE_ADVERTISE_IP", "127.0.0.1".into()),
        ("SFU_METRICS_PORT", "0".into()),
        ("DEBUG", "false".into()),
        ("SFU_REQUIRE_CLIENT_TOKEN", "false".into()),
    ];
    let cfg = gryt_sfu::config::Config::from(&env.into_iter().map(|(k, v)| (k.to_string(), v)).collect()).unwrap();
    tokio::spawn(gryt_sfu::http::run(cfg));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (mut server, _) = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{control}/server")).await.unwrap();
    let register = serde_json::json!({ "server_id": "srv", "server_password": "sec", "room_id": "srv_voice" });
    server.send(Message::Text(Envelope::new("server_register", &register).unwrap().encode().unwrap().into())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    let mut calls = Vec::new();
    for (user, hz) in [("a", 440), ("b", 660)] {
        let grant = VoiceGrant {
            room_id: "srv_voice".into(),
            join_token: ClientJoin { room_id: "srv_voice".into(), server_id: "srv".into(), server_password: "sec".into(), user_id: user.into(), ..Default::default() },
            sfu_url: format!("ws://127.0.0.1:{public}"),
            sfu_urls: vec![],
        };
        let (mut udp, link) = sfu::join(&grant).await.unwrap();
        tokio::spawn(link.keep_alive());
        let n = net();
        if n.delay_ms > 0.0 || n.jitter_ms > 0.0 || n.loss > 0.0 {
            let sfu_addr: std::net::SocketAddr = udp.addrs[0].parse().unwrap();
            udp.addrs = vec![relay(sfu_addr, &n, hz).to_string()];
            udp.ws_url = None;
        }
        let (engine, lines) = engine();
        engine.command(&format!("mic probe:{hz}"));
        let period = std::env::var("PERIOD").ok().and_then(|v| v.parse().ok()).unwrap_or(PERIOD_FRAMES);
        engine.command(&udp.start_line(period));
        engine.command("sending 1");
        calls.push((engine, lines));
    }
    tokio::time::sleep(Duration::from_secs(10)).await;
    eprintln!("{}", summary("probe:440"));
    eprintln!("{}", summary("probe:660"));
    let env = tone::probe("probe:440").unwrap_or_default().envelope;
    let line: String = env.chunks(8).skip(200).take(150).map(|c| { let m = c.iter().copied().fold(0f32, f32::max); match m { x if x < 0.005 => '.', x if x < 0.05 => '-', x if x < 0.15 => 'o', _ => '#' } }).collect();
    eprintln!("envelope 440, 20 ms per char: {line}");
    for mic in ["probe:440", "probe:660"] {
        let p = tone::probe(mic).unwrap_or_default();
        let from = p.longest_at.saturating_sub(120);
        let fine: String = p.envelope.iter().skip(from).take(160).map(|m| match *m { x if x < 0.005 => '.', x if x < 0.05 => '-', x if x < 0.15 => 'o', _ => '#' }).collect();
        eprintln!("around {mic}'s longest gap, 2.5 ms per char: {fine}");
    }
    for (engine, lines) in &calls {
        let lines: Vec<String> = lines.try_iter().collect();
        for l in lines.iter().filter(|l| l.starts_with("r ")).rev().take(2) {
            eprintln!("report {l}");
        }
        engine.command("stop");
    }
}
