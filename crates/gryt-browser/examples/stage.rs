#![allow(dead_code)]
use std::io::{BufRead, Read};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use base64::Engine as _;
use gryt_core::channel_browser::TRACK;
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::session::{Command, Event, Session};
use gryt_core::shared_input::{self as si, Head};
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{Codec, Header};
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;

fn log(s: String) {
    use std::io::Write;
    eprintln!("stage  {s}");
    let path = std::env::var_os("GRYT_BROWSER_LOG").map_or_else(|| std::env::temp_dir().join("stage.log"), Into::into);
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| writeln!(f, "{s}"));
}

type T = (u32, String, String, Vec<u8>, bool, u32);
static TABS: Mutex<(Vec<T>, u32)> = Mutex::new((Vec::new(), 1));

fn site(which: &str) -> Option<(&'static str, String, Vec<u8>, bool)> {
    let dir = std::env::current_dir().unwrap();
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap_or_default();
    Some(match which {
        w if w.contains("cabin") => ("Cabin trip in March", "https://cabin.example/trips/march".into(), read("cabin.png"), false),
        w if w.contains("owl") => ("Night Owl Radio", "https://nightowl.example/live".into(), read("radio.png"), true),
        w if w.contains("train") => ("Train times", "https://trains.example/north?tonight".into(), read("train.png"), false),
        _ => return None,
    })
}

fn state() -> Vec<u8> {
    let mut t = TABS.lock().unwrap();
    if t.0.is_empty() {
        for (i, w) in ["cabin", "owl", "train"].iter().enumerate() {
            let (a, b, c, d) = site(w).unwrap();
            t.0.push((i as u32 + 1, a.into(), b, c, d, 0));
        }
    }
    let url = t.0.iter().find(|x| x.0 == t.1).map(|x| x.2.clone()).unwrap_or_default();
    let key = |i: &Vec<u8>| if i.is_empty() { 0 } else { gryt_core::browser_icons::key_of(i) };
    let body = json!({ "url": url, "at": t.1, "quality": Q.load(std::sync::atomic::Ordering::Relaxed), "tabs": t.0.iter().map(|x| json!([x.0, x.1, key(&x.3), x.4 as u8, x.5])).collect::<Vec<_>>() }).to_string();
    si::write(Head { kind: si::STATE, track: TRACK, to: 0, seq: 0, x: 0, y: 0 }, body.as_bytes())
}

static Q: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn acts(who: u32, a: si::Action) {
    use si::Action::*;
    let mut t = TABS.lock().unwrap();
    log(format!("act {a:?}"));
    match a {
        NewTab => { let id = t.0.iter().map(|x| x.0).max().unwrap_or(0) + 1; t.0.push((id, String::new(), String::new(), vec![], false, who)); t.1 = id; }
        ShowTab(id) => { t.1 = id; if let Some(x) = t.0.iter_mut().find(|x| x.0 == id) { x.5 = who; } }
        CloseTab(id) => { t.0.retain(|x| x.0 != id); if t.1 == id { t.1 = t.0.last().map_or(0, |x| x.0); } }
        Goto(u) => { let at = t.1; if let (Some((a, b, c, d)), Some(x)) = (site(&u), t.0.iter_mut().find(|x| x.0 == at)) { (x.1, x.2, x.3, x.4) = (a.into(), b, c, d); } }
        Quality(q) => Q.store(q as u8, std::sync::atomic::Ordering::Relaxed),
        _ => {}
    }
}

async fn in_call(grant: gryt_core::protocol::VoiceGrant, say: tokio::sync::mpsc::UnboundedSender<Command>, host: bool, at: (u16, u16), page: Arc<Vec<Vec<u8>>>) -> Result<(), String> {
    let (udp, link) = gryt_core::sfu::join(&grant).await.map_err(|e| e.to_string())?;
    let (told, proven) = tokio::sync::oneshot::channel();
    let mut told = Some(told);
    tokio::spawn(gryt_core::silent_call::hold(udp, move || told.take().into_iter().for_each(|t| t.send(()).unwrap_or(()))));
    let _ = say.send(Command::VoiceJoined(true));
    let _ = tokio::time::timeout(Duration::from_secs(2), proven).await;
    let offer = link.video.as_ref().ok_or("no video")?;
    log(format!("video addresses {:?}", offer.udp.as_ref().map(|u| u.addrs.clone())));
    let video = VideoLink::connect(offer).await.map_err(|e| e.to_string())?;
    log(format!("video connected, websocket {}, {} frames to send", video.is_websocket(), page.len()));
    if host {
        let _ = say.send(Command::ScreenState { shares: vec![(format!("{}{TRACK}", gryt_core::screen_items::BROWSER_STREAM), "Shared browser".into())] });
    }
    let run = async {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        let (mut n, mut to) = (0u32, 0u32);
        let mut inboxes: std::collections::HashMap<u32, si::Inbox> = Default::default();
        loop {
            tokio::select! {
                _ = tick.tick() => {
                    n += 1;
                    if n == 1 || n % 50 == 0 { log(format!("tick {n}")); }
                    if n % 3 == 0 { let _ = video.keep_alive().await; }
                    if host {
                        let head = Header { keyframe: true, track: TRACK, codec: Codec::H264 as u8, frame: n as u16, piece: 0, pieces: 1, layer: 0, timestamp: n * 100_000 };
                        video.send_frame(head, &page[n as usize % page.len()]).await.map_err(|e| e.to_string())?;
                        if n % 5 == 0 { let _ = video.request(&state()).await; }
                        if n % 7 == 0 { let all: Vec<Vec<u8>> = { let t = TABS.lock().unwrap(); t.0.iter().flat_map(|x| gryt_core::browser_icons::pieces(&x.3)).collect() }; if !all.is_empty() { let _ = video.request(&all[(n / 7) as usize % all.len()]).await; } }
                    } else if to != 0 {
                        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_micros() as u32;
                        let _ = video.request(&si::write(Head { kind: si::MOVE, track: TRACK, to, seq: now, x: at.0 + (n % 2) as u16 * 40, y: at.1 }, &gryt_core::cursor_look::CursorLook::default().to_bytes())).await;
                    }
                }
                got = video.recv() => if let Incoming::Input { sender, bytes } = got.map_err(|e| e.to_string())? {
                    if si::parse(&bytes).is_some_and(|(h, _)| h.kind == si::STATE) { to = sender; }
                    if let Some((h, body)) = si::parse(&bytes).filter(|(h, _)| host && h.kind == si::EVENT) {
                        let inbox = inboxes.entry(sender).or_insert_with(si::Inbox::default);
                        for (_, a) in inbox.take(&h, body) { acts(sender, a); }
                        let ack = si::write(Head { kind: si::ACK, track: TRACK, to: sender, seq: inbox.done(), x: 0, y: 0 }, &[]);
                        let _ = video.request(&ack).await;
                        let _ = video.request(&state()).await;
                    }
                }
            }
        }
    };
    tokio::select! { r = run => r, () = link.keep_alive_with_video(|_| {}, |_| {}) => Err("left".into()) }
}

