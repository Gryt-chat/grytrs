//! One end of the video hub's plain UDP session: frames and requests out, sealed; pieces and the
//! SFU's keyframe requests in, opened. Or the same unsealed over `/video-ws` when UDP is blocked.
//! Reassembly is `video_assembly.rs`'s job, not this one's.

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
    /// A piece from another member, header and payload, sender id taken off.
    Piece { sender: u32, bytes: Vec<u8> },
    /// A viewer wants a keyframe of this track of ours.
    KeyframeAsked { track: u8 },
    /// What our viewers draw of this track and how it reaches them, summed by the SFU.
    Demanded { track: u8, watchers: u8, demand: video_wire::Demand },
}

/// The SFU learns our address only from a sealed packet, so a viewer on a new network must send one.
const KEEP_ALIVE: Duration = Duration::from_secs(2);
/// How long UDP gets to reach the hub before the WebSocket, as the web client gives WebTransport.
const UDP_WAIT: Duration = Duration::from_secs(3);
/// A few keyframes' worth of pieces each way on the WebSocket.
const WS_QUEUE: usize = 1024;
/// A frame's pieces go out spread over the time since that track's last frame, at most this long.
pub const MAX_SPREAD: Duration = Duration::from_millis(50);

/// Sent in one burst, a keyframe overflows a buffer on the way even on a clean LAN.
#[derive(Default)]
struct Pacer {
    last: HashMap<u8, Instant>,
    due: Option<Instant>,
}

impl Pacer {
    /// When each of a frame's `n` pieces is due: evenly over the gap since this track's last frame, behind anything still queued.
    fn plan(&mut self, track: u8, n: usize, now: Instant) -> Vec<Instant> {
        let spread = self.last.insert(track, now).map_or(MAX_SPREAD, |l| now.duration_since(l).min(MAX_SPREAD));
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
    /// UDP when something comes back on it within `UDP_WAIT`, else `/video-ws` when the SFU has one.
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

    /// Binds a socket for the offer's first address and says hello, which is what joins the hub.
    /// Not connected, so the OS picks the source address per packet and a new network just works.
    pub async fn open(offer: &AudioUdp) -> io::Result<VideoLink> {
        let to = offer.addrs.first().ok_or_else(|| io::Error::other("the video offer has no address"))?;
        let session = Session::new(offer.session, &offer.key).ok_or_else(|| io::Error::other("the video offer's key is unusable"))?;
        let to = tokio::net::lookup_host(to).await?.next().ok_or_else(|| io::Error::other("the video address doesn't resolve"))?;
        let socket = UdpSocket::from_std(bind_with_room(to.is_ipv6())?)?;
        let route = Arc::new(std::net::UdpSocket::bind(if to.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" })?);
        let pipe = Pipe::Udp { socket: Arc::new(socket), to, route, session: Arc::new(Mutex::new(session)) };
        let link = VideoLink::new(pipe);
        link.keep_alive().await?;
        Ok(link)
    }

    /// A task sends the paced pieces; it ends when the last clone of the link goes.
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

    /// The hub over binary WebSocket messages: the same bytes as a sealed datagram's, unsealed.
    async fn websocket(url: &str) -> io::Result<VideoLink> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let (stream, _) = tokio_tungstenite::connect_async(url).await.map_err(|e| io::Error::other(format!("/video-ws: {e}")))?;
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

    /// Whether a datagram from the SFU opens within `wait`. The hub listing us only proves it heard us;
    /// the SFU answers a hello, so this holds even alone in the room. What it reads is dropped.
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

    /// Call every quarter second or so: a hello every two, and one at once when the route's local address changes.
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

    /// A keyframe request for nobody: the SFU joins us on it and passes it nowhere. Also keeps a NAT open.
    pub async fn hello(&self) -> io::Result<()> {
        self.request(&video_wire::keyframe_request(0, 0)).await
    }

    /// Cuts one encoded frame into pieces and queues them, paced; sound goes at once. Returns how many.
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

    /// A keyframe, resend or layers request. Anything after the 16-byte header goes sealed.
    pub async fn request(&self, req: &[u8]) -> io::Result<()> {
        self.pipe.send(&req[..HEADER], &req[HEADER..]).await
    }

    /// The next datagram that opens and means something. Forgeries, replays and noise are skipped.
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
            let (n, from) = socket.recv_from(&mut buf).await?;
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
    /// Sealed as it goes on UDP, so the counters reach the SFU in order whatever was queued.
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
    let sender = u32::from_be_bytes(forwarded.get(..SENDER_BYTES)?.try_into().ok()?);
    let bytes = forwarded.split_off(SENDER_BYTES);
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

    /// One-way UDP: the hello lands, nothing comes back, so the WebSocket.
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
        assert!(took >= Duration::from_millis(35), "ten pieces went in {took:?}, not over a first frame's 50 ms");
    }

    /// The same steps as `check-video-wire.ts` takes videoPacer.ts through, in ms.
    #[test]
    fn pieces_spread_over_the_frame_interval() {
        let t0 = Instant::now();
        let ms = |due: Vec<Instant>| due.iter().map(|d| d.duration_since(t0).as_secs_f64() * 1000.0).collect::<Vec<_>>();
        let mut p = Pacer::default();
        assert_eq!(ms(p.plan(1, 2, t0)), [0.0, 25.0], "a first frame spreads over 50 ms");
        assert_eq!(ms(p.plan(1, 4, t0 + Duration::from_millis(40))), [40.0, 50.0, 60.0, 70.0], "over the 40 ms since the last");
        assert_eq!(ms(p.plan(2, 2, t0 + Duration::from_millis(50))), [70.0, 75.0], "another track waits behind what's queued");
        assert_eq!(ms(p.plan(1, 1, t0 + Duration::from_millis(500))), [500.0], "a lone piece waited");
    }

    #[test]
    fn noise_and_a_piece_from_sender_zero_are_dropped() {
        assert_eq!(sort(vec![0; SENDER_BYTES + HEADER], vec![1, 2]), None);
        let p = piece();
        assert_eq!(sort([&[0u8; 4][..], &p[..HEADER]].concat(), p[HEADER..].to_vec()), None);
    }
}

/// A keyframe lands as a few hundred pieces at once, and Windows' default receive buffer holds a few dozen.
const SOCKET_BUFFER: usize = 8 << 20;

fn bind_with_room(v6: bool) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let (domain, any) = if v6 { (Domain::IPV6, "[::]:0") } else { (Domain::IPV4, "0.0.0.0:0") };
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = socket.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = socket.set_send_buffer_size(SOCKET_BUFFER);
    socket.set_nonblocking(true)?;
    socket.bind(&any.parse::<std::net::SocketAddr>().map_err(io::Error::other)?.into())?;
    Ok(socket.into())
}
