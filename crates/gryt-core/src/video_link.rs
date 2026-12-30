use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::mpsc;

use crate::sfu::{AudioUdp, VideoOffer};
use crate::video_seal::Session;
use crate::video_wire::{self, Codec, Header, HEADER, SENDER_BYTES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Piece { sender: u32, bytes: Vec<u8> },
    KeyframeAsked { track: u8 },
    Demanded { track: u8, watchers: u8, demand: video_wire::Demand },
    Codecs { track: u8, decodes: u8 },
    Input { sender: u32, bytes: Vec<u8> },
}

const KEEP_ALIVE: Duration = Duration::from_secs(2);
const UDP_WAIT: Duration = Duration::from_secs(3);
const SILENT: Duration = Duration::from_millis(3000);
const SEARCH: Duration = Duration::from_secs(10);
const ASK_AGAIN: Duration = Duration::from_millis(250);
const WS_QUEUE: usize = 1024;
pub const MAX_SPREAD: Duration = Duration::from_millis(50);
// Well under the viewer's RESEND_AFTER: a small frame spread over a whole 30 fps interval reads as loss.
const MAX_PIECE_GAP: Duration = Duration::from_millis(4);

#[derive(Default)]
struct Pacer {
    last: HashMap<u8, Instant>,
    due: Option<Instant>,
}

impl Pacer {
    fn plan(&mut self, track: u8, n: usize, now: Instant) -> Vec<Instant> {
        let spread = self.last.insert(track, now).map_or(MAX_SPREAD, |l| now.duration_since(l).min(MAX_SPREAD)).min(MAX_PIECE_GAP * n as u32);
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let at = (now + spread.mul_f64(i as f64 / n as f64)).max(self.due.unwrap_or(now));
            self.due = Some(at);
            out.push(at);
        }
        out
    }
}

// Which of the server's addresses is in use, and when it was last heard.
#[derive(Debug)]
struct At {
    to: SocketAddr,
    all: Vec<SocketAddr>,
    heard: Instant,
    // For the connection command: when they were all asked, and how long each took.
    asked: Instant,
    took: Vec<(SocketAddr, Duration)>,
}

impl At {
    // The server answers every keep-alive, so silence past one means this way is gone and they're all asked again.
    fn asks(&self, now: Instant) -> Vec<SocketAddr> {
        if now.duration_since(self.heard) > SILENT { self.all.clone() } else { vec![self.to] }
    }

    // Quickly at first, then as rarely as always: everyone in a call searches at once when a server goes down.
    fn every(&self, now: Instant) -> Duration {
        if (SILENT..SEARCH).contains(&now.duration_since(self.heard)) { ASK_AGAIN } else { KEEP_ALIVE }
    }

    // Another address only takes over from one that has gone quiet, so two good ones don't swap places.
    fn heard_from(&mut self, from: SocketAddr, now: Instant) {
        if from != self.to && now.duration_since(self.heard) > SILENT {
            eprintln!("video    {} went quiet, moved to {from}", self.to);
            self.to = from;
        }
        if from == self.to {
            self.heard = now;
        }
        if !self.took.iter().any(|(a, _)| *a == from) {
            self.took.push((from, now.duration_since(self.asked)));
        }
    }
}

// The addresses in an offer, before one of them is picked. Someone at home with the server may only reach its second.
struct Way {
    socket: UdpSocket,
    addrs: Vec<SocketAddr>,
    session: Session,
}

impl Way {
    async fn find(offer: &AudioUdp) -> io::Result<Way> {
        let session = Session::new(offer.session, &offer.key).ok_or_else(|| io::Error::other("the video offer's key is unusable"))?;
        let addrs = resolve(&offer.addrs).await.ok_or_else(|| io::Error::other("the video offer has no address that resolves"))?;
        Ok(Way { socket: UdpSocket::from_std(bind_with_room(farthest(&addrs))?)?, addrs, session })
    }

