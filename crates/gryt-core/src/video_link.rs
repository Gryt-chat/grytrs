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

#[derive(Clone)]
pub struct VideoLink {
    pipe: Pipe,
    kept: Arc<Mutex<(Option<Instant>, Option<IpAddr>)>>,
    pacer: Arc<Mutex<Pacer>>,
    paced: mpsc::UnboundedSender<(Instant, Vec<u8>)>,
}

#[derive(Clone)]
enum Pipe {
    Udp { socket: Arc<UdpSocket>, to: SocketAddr, route: Arc<std::net::UdpSocket>, session: Arc<Mutex<Session>> },
    Ws { out: mpsc::Sender<Vec<u8>>, incoming: Arc<tokio::sync::Mutex<mpsc::Receiver<Vec<u8>>>> },
}

impl VideoLink {
    pub async fn connect(offer: &VideoOffer) -> io::Result<VideoLink> {
        let udp = match &offer.udp {
            Some(u) => Some(Self::open(u).await),
            None => None,
        };
        let Some(url) = &offer.ws_url else { return udp.unwrap_or_else(|| Err(io::Error::other("the video offer has no way in"))) };
        if let Some(Ok(link)) = udp {
            let until = Instant::now() + UDP_WAIT;
            while Instant::now() < until {
                if link.heard(Duration::from_millis(250)).await {
                    return Ok(link);
                }
                let _ = link.hello().await;
            }
        }
        Self::websocket(url).await
    }

    pub async fn open(offer: &AudioUdp) -> io::Result<VideoLink> {
        let to = offer.addrs.first().ok_or_else(|| io::Error::other("the video offer has no address"))?;
        let session = Session::new(offer.session, &offer.key).ok_or_else(|| io::Error::other("the video offer's key is unusable"))?;
        let to = tokio::net::lookup_host(to).await?.next().ok_or_else(|| io::Error::other("the video address doesn't resolve"))?;
        let socket = UdpSocket::from_std(bind_with_room(to)?)?;
        let route = Arc::new(std::net::UdpSocket::bind(local_for(to))?);
        let pipe = Pipe::Udp { socket: Arc::new(socket), to, route, session: Arc::new(Mutex::new(session)) };
        let link = VideoLink::new(pipe);
        link.keep_alive().await?;
        Ok(link)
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
        let (out, mut outgoing) = mpsc::channel::<Vec<u8>>(WS_QUEUE);
        let (got, incoming) = mpsc::channel(WS_QUEUE);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    o = outgoing.recv() => {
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
        let link = VideoLink::new(Pipe::Ws { out, incoming: Arc::new(tokio::sync::Mutex::new(incoming)) });
        link.keep_alive().await?;
        Ok(link)
    }

    async fn heard(&self, wait: Duration) -> bool {
        let Pipe::Udp { socket, to, session, .. } = &self.pipe else { return true };
        let mut buf = vec![0u8; 2048];
        let opened = async {
            loop {
                let Ok((n, from)) = socket.recv_from(&mut buf).await else { return false };
                if from == *to && session.lock().expect("video seal").open(&buf[..n], SENDER_BYTES + HEADER).is_some() {
                    return true;
                }
            }
        };
        tokio::time::timeout(wait, opened).await.unwrap_or(false)
    }

    pub fn is_websocket(&self) -> bool {
        matches!(self.pipe, Pipe::Ws { .. })
    }

    pub async fn keep_alive(&self) -> io::Result<()> {
        let here = match &self.pipe {
            Pipe::Udp { route, to, .. } => route.connect(*to).and_then(|()| route.local_addr()).ok().map(|a| a.ip()),
            Pipe::Ws { .. } => None,
        };
        let due = {
            let mut k = self.kept.lock().expect("keep-alive");
            let due = here != k.1 || k.0.is_none_or(|t| t.elapsed() >= KEEP_ALIVE);
            if due {
                *k = (Some(Instant::now()), here);
            }
            due
        };
        if due { self.hello().await } else { Ok(()) }
    }

    pub async fn hello(&self) -> io::Result<()> {
        self.request(&video_wire::keyframe_request(0, 0)).await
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
        let (socket, to, session) = match &self.pipe {
            Pipe::Udp { socket, to, session, .. } => (socket, *to, session),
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
            if from != to {
                continue;
            }
            let opened = session.lock().expect("video seal").open(&buf[..n], SENDER_BYTES + HEADER);
            if let Some(incoming) = opened.and_then(|(clear, secret)| sort(clear, secret)) {
                return Ok(incoming);
            }
        }
    }
}

impl Pipe {
    async fn send(&self, clear: &[u8], secret: &[u8]) -> io::Result<()> {
        match self {
            Pipe::Udp { socket, to, session, .. } => {
                let sealed = session.lock().expect("video seal").seal(clear, secret);
                let sealed = sealed.ok_or_else(|| io::Error::other("the session's counter ran out"))?;
                socket.send_to(&sealed, *to).await.map(|_| ())
            }
            Pipe::Ws { out, .. } => out.send([clear, secret].concat()).await.map_err(|_| io::Error::other("/video-ws closed")),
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
        let link = VideoLink::open(&offer).await.unwrap();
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