fn person(name: &'static str, identity: Identity, server: String, invite: Option<String>, host: bool, at: (u16, u16), page: Arc<Vec<Vec<u8>>>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (tx, mut rx) = unbounded_channel();
    rt.block_on(async {
        let mut s = Session::new(identity, name, &server).with_pins(Default::default());
        if let Some(i) = invite { s = s.with_invite(i); }
        let joined = Arc::new(Mutex::new(false));
        let r = gryt_core::transport::run(&server, false, &mut s, &mut rx, |s, e| {
            if !host && s.server_user_id().is_some() && !std::mem::replace(&mut *joined.lock().unwrap(), true) {
                let _ = tx.send(Command::JoinVoice("voice".into()));
            }
            match e {
                Event::BrowserRoom(Some(r)) if !std::mem::replace(&mut *joined.lock().unwrap(), true) => { let _ = tx.send(Command::JoinVoice(r.channel)); }
                Event::BrowserRoom(None) if *joined.lock().unwrap() => std::process::exit(0),
                Event::VoiceGranted(mut g) => {
                    g.sfu_urls = vec!["ws://127.0.0.1:5805".into()];
                    let (tx, page) = (tx.clone(), page.clone());
                    tokio::spawn(async move { let r = in_call(g, tx, host, at, page).await; log(format!("{name}: {r:?}")); });
                }
                Event::TokenError { .. } | Event::Closed => log(format!("{name}: {e:?}")),
                _ => {}
            }
            true
        }).await;
        log(format!("{name} ended {r:?}"));
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[0].contains("silent") {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let w: Vec<&str> = line.split_whitespace().collect();
            if let ["start", session, key, _, addrs @ ..] = &w[..] {
                let udp = gryt_core::sfu::AudioUdp { addrs: addrs.iter().map(|a| a.to_string()).collect(), session: session.parse().unwrap(), key: key.to_string(), ws: false, ws_url: None };
                std::thread::spawn(move || { let _ = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(gryt_core::silent_call::hold(udp, || {})); });
            }
        }
        return;
    }
    if args.len() < 3 {
        let mut line = String::new();
        std::io::stdin().lock().read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        std::thread::spawn(|| { while std::io::stdin().read(&mut [0; 64]).is_ok_and(|n| n > 0) {} std::process::exit(0) });
        let raw = std::fs::read(std::path::Path::new(v["data"].as_str().unwrap()).join("page.h264")).unwrap();
        let mut frames: Vec<Vec<u8>> = vec![];
        let sps: Vec<usize> = (0..raw.len() - 5).filter(|i| raw[*i..*i + 4] == [0, 0, 0, 1] && raw[*i + 4] & 31 == 7).collect();
        for (i, at) in sps.iter().enumerate() { frames.push(raw[*at..sps.get(i + 1).copied().unwrap_or(raw.len())].to_vec()); }
        log(format!("host with {} frames", frames.len()));
        let secret = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(v["secret"].as_str().unwrap()).unwrap();
        person("Shared browser", Identity::from_secret(&secret, SELF_ISSUER).unwrap(), v["server"].as_str().unwrap().into(), None, true, (0, 0), Arc::new(frames));
        return;
    }
    let (server, invite) = (args[1].clone(), args[2].clone());
    let all = [("Leo", (30_000, 24_000)), ("Kim", (47_000, 41_000)), ("Tor", (12_000, 50_000))];
    let t: Vec<_> = all.into_iter().map(|(n, at)| { let (s, i) = (server.clone(), invite.clone()); std::thread::spawn(move || person(n, Identity::generate(), s, Some(i).filter(|i| i != "-"), false, at, Arc::default())) }).collect();
    for t in t { let _ = t.join(); }
}