    // Asks them all at once and takes the first that answers with the right key.
    async fn answered(&mut self, wait: Duration) -> Option<SocketAddr> {
        let hello = video_wire::keyframe_request(0, 0);
        let until = Instant::now() + wait;
        let mut buf = vec![0u8; 2048];
        while Instant::now() < until {
            for a in &self.addrs {
                let sealed = self.session.seal(&hello[..HEADER], &hello[HEADER..])?;
                let _ = self.socket.send_to(&sealed, *a).await;
            }
            let round = tokio::time::sleep(Duration::from_millis(250));
            tokio::pin!(round);
            loop {
                tokio::select! {
                    () = &mut round => break,
                    got = self.socket.recv_from(&mut buf) => if let Ok((n, from)) = got
                        && self.addrs.contains(&from)
                        && self.session.open(&buf[..n], SENDER_BYTES + HEADER).is_some()
                    {
                        return Some(from);
                    }
                }
            }
        }
        None
    }

    async fn open(self, to: SocketAddr) -> io::Result<VideoLink> {
        let route = Arc::new(std::net::UdpSocket::bind(local_for(to))?);
        let link = VideoLink::new(Pipe::Udp { socket: Arc::new(self.socket), at: Arc::new(Mutex::new(At { to, all: self.addrs, heard: Instant::now(), asked: Instant::now(), took: Vec::new() })), route, session: Arc::new(Mutex::new(self.session)) });
        link.keep_alive().await?;
        Ok(link)
    }
}

#[derive(Clone)]
pub struct VideoLink {
    pipe: Pipe,
    kept: Arc<Mutex<(Option<Instant>, Option<IpAddr>)>>,
    pacer: Arc<Mutex<Pacer>>,
    paced: mpsc::UnboundedSender<(Instant, Vec<u8>)>,
}

#[derive(Clone)]
enum Pipe {
    Udp { socket: Arc<UdpSocket>, at: Arc<Mutex<At>>, route: Arc<std::net::UdpSocket>, session: Arc<Mutex<Session>> },
    Ws { first: mpsc::Sender<Vec<u8>>, pictures: mpsc::Sender<Vec<u8>>, incoming: Arc<tokio::sync::Mutex<mpsc::Receiver<Vec<u8>>>> },
}

impl VideoLink {
    pub async fn connect(offer: &VideoOffer) -> io::Result<VideoLink> {
        let mut way = match &offer.udp {
            Some(u) => Some(Way::find(u).await),
            None => None,
        };
        let answered = match &mut way {
            Some(Ok(w)) => w.answered(UDP_WAIT).await,
            _ => None,
        };
        match (way, answered, &offer.ws_url) {
            (Some(Ok(w)), Some(to), _) => w.open(to).await,
            (_, None, Some(url)) => Self::websocket(url).await,
            (Some(w), _, _) => {
                let w = w?;
                let first = w.addrs[0];
                w.open(first).await
            }
            _ => Err(io::Error::other("the video offer has no way in")),
        }
    }

    fn new(pipe: Pipe) -> VideoLink {
        let (paced, mut queue) = mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
        let p = pipe.clone();
        tokio::spawn(async move {
            while let Some((due, piece)) = queue.recv().await {
                if due > Instant::now() {
                    tokio::time::sleep_until(due.into()).await;
                }
                let _ = p.send(&piece[..HEADER], &piece[HEADER..]).await;
            }
        });
        VideoLink { pipe, kept: Arc::default(), pacer: Arc::default(), paced }
    }

    async fn websocket(url: &str) -> io::Result<VideoLink> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let (stream, _) = crate::tls::ws_connect(url, true).await.map_err(|e| io::Error::other(format!("/video-ws: {e}")))?;
        let (mut sink, mut read) = stream.split();
        let (first, mut ahead) = mpsc::channel::<Vec<u8>>(WS_QUEUE);
        let (pictures, mut behind) = mpsc::channel::<Vec<u8>>(WS_QUEUE);
        let (got, incoming) = mpsc::channel(WS_QUEUE);
        tokio::spawn(async move {
            loop {
                let next = async {
                    tokio::select! {
                        biased;
                        b = ahead.recv() => b,
                        b = behind.recv() => b,
                    }
                };
                tokio::select! {
                    o = next => {
                        let Some(b) = o else { break };
                        if sink.send(Message::Binary(b.into())).await.is_err() {
                            break;
                        }
                    }
                    m = read.next() => match m {
                        Some(Ok(Message::Binary(b))) => { let _ = got.try_send(b.to_vec()); }
                        Some(Ok(_)) => {}
                        _ => break,
                    },
                }
            }
            let _ = sink.close().await;
        });
        let link = VideoLink::new(Pipe::Ws { first, pictures, incoming: Arc::new(tokio::sync::Mutex::new(incoming)) });
        link.keep_alive().await?;
        Ok(link)
    }

    pub fn is_websocket(&self) -> bool {
        matches!(self.pipe, Pipe::Ws { .. })
    }

    pub async fn keep_alive(&self) -> io::Result<()> {
        let here = match &self.pipe {
            Pipe::Udp { route, at, .. } => {
                let to = at.lock().expect("video address").to;
                route.connect(to).and_then(|()| route.local_addr()).ok().map(|a| a.ip())
            }
            Pipe::Ws { .. } => None,
        };
        let every = match &self.pipe {
            Pipe::Udp { at, .. } => at.lock().expect("video address").every(Instant::now()),
            _ => KEEP_ALIVE,
        };
        let due = {
            let mut k = self.kept.lock().expect("keep-alive");
            let due = here != k.1 || k.0.is_none_or(|t| t.elapsed() >= every);
            if due {
                *k = (Some(Instant::now()), here);
            }
            due
        };
        if due { self.hello().await } else { Ok(()) }
    }

    // Asks every address, in use or not. `ways` has the answers a moment later.
    pub async fn ask_all(&self) -> io::Result<()> {
        let Pipe::Udp { at, .. } = &self.pipe else { return Ok(()) };
        let all = {
            let mut at = at.lock().expect("video address");
            at.asked = Instant::now();
            at.took.clear();
            at.all.clone()
        };
        self.hello_to(all).await
    }

    // Every address offered, how long it took to answer, and whether it's the one in use. None on the WebSocket.
    pub fn ways(&self) -> Option<Vec<(SocketAddr, Option<Duration>, bool)>> {
        let Pipe::Udp { at, .. } = &self.pipe else { return None };
        let at = at.lock().expect("video address");
        Some(at.all.iter().map(|a| (*a, at.took.iter().find(|(t, _)| t == a).map(|(_, d)| *d), *a == at.to)).collect())
    }

    pub async fn hello(&self) -> io::Result<()> {
        let Pipe::Udp { at, .. } = &self.pipe else { return self.request(&video_wire::keyframe_request(0, 0)).await };
        let asks = at.lock().expect("video address").asks(Instant::now());
        self.hello_to(asks).await
    }

    async fn hello_to(&self, asks: Vec<SocketAddr>) -> io::Result<()> {
        let hello = video_wire::keyframe_request(0, 0);
        let Pipe::Udp { socket, session, .. } = &self.pipe else { return Ok(()) };
        for to in asks {
            let sealed = session.lock().expect("video seal").seal(&hello[..HEADER], &hello[HEADER..]);
            let _ = socket.send_to(&sealed.ok_or_else(|| io::Error::other("the session's counter ran out"))?, to).await;
        }
        Ok(())
    }

    pub async fn send_frame(&self, head: Header, data: &[u8]) -> io::Result<usize> {
        let pieces = video_wire::split(head, data).ok_or_else(|| io::Error::other("a frame past 1024 pieces"))?;
        let n = pieces.len();
        if head.codec == Codec::Opus as u8 {
            for p in &pieces {
                self.pipe.send(&p[..HEADER], &p[HEADER..]).await?;
            }
            return Ok(n);
        }
        let due = self.pacer.lock().expect("pacer").plan(head.track, n, Instant::now());
        for (p, at) in pieces.into_iter().zip(due) {
            self.paced.send((at, p)).map_err(|_| io::Error::other("the video pacer stopped"))?;
        }
        Ok(n)
    }

    pub async fn request(&self, req: &[u8]) -> io::Result<()> {
        self.pipe.send(&req[..HEADER], &req[HEADER..]).await
    }

    pub async fn recv(&self) -> io::Result<Incoming> {
        let (socket, at, session) = match &self.pipe {
            Pipe::Udp { socket, at, session, .. } => (socket, at, session),
            Pipe::Ws { incoming, .. } => {
                let mut incoming = incoming.lock().await;
                loop {
                    let b = incoming.recv().await.ok_or_else(|| io::Error::other("/video-ws closed"))?;
                    if let Some(got) = sort(b, Vec::new()) {
                        return Ok(got);
                    }
                }
            }
        };
        let mut buf = vec![0u8; 2048];
        loop {
            let (n, from) = match socket.recv_from(&mut buf).await {
                // Windows reports an ICMP "port unreachable" for an earlier send here; the socket still works.
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => continue,
                got => got?,
            };
            if !at.lock().expect("video address").all.contains(&from) {
                continue;
            }
            let opened = session.lock().expect("video seal").open(&buf[..n], SENDER_BYTES + HEADER);
            if opened.is_some() {
                at.lock().expect("video address").heard_from(from, Instant::now());
            }
            if let Some(incoming) = opened.and_then(|(clear, secret)| sort(clear, secret)) {
                return Ok(incoming);
            }
        }
    }
}

impl Pipe {
    async fn send(&self, clear: &[u8], secret: &[u8]) -> io::Result<()> {
        match self {
            Pipe::Udp { socket, at, session, .. } => {
                let to = at.lock().expect("video address").to;
                let sealed = session.lock().expect("video seal").seal(clear, secret);
                let sealed = sealed.ok_or_else(|| io::Error::other("the session's counter ran out"))?;
                socket.send_to(&sealed, to).await.map(|_| ())
            }
            // One connection carries everything, so sound and requests go ahead of pictures that wait for room.
            Pipe::Ws { first, pictures, .. } => if video_wire::is_picture(clear) { pictures } else { first }.send([clear, secret].concat()).await.map_err(|_| io::Error::other("/video-ws closed")),
        }
    }
}

fn sort(clear: Vec<u8>, secret: Vec<u8>) -> Option<Incoming> {
    let mut forwarded = clear;
    forwarded.extend_from_slice(&secret);
    if let Some(track) = video_wire::asked_for_keyframe(&forwarded) {
        return Some(Incoming::KeyframeAsked { track });
    }
    if let Some((track, watchers, demand)) = video_wire::demanded(&forwarded) {
        return Some(Incoming::Demanded { track, watchers, demand });
    }
    if let Some((track, decodes)) = video_wire::codecs(&forwarded) {
        return Some(Incoming::Codecs { track, decodes });
    }
    let sender = u32::from_be_bytes(forwarded.get(..SENDER_BYTES)?.try_into().ok()?);
    let bytes = forwarded.split_off(SENDER_BYTES);
    if sender != 0 && crate::shared_input::parse(&bytes).is_some() {
        return Some(Incoming::Input { sender, bytes });
    }
    (sender != 0 && Header::parse(&bytes).is_some()).then_some(Incoming::Piece { sender, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_wire::Codec;

    fn piece() -> Vec<u8> {
        let head = Header { keyframe: true, track: 1, codec: Codec::H264 as u8, frame: 3, piece: 0, pieces: 1, layer: 0, timestamp: 0 };
        video_wire::split(head, &[7; 20]).unwrap().remove(0)
    }

    #[test]
    fn a_forwarded_piece_is_sorted_with_its_sender() {
        let p = piece();
        let got = sort([&5u32.to_be_bytes()[..], &p[..HEADER]].concat(), p[HEADER..].to_vec());
        assert_eq!(got, Some(Incoming::Piece { sender: 5, bytes: p }));
    }

    #[test]
    fn the_sfus_keyframe_request_is_sorted_as_one() {
        let got = sort([&[0u8; 4][..], &video_wire::keyframe_request(5, 2)].concat(), Vec::new());
        assert_eq!(got, Some(Incoming::KeyframeAsked { track: 2 }));
    }

    #[tokio::test]
    async fn a_hello_on_open_then_none_until_the_interval() {
        let sfu = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sfu.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        let offer = AudioUdp { addrs: vec![sfu.local_addr().unwrap().to_string()], session: 9, key: "A".repeat(43) + "=", ws: false, ws_url: None };
        let way = Way::find(&offer).await.unwrap();
        let to = way.addrs[0];
        let link = way.open(to).await.unwrap();
        link.keep_alive().await.unwrap();
        let mut buf = [0u8; 2048];
        assert!(sfu.recv(&mut buf).is_ok());
        assert!(sfu.recv(&mut buf).is_err(), "a second hello inside the interval");
        link.kept.lock().unwrap().0 = Some(Instant::now() - KEEP_ALIVE);
        link.keep_alive().await.unwrap();
        assert!(sfu.recv(&mut buf).is_ok());
    }

    #[tokio::test]
    async fn udp_that_never_answers_falls_back_to_the_websocket() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let blackhole = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_url = format!("ws://{}/video-ws?ticket=t", tcp.local_addr().unwrap());
        let p = piece();
        let sfu = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
            let Some(Ok(Message::Binary(hello))) = ws.next().await else { panic!("no hello") };
            ws.send(Message::Binary([&5u32.to_be_bytes()[..], &p].concat().into())).await.unwrap();
            hello.to_vec()
        });
        let udp = AudioUdp { addrs: vec![blackhole.local_addr().unwrap().to_string()], session: 9, key: "A".repeat(43) + "=", ws: false, ws_url: None };
        let link = VideoLink::connect(&VideoOffer { udp: Some(udp), ws_url: Some(ws_url) }).await.unwrap();
        assert!(link.is_websocket());
        assert_eq!(link.recv().await.unwrap(), Incoming::Piece { sender: 5, bytes: piece() });
        assert_eq!(sfu.await.unwrap(), video_wire::keyframe_request(0, 0));
    }

    #[tokio::test]
    async fn udp_the_sfu_answers_stays_udp() {
        let sfu = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = sfu.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            let (_, from) = sfu.recv_from(&mut buf).unwrap();
            sfu.send_to(&crate::video_seal::seal_from_sfu(&("A".repeat(43) + "="), 9, 1, &[0; SENDER_BYTES + HEADER]), from).unwrap();
        });
        let udp = AudioUdp { addrs: vec![addr.to_string()], session: 9, key: "A".repeat(43) + "=", ws: false, ws_url: None };
        let link = VideoLink::connect(&VideoOffer { udp: Some(udp), ws_url: Some("ws://127.0.0.1:9/video-ws".into()) }).await.unwrap();
        assert!(!link.is_websocket());
    }

    #[tokio::test]
    async fn a_second_address_is_used_when_the_first_never_answers() {
        let blackhole = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let sfu = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addrs = vec![blackhole.local_addr().unwrap().to_string(), sfu.local_addr().unwrap().to_string()];
        let there = sfu.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            let (_, from) = sfu.recv_from(&mut buf).unwrap();
            sfu.send_to(&crate::video_seal::seal_from_sfu(&("A".repeat(43) + "="), 9, 1, &[0; SENDER_BYTES + HEADER]), from).unwrap();
        });
        let udp = AudioUdp { addrs, session: 9, key: "A".repeat(43) + "=", ws: false, ws_url: None };
        let link = VideoLink::connect(&VideoOffer { udp: Some(udp), ws_url: Some("ws://127.0.0.1:9/video-ws".into()) }).await.unwrap();
        let Pipe::Udp { at, .. } = &link.pipe else { panic!("not direct") };
        assert_eq!(at.lock().unwrap().to, there);
    }

    #[tokio::test]
    async fn a_way_that_goes_quiet_is_left_for_one_that_answers() {
        let (dead, sfu) = (std::net::UdpSocket::bind("127.0.0.1:0").unwrap(), std::net::UdpSocket::bind("127.0.0.1:0").unwrap());
        let (first, second) = (dead.local_addr().unwrap(), sfu.local_addr().unwrap());
        let udp = AudioUdp { addrs: vec![first.to_string(), second.to_string()], session: 9, key: "A".repeat(43) + "=", ws: false, ws_url: None };
        let link = Way::find(&udp).await.unwrap().open(first).await.unwrap();
        let Pipe::Udp { at, .. } = &link.pipe else { panic!("not direct") };
        sfu.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        assert!(sfu.recv(&mut [0u8; 2048]).is_err(), "asked while the first still counts as there");
        at.lock().unwrap().heard = Instant::now() - SILENT * 2;
        link.kept.lock().unwrap().0 = Some(Instant::now() - ASK_AGAIN);
        link.keep_alive().await.unwrap();
        let mut buf = [0u8; 2048];
        let (_, from) = sfu.recv_from(&mut buf).unwrap();
        sfu.send_to(&crate::video_seal::seal_from_sfu(&("A".repeat(43) + "="), 9, 1, &[0; SENDER_BYTES + HEADER]), from).unwrap();
        let _ = tokio::time::timeout(Duration::from_millis(200), link.recv()).await;
        assert_eq!(at.lock().unwrap().to, second);
        let now = Instant::now();
        let after = |s: u64| at.lock().unwrap().every(now + Duration::from_secs(s));
        assert_eq!((after(1), after(5), after(60)), (KEEP_ALIVE, ASK_AGAIN, KEEP_ALIVE));
        at.lock().unwrap().heard_from(first, Instant::now());
        assert_eq!(at.lock().unwrap().to, second, "a good way isn't left for another");
        link.ask_all().await.unwrap();
        at.lock().unwrap().heard_from(first, Instant::now());
        let ways: Vec<_> = link.ways().unwrap().into_iter().map(|(a, took, used)| (a, took.is_some(), used)).collect();
        assert_eq!(ways, [(first, true, false), (second, false, true)]);
    }

    #[tokio::test]
    async fn the_websocket_is_paced_too() {
        use futures_util::StreamExt;
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_url = format!("ws://{}/video-ws?ticket=t", tcp.local_addr().unwrap());
        let sfu = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
            ws.next().await;
            let mut at = Vec::new();
            while at.len() < 10 {
                ws.next().await;
                at.push(Instant::now());
            }
            at[9].duration_since(at[0])
        });
        let link = VideoLink::connect(&VideoOffer { udp: None, ws_url: Some(ws_url) }).await.unwrap();
        let head = Header { keyframe: true, track: 1, codec: Codec::H264 as u8, frame: 0, piece: 0, pieces: 1, layer: 0, timestamp: 0 };
        let data = vec![7; video_wire::MAX_PIECE * 10];
        assert_eq!(link.send_frame(head, &data).await.unwrap(), 10);
        let took = sfu.await.unwrap();
        assert!(took >= Duration::from_millis(35), "ten pieces went in {took:?}, not 4 ms apart");
    }

    #[tokio::test]
    async fn sound_goes_ahead_of_pictures_waiting_on_a_slow_websocket() {
        use futures_util::StreamExt;
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_url = format!("ws://{}/video-ws?ticket=t", tcp.local_addr().unwrap());
        let (read, may_read) = tokio::sync::oneshot::channel::<()>();
        let sfu = tokio::spawn(async move {
            let mut ws = tokio_tungstenite::accept_async(tcp.accept().await.unwrap().0).await.unwrap();
            may_read.await.unwrap();
            let mut ahead = 0;
            while let Some(Ok(m)) = ws.next().await {
                match m.into_data() {
                    b if b[2] & video_wire::AUDIO_TRACK != 0 => return ahead,
                    b => ahead += usize::from(b[0] == piece()[0]),
                }
            }
            ahead
        });
        let link = VideoLink::connect(&VideoOffer { udp: None, ws_url: Some(ws_url) }).await.unwrap();
        let head = Header { keyframe: true, track: 1, codec: Codec::H264 as u8, frame: 0, piece: 0, pieces: 1, layer: 0, timestamp: 0 };
        let Pipe::Ws { pictures, .. } = &link.pipe else { panic!("not a websocket") };
        let (big, mut queued) = (video_wire::split(head, &[7; video_wire::MAX_PIECE]).unwrap().remove(0), 0);
        for _ in 0..20 {
            while pictures.try_send(big.clone()).is_ok() {
                queued += 1;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        link.send_frame(Header { track: 1 | video_wire::AUDIO_TRACK, codec: Codec::Opus as u8, ..head }, &[1; 80]).await.unwrap();
        let _ = read.send(());
        let ahead = sfu.await.unwrap();
        assert!(ahead + WS_QUEUE / 2 < queued, "{ahead} of {queued} pieces of pictures went ahead of the sound");
    }

    #[test]
    fn pieces_spread_over_the_frame_interval() {
        let t0 = Instant::now();
        let ms = |due: Vec<Instant>| due.iter().map(|d| d.duration_since(t0).as_secs_f64() * 1000.0).collect::<Vec<_>>();
        let mut p = Pacer::default();
        assert_eq!(ms(p.plan(1, 2, t0)), [0.0, 4.0], "a small frame goes 4 ms apart, not over the 50 ms");
        assert_eq!(ms(p.plan(1, 20, t0 + Duration::from_millis(40))), (0..20).map(|i| 40.0 + i as f64 * 2.0).collect::<Vec<_>>(), "a big one over the 40 ms since the last");
        assert_eq!(ms(p.plan(2, 2, t0 + Duration::from_millis(50))), [78.0, 78.0], "another track waits behind what's queued");
        assert_eq!(ms(p.plan(1, 1, t0 + Duration::from_millis(500))), [500.0], "a lone piece waited");
    }

    #[test]
    fn the_sfus_codecs_are_sorted_as_codecs() {
        let got = sort([&[0u8; 4][..], &video_wire::codecs_request(0, 1, video_wire::DECODES_HEVC)].concat(), Vec::new());
        assert_eq!(got, Some(Incoming::Codecs { track: 1, decodes: video_wire::DECODES_HEVC }));
    }

    #[test]
    fn noise_and_a_piece_from_sender_zero_are_dropped() {
        assert_eq!(sort(vec![0; SENDER_BYTES + HEADER], vec![1, 2]), None);
        let p = piece();
        assert_eq!(sort([&[0u8; 4][..], &p[..HEADER]].concat(), p[HEADER..].to_vec()), None);
    }
}

const SOCKET_BUFFER: usize = 8 << 20;

// Every address in an offer that one socket can reach.
pub(crate) async fn resolve(offered: &[String]) -> Option<Vec<SocketAddr>> {
    let mut addrs: Vec<SocketAddr> = Vec::new();
    for a in offered {
        addrs.extend(tokio::net::lookup_host(a).await.into_iter().flatten().next());
    }
    let first = *addrs.first()?;
    addrs.retain(|a| a.is_ipv4() == first.is_ipv4());
    Some(addrs)
}

// The one to pick a local address for: bound to loopback, a socket reaches nothing else.
pub(crate) fn farthest(addrs: &[SocketAddr]) -> SocketAddr {
    *addrs.iter().find(|a| !a.ip().is_loopback()).unwrap_or(&addrs[0])
}

pub(crate) fn local_for(to: SocketAddr) -> SocketAddr {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let ip: IpAddr = match (to.is_ipv6(), to.ip().is_loopback()) {
        (false, false) => Ipv4Addr::UNSPECIFIED.into(),
        (false, true) => Ipv4Addr::LOCALHOST.into(),
        (true, false) => Ipv6Addr::UNSPECIFIED.into(),
        (true, true) => Ipv6Addr::LOCALHOST.into(),
    };
    SocketAddr::new(ip, 0)
}

fn bind_with_room(to: SocketAddr) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::for_address(to), Type::DGRAM, Some(Protocol::UDP))?;
    let _ = socket.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = socket.set_send_buffer_size(SOCKET_BUFFER);
    socket.set_nonblocking(true)?;
    socket.bind(&local_for(to).into())?;
    Ok(socket.into())
}
