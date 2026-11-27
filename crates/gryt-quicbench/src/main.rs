//! Today's sealed UDP against QUIC datagrams, through gryt-sfu's own hub, on loopback with loss,
//! delay, jitter and a bandwidth cap added in the relay process. QUIC-BENCH.md says how to run it.

mod e2e;
mod relay;

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use gryt_sfu::hub::{self, Hub, Member, Out};
use gryt_sfu::seal::{self, FROM_SFU, Replay, TO_SFU};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use ring::aead::LessSafeKey;
use tokio::net::UdpSocket;

pub const RELAY_UDP: u16 = 5350;
pub const RELAY_QUIC: u16 = 5351;
pub const PROXY_A: u16 = 5352;
pub const PROXY_B: u16 = 5354; // 5353 is mDNS
/// 510 kbps stereo in 2.5 ms frames: the engine's top setting (GV_FRAME 120, OPUS_MAX_BITRATE).
const OPUS_BYTES: usize = 159;
const FRAME: Duration = Duration::from_micros(2500);
pub const AUDIO: usize = 0;
pub const VIDEO: usize = 1;
pub const HEADER: [usize; 2] = [8, 16];
const PIECE: usize = 1100;

static T0: OnceLock<Instant> = OnceLock::new();
/// 0.0.0.0 when another machine takes part (bind=any), loopback otherwise.
pub static BIND_ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static SEND_FAIL: AtomicU64 = AtomicU64::new(0);
static LINK_LOST: AtomicU64 = AtomicU64::new(0);
static QUEUE_DROP: AtomicU64 = AtomicU64::new(0);

pub fn now_ns() -> u64 {
    T0.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

fn ms(x: f64) -> Duration {
    Duration::from_secs_f64(x.max(0.0) / 1000.0)
}

pub fn kv(args: &[String]) -> HashMap<String, String> {
    args.iter().filter_map(|a| a.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

pub fn num(kv: &HashMap<String, String>, k: &str, d: f64) -> f64 {
    kv.get(k).map_or(d, |v| v.parse().unwrap())
}

#[derive(Clone)]
pub struct Cfg {
    pub transport: String,
    pub seal: bool,
    pub link: Link,
    pub video: bool,
    pub video_mbps: f64,
    pub separate: bool,
    pub cc: String,
    pub dgbuf: usize,
    pub tthresh: f32,
    pub secs: f64,
    pub rebind: bool,
    pub seed: u64,
}

impl Cfg {
    fn parse(args: &[String]) -> Cfg {
        let kv = kv(args);
        let f = |k: &str, d: f64| num(&kv, k, d);
        let s = |k: &str, d: &str| kv.get(k).cloned().unwrap_or(d.into());
        Cfg {
            transport: s("transport", "udp"),
            seal: f("seal", 1.0) != 0.0,
            link: Link::parse(&kv),
            video: f("video", 1.0) != 0.0,
            video_mbps: f("vmbps", 10.0),
            separate: s("conns", "same") == "separate",
            cc: s("cc", "cubic"),
            dgbuf: f("dgbuf", (1 << 20) as f64) as usize,
            tthresh: f("tthresh", 9.0 / 8.0) as f32,
            secs: f("secs", 10.0),
            rebind: f("rebind", 0.0) != 0.0,
            seed: f("seed", 1.0) as u64,
        }
    }
}

// ── the link: loss, delay ± jitter, and a tail-drop queue in front of a rate cap ──

#[derive(Clone, Copy, Default)]
pub struct Link {
    pub loss: f64,
    pub delay: f64,
    pub jitter: f64,
    pub cap_mbps: f64,
    pub queue_ms: f64,
    /// Jitter per packet, so packets pass each other; off, the link keeps their order.
    pub reorder: bool,
}

impl Link {
    pub fn parse(kv: &HashMap<String, String>) -> Link {
        Link { loss: num(kv, "loss", 0.0), delay: num(kv, "delay", 0.0), jitter: num(kv, "jitter", 0.0), cap_mbps: num(kv, "cap", 0.0), queue_ms: num(kv, "queue", 100.0), reorder: num(kv, "reorder", 0.0) != 0.0 }
    }

    pub fn active(&self) -> bool {
        self.loss > 0.0 || self.delay > 0.0 || self.cap_mbps > 0.0
    }
}

struct Shaper {
    l: Link,
    free: Instant,
    last: Instant,
    rng: u64,
}

impl Shaper {
    fn new(l: Link, seed: u64) -> Self {
        Shaper { l, free: Instant::now(), last: Instant::now(), rng: seed.wrapping_mul(0x9E3779B97F4A7C15) | 1 }
    }

    fn rand(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    /// When a datagram of len bytes comes out the far end, or None when the link loses it.
    fn when(&mut self, len: usize, now: Instant) -> Option<Instant> {
        if self.rand() * 100.0 < self.l.loss {
            LINK_LOST.fetch_add(1, Relaxed);
            return None;
        }
        let mut t = now;
        if self.l.cap_mbps > 0.0 {
            let start = self.free.max(now);
            if start - now > ms(self.l.queue_ms) {
                QUEUE_DROP.fetch_add(1, Relaxed);
                return None;
            }
            self.free = start + Duration::from_secs_f64((len + 28) as f64 * 8.0 / (self.l.cap_mbps * 1e6));
            t = self.free;
        }
        let j = (self.rand() * 2.0 - 1.0) * self.l.jitter;
        let mut at = t + ms(self.l.delay + j);
        if !self.l.reorder {
            at = at.max(self.last);
            self.last = at;
        }
        Some(at)
    }
}

type Job = (Instant, Box<dyn FnOnce() + Send>);

/// One direction of a link. Its own task sends in order, since tokio's timers due in the same
/// millisecond fire in any order, and that reordering alone collapses QUIC's window.
struct Pipe {
    sh: Mutex<Shaper>,
    tx: tokio::sync::mpsc::UnboundedSender<Job>,
}

impl Pipe {
    fn new(l: Link, seed: u64) -> Arc<Pipe> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Job>();
        tokio::spawn(async move {
            while let Some((at, f)) = rx.recv().await {
                tokio::time::sleep_until(at.into()).await;
                f()
            }
        });
        Arc::new(Pipe { sh: Mutex::new(Shaper::new(l, seed)), tx })
    }

    fn pass(&self, d: Vec<u8>, send: impl FnOnce(Vec<u8>) + Send + 'static) {
        let (at, reorder) = {
            let mut sh = self.sh.lock().unwrap();
            let Some(at) = sh.when(d.len(), Instant::now()) else { return };
            (at, sh.l.reorder)
        };
        if reorder {
            tokio::spawn(async move {
                tokio::time::sleep_until(at.into()).await;
                send(d)
            });
        } else {
            let _ = self.tx.send((at, Box::new(move || send(d))));
        }
    }
}

/// One client's access link: everything it sends from any local port shares the uplink. The cap
/// is on the uplink only, so there is one bottleneck.
pub fn proxy(port: u16, relay: SocketAddr, link: Link, seed: u64) {
    let front = udp_sock(port);
    tokio::spawn(proxy_run(front, relay, link, seed));
}

async fn proxy_run(front: std::net::UdpSocket, relay: SocketAddr, link: Link, seed: u64) {
    let front = Arc::new(UdpSocket::from_std(front).unwrap());
    let up = Pipe::new(link, seed);
    let down = Pipe::new(Link { cap_mbps: 0.0, ..link }, seed + 7);
    let mut backs: HashMap<SocketAddr, Arc<UdpSocket>> = HashMap::new();
    let mut buf = vec![0u8; 65536];
    loop {
        let Ok((n, from)) = front.recv_from(&mut buf).await else { continue };
        let back = backs
            .entry(from)
            .or_insert_with(|| {
                let s = udp_sock(0);
                s.connect(relay).unwrap();
                let s = Arc::new(UdpSocket::from_std(s).unwrap());
                let (b, f, d) = (s.clone(), front.clone(), down.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    loop {
                        let Ok(n) = b.recv(&mut buf).await else { continue };
                        let f = f.clone();
                        d.pass(buf[..n].to_vec(), move |x| drop(f.try_send_to(&x, from)));
                    }
                });
                s
            })
            .clone();
        up.pass(buf[..n].to_vec(), move |x| drop(back.try_send(&x)));
    }
}

/// Loopback with 8 MB buffers, as the SFU sets its own, so the bench's sockets never drop first.
pub fn udp_sock(port: u16) -> std::net::UdpSocket {
    use socket2::{Domain, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap();
    let _ = s.set_recv_buffer_size(8 << 20);
    let _ = s.set_send_buffer_size(8 << 20);
    let ip = if BIND_ANY.load(Relaxed) { [0, 0, 0, 0] } else { [127, 0, 0, 1] };
    s.bind(&SocketAddr::from((ip, port)).into()).unwrap();
    s.set_nonblocking(true).unwrap();
    s.into()
}

// ── packets, byte for byte as packet.h and the video piece header write them ──

fn stamp(b: &mut [u8], seq: u32) {
    b[..8].copy_from_slice(&now_ns().to_be_bytes());
    b[8..12].copy_from_slice(&seq.to_be_bytes());
}

fn audio_packet(seq: u32) -> Vec<u8> {
    let mut p = vec![0u8; 8 + OPUS_BYTES];
    p[0] = 1;
    p[1] = 1;
    p[2..4].copy_from_slice(&(seq as u16).to_be_bytes());
    p[4..8].copy_from_slice(&(seq.wrapping_mul(120)).to_be_bytes());
    stamp(&mut p[8..], seq);
    p
}

pub fn video_piece(frame: u16, piece: u16, pieces: u16, key: bool, seq: u32, len: usize) -> Vec<u8> {
    let mut p = vec![0u8; 16 + len];
    p[0] = 2;
    p[1] = key as u8;
    p[3] = 1;
    p[4..6].copy_from_slice(&frame.to_be_bytes());
    p[6..8].copy_from_slice(&piece.to_be_bytes());
    p[8..10].copy_from_slice(&pieces.to_be_bytes());
    p[12..16].copy_from_slice(&(frame as u32 * 1500).to_be_bytes());
    stamp(&mut p[16..], seq);
    p
}

/// A layers request for "all": joins the video hub without sending a piece.
pub fn video_join() -> Vec<u8> {
    let mut b = vec![3, 3, 0, 0, 0, 0, 0, 0, 0xff];
    b.resize(16, 0);
    b
}

/// 60 fps, a keyframe every 2 s at 8x a delta frame; 10.2 Mbit/s of pieces at vmbps=10.
pub async fn send_video(secs: f64, mbps: f64, sent: Arc<AtomicU64>, send: impl Fn(&[u8])) {
    let mut iv = tokio::time::interval(Duration::from_secs_f64(1.0 / 60.0));
    let mut seq = 0u32;
    for f in 0..(secs * 60.0) as u32 {
        iv.tick().await;
        let key = f % 120 == 0;
        let size = ((if key { 160_000.0 } else { 20_000.0 }) * mbps / 10.2) as usize;
        let pieces = size.div_ceil(PIECE);
        for i in 0..pieces {
            seq += 1;
            send(&video_piece(f as u16, i as u16, pieces as u16, key, seq, PIECE.min(size - i * PIECE)));
        }
        sent.fetch_add(pieces as u64, Relaxed);
    }
}

#[derive(Default)]
pub struct Rx {
    audio: Vec<(u32, u64, u64)>,
    video: Vec<(u32, u64, u64)>,
    first_audio: Option<u64>,
}

/// A forwarded packet: sender id, then the packet as sent.
pub fn on_forwarded(rx: &Mutex<Rx>, b: &[u8]) {
    let t = now_ns();
    let Some(p) = b.get(4..) else { return };
    let Some(&v) = p.first() else { return };
    let kind = match v {
        1 => AUDIO,
        2 => VIDEO,
        _ => return,
    };
    let h = HEADER[kind];
    if p.len() < h + 12 {
        return;
    }
    let sent = u64::from_be_bytes(p[h..h + 8].try_into().unwrap());
    let seq = u32::from_be_bytes(p[h + 8..h + 12].try_into().unwrap());
    let mut r = rx.lock().unwrap();
    if kind == AUDIO {
        r.first_audio.get_or_insert(t);
        r.audio.push((seq, sent, t));
    } else {
        r.video.push((seq, sent, t));
    }
}

// ── sessions and the sealed-UDP client, as net.c does it ──

pub struct Sess {
    pub id: u32,
    pub raw: [u8; 32],
    pub key: LessSafeKey,
    pub out: AtomicU32,
    pub replay: Mutex<Replay>,
}

impl Sess {
    pub fn new(id: u32, raw: &[u8; 32]) -> Arc<Sess> {
        Arc::new(Sess { id, raw: *raw, key: seal::key(raw), out: AtomicU32::new(0), replay: Mutex::default() })
    }

    pub fn from_offer(o: &serde_json::Value) -> Arc<Sess> {
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        Sess::new(o["session"].as_u64().unwrap() as u32, &raw)
    }

    pub fn seal(&self, kind: usize, p: &[u8]) -> Vec<u8> {
        let c = self.out.fetch_add(1, Relaxed) + 1;
        seal::seal(&self.key, TO_SFU, self.id, c, &p[..HEADER[kind]], &p[HEADER[kind]..])
    }
}

/// A packet from the SFU opened with whichever session it names: (kind, sender id + packet).
pub fn open_forwarded(sess: &[Arc<Sess>], b: &[u8]) -> Option<(usize, Vec<u8>)> {
    let id = u32::from_be_bytes(b.get(..4)?.try_into().ok()?);
    let kind = sess.iter().position(|s| s.id == id)?;
    let (mut c, body) = seal::open(&sess[kind].key, FROM_SFU, b, 4 + HEADER[kind], &mut sess[kind].replay.lock().unwrap())?;
    c.extend_from_slice(&body);
    Some((kind, c))
}

#[derive(Default)]
struct Wire {
    tx_bytes: AtomicU64,
    tx_dgrams: AtomicU64,
    rx_bytes: AtomicU64,
    rx_dgrams: AtomicU64,
}

pub struct UdpClient {
    to: SocketAddr,
    sess: [Arc<Sess>; 2],
    socks: Mutex<Vec<(Arc<UdpSocket>, tokio::task::JoinHandle<()>)>>,
    rx: Arc<Mutex<Rx>>,
    wire: Wire,
}

impl UdpClient {
    pub fn new(to: SocketAddr, sess: [Arc<Sess>; 2], separate: bool, rx: Arc<Mutex<Rx>>) -> Arc<Self> {
        let c = Arc::new(UdpClient { to, sess, socks: Mutex::default(), rx, wire: Wire::default() });
        for _ in 0..if separate { 2 } else { 1 } {
            let s = c.socket();
            c.socks.lock().unwrap().push(s);
        }
        c
    }

    fn socket(self: &Arc<Self>) -> (Arc<UdpSocket>, tokio::task::JoinHandle<()>) {
        let s = Arc::new(UdpSocket::from_std(udp_sock(0)).unwrap());
        let (me, r) = (self.clone(), s.clone());
        let task = tokio::spawn(async move {
            let mut buf = vec![0u8; 65536];
            loop {
                let Ok((n, _)) = r.recv_from(&mut buf).await else { continue };
                me.wire.rx_bytes.fetch_add(n as u64, Relaxed);
                me.wire.rx_dgrams.fetch_add(1, Relaxed);
                if let Some((_, p)) = open_forwarded(&me.sess, &buf[..n]) {
                    on_forwarded(&me.rx, &p);
                }
            }
        });
        (s, task)
    }

    pub fn send(&self, kind: usize, p: &[u8]) {
        let d = self.sess[kind].seal(kind, p);
        let socks = self.socks.lock().unwrap();
        match socks[kind.min(socks.len() - 1)].0.try_send_to(&d, self.to) {
            Ok(_) => {
                self.wire.tx_bytes.fetch_add(d.len() as u64, Relaxed);
                self.wire.tx_dgrams.fetch_add(1, Relaxed);
            }
            Err(_) => drop(SEND_FAIL.fetch_add(1, Relaxed)),
        }
    }

    /// A new local port, as a phone gets on a new network; the old one is gone.
    fn rebind(self: &Arc<Self>) {
        let n = self.socks.lock().unwrap().len();
        for i in 0..n {
            let s = self.socket();
            let old = std::mem::replace(&mut self.socks.lock().unwrap()[i], s);
            old.1.abort();
        }
    }
}

// ── QUIC ──

#[derive(Debug)]
struct AnyCert(Arc<rustls::crypto::CryptoProvider>);

// shortcut: accepts any certificate; a real client pins the SFU's hash. Fine for a loopback bench.
impl rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &rustls::pki_types::CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

const ALPN: &[u8] = b"gryt/1";

/// No congestion window and so no pacer: quinn turns pacing off above u32::MAX.
struct NoCc;
impl quinn::congestion::Controller for NoCc {
    fn on_congestion_event(&mut self, _: Instant, _: Instant, _: bool, _: u64) {}
    fn on_mtu_update(&mut self, _: u16) {}
    fn window(&self) -> u64 {
        1 << 40
    }
    fn clone_box(&self) -> Box<dyn quinn::congestion::Controller> {
        Box::new(NoCc)
    }
    fn initial_window(&self) -> u64 {
        1 << 40
    }
    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any> {
        self
    }
}
impl quinn::congestion::ControllerFactory for NoCc {
    fn build(self: Arc<Self>, _: Instant, _: u16) -> Box<dyn quinn::congestion::Controller> {
        Box::new(NoCc)
    }
}

pub fn transport(cc: &str, dgbuf: usize, tthresh: f32) -> Arc<quinn::TransportConfig> {
    use quinn::congestion::{BbrConfig, CubicConfig, NewRenoConfig};
    let mut t = quinn::TransportConfig::default();
    t.datagram_send_buffer_size(dgbuf);
    t.time_threshold(tthresh);
    t.datagram_receive_buffer_size(Some(8 << 20));
    t.congestion_controller_factory(match cc {
        "cubic" => Arc::new(CubicConfig::default()),
        "newreno" => Arc::new(NewRenoConfig::default()),
        "bbr" => Arc::new(BbrConfig::default()),
        "none" => Arc::new(NoCc),
        x => panic!("cc {x}"),
    });
    Arc::new(t)
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn quic_server(port: u16, t: Arc<quinn::TransportConfig>) -> quinn::Endpoint {
    let c = rcgen::generate_simple_self_signed(vec!["gryt".into()]).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(c.key_pair.serialize_der());
    let mut tls = rustls::ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![c.cert.der().clone()], key.into())
        .unwrap();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut sc = quinn::ServerConfig::with_crypto(Arc::new(QuicServerConfig::try_from(tls).unwrap()));
    sc.transport_config(t);
    quinn::Endpoint::new(quinn::EndpointConfig::default(), Some(sc), udp_sock(port), Arc::new(quinn::TokioRuntime)).unwrap()
}

pub async fn quic_connect(to: SocketAddr, t: Arc<quinn::TransportConfig>) -> (quinn::Endpoint, quinn::Connection) {
    let p = provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCert(p)))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN.to_vec()];
    let mut cc = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls).unwrap()));
    cc.transport_config(t);
    let ep = quinn::Endpoint::new(quinn::EndpointConfig::default(), None, udp_sock(0), Arc::new(quinn::TokioRuntime)).unwrap();
    let conn = ep.connect_with(cc, to, "gryt").unwrap().await.unwrap();
    (ep, conn)
}

/// The SFU's QUIC front: datagrams into the same hubs udp.rs feeds. With the seal on, the packet
/// is the sealed one, unchanged; with it off, the version byte says which hub.
pub struct QuicRelay {
    pub hubs: [Arc<Hub>; 2],
    pub seal: bool,
    pub sessions: Mutex<HashMap<u32, (usize, [u8; 32])>>,
    pub got: [AtomicU64; 2],
}

struct QuicOut {
    conn: quinn::Connection,
    header: usize,
    seal: Option<(u32, LessSafeKey, AtomicU32)>,
}

impl Out for QuicOut {
    fn send(&self, b: &[u8]) {
        let clear = 4 + self.header;
        let d = match &self.seal {
            Some((id, key, n)) if b.len() >= clear => seal::seal(key, FROM_SFU, *id, n.fetch_add(1, Relaxed) + 1, &b[..clear], &b[clear..]),
            Some(_) => return,
            None => b.to_vec(),
        };
        let _ = self.conn.send_datagram(d.into());
    }
}

impl QuicRelay {
    pub fn new(seal: bool) -> Arc<Self> {
        Arc::new(QuicRelay { hubs: [Arc::new(Hub::new(hub::AUDIO)), Arc::new(Hub::new(hub::VIDEO))], seal, sessions: Mutex::default(), got: Default::default() })
    }

    pub fn offer(&self, kind: usize) -> Arc<Sess> {
        let mut raw = [0u8; 32];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut raw).unwrap();
        let mut s = self.sessions.lock().unwrap();
        let id = s.len() as u32 + 1;
        s.insert(id, (kind, raw));
        Sess::new(id, &raw)
    }

    pub async fn serve(self: Arc<Self>, ep: quinn::Endpoint) {
        while let Some(inc) = ep.accept().await {
            let me = self.clone();
            tokio::spawn(async move {
                if let Ok(conn) = inc.await {
                    me.conn(conn).await
                }
            });
        }
    }

    async fn conn(&self, conn: quinn::Connection) {
        let mut members: [Option<Arc<Member>>; 2] = [None, None];
        let mut opened: HashMap<u32, (usize, Arc<Sess>)> = HashMap::new();
        while let Ok(d) = conn.read_datagram().await {
            let (kind, packet, sealed) = if self.seal {
                let Some(id) = d.get(..4).map(|b| u32::from_be_bytes(b.try_into().unwrap())) else { continue };
                if !opened.contains_key(&id) {
                    let Some(&(k, raw)) = self.sessions.lock().unwrap().get(&id) else { continue };
                    opened.insert(id, (k, Sess::new(id, &raw)));
                }
                let (k, s) = &opened[&id];
                let Some((mut c, body)) = seal::open(&s.key, TO_SFU, &d, HEADER[*k], &mut s.replay.lock().unwrap()) else { continue };
                c.extend_from_slice(&body);
                (*k, c, Some((id, s.raw)))
            } else {
                let kind = if d.first() == Some(&1) { AUDIO } else { VIDEO };
                (kind, d.to_vec(), None)
            };
            self.got[kind].fetch_add(1, Relaxed);
            let hub = &self.hubs[kind];
            let m = members[kind]
                .get_or_insert_with(|| {
                    let out = QuicOut { conn: conn.clone(), header: HEADER[kind], seal: sealed.map(|(id, raw)| (id, seal::key(&raw), AtomicU32::new(0))) };
                    hub.join("room", &format!("{}-{kind}", conn.stable_id()), Box::new(out), None)
                })
                .clone();
            hub.forward(&m, &packet, Instant::now());
        }
        for (k, m) in members.iter().enumerate() {
            if let Some(m) = m {
                self.hubs[k].leave(m);
            }
        }
    }
}

struct QuicClient {
    conns: Vec<(quinn::Endpoint, quinn::Connection)>,
    sess: Option<[Arc<Sess>; 2]>,
}

impl QuicClient {
    async fn new(to: SocketAddr, sess: Option<[Arc<Sess>; 2]>, separate: bool, rx: Arc<Mutex<Rx>>, t: Arc<quinn::TransportConfig>) -> Arc<Self> {
        let mut conns = vec![];
        for _ in 0..if separate { 2 } else { 1 } {
            conns.push(quic_connect(to, t.clone()).await);
        }
        let c = Arc::new(QuicClient { conns, sess });
        for (_, conn) in &c.conns {
            let (conn, me, rx) = (conn.clone(), c.clone(), rx.clone());
            tokio::spawn(async move {
                while let Ok(d) = conn.read_datagram().await {
                    match &me.sess {
                        Some(s) => {
                            if let Some((_, p)) = open_forwarded(s, &d) {
                                on_forwarded(&rx, &p)
                            }
                        }
                        None => on_forwarded(&rx, &d),
                    }
                }
            });
        }
        c
    }

    fn send(&self, kind: usize, p: &[u8]) {
        let d = match &self.sess {
            Some(s) => s[kind].seal(kind, p),
            None => p.to_vec(),
        };
        if self.conns[kind.min(self.conns.len() - 1)].1.send_datagram(d.into()).is_err() {
            SEND_FAIL.fetch_add(1, Relaxed);
        }
    }

    fn rebind(&self) {
        for (ep, _) in &self.conns {
            ep.rebind(udp_sock(0)).unwrap();
        }
    }

    fn wire(&self) -> [u64; 4] {
        let mut w = [0; 4];
        for (_, c) in &self.conns {
            let s = c.stats();
            for (i, v) in [s.udp_tx.bytes, s.udp_tx.datagrams, s.udp_rx.bytes, s.udp_rx.datagrams].into_iter().enumerate() {
                w[i] += v;
            }
        }
        w
    }
}

pub fn path_stats(c: &quinn::Connection) -> String {
    let s = c.stats().path;
    format!("{{\"cwnd\":{},\"rtt_ms\":{:.1},\"lost\":{},\"congestion_events\":{}}}", s.cwnd, s.rtt.as_secs_f64() * 1e3, s.lost_packets, s.congestion_events)
}

enum Client {
    Udp(Arc<UdpClient>),
    Quic(Arc<QuicClient>),
}

impl Client {
    fn send(&self, kind: usize, p: &[u8]) {
        match self {
            Client::Udp(c) => c.send(kind, p),
            Client::Quic(c) => c.send(kind, p),
        }
    }
    fn rebind(&self) {
        match self {
            Client::Udp(c) => c.rebind(),
            Client::Quic(c) => c.rebind(),
        }
    }
    fn wire(&self) -> [u64; 4] {
        match self {
            Client::Udp(c) => [&c.wire.tx_bytes, &c.wire.tx_dgrams, &c.wire.rx_bytes, &c.wire.rx_dgrams].map(|a| a.load(Relaxed)),
            Client::Quic(c) => c.wire(),
        }
    }
}

#[cfg(not(unix))]
pub fn cpu_ms() -> f64 {
    f64::NAN
}

#[cfg(unix)]
pub fn cpu_ms() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let t = |v: libc::timeval| v.tv_sec as f64 * 1e3 + v.tv_usec as f64 / 1e3;
    t(u.ru_utime) + t(u.ru_stime)
}

pub fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// First arrivals only, by seq: (seq, sent ns, received ns).
fn unique(v: &[(u32, u64, u64)]) -> Vec<(u32, u64, u64)> {
    let mut seen = HashSet::new();
    v.iter().filter(|x| seen.insert(x.0)).cloned().collect()
}

fn j(x: f64) -> String {
    if x.is_finite() { format!("{x:.3}") } else { "null".into() }
}

async fn bench(cfg: Cfg, args: &[String]) {
    now_ns();
    let quic = cfg.transport == "quic";
    let t = transport(&cfg.cc, cfg.dgbuf, cfg.tthresh);
    let mut relay = relay::Relay::open(args);
    let [to_a, to_b] = relay.offers.to;
    let [sa, sb] = relay.offers.sess.clone();
    let make = |to: SocketAddr, sess: [Arc<Sess>; 2], rx: Arc<Mutex<Rx>>| {
        let (t, seal, separate) = (t.clone(), cfg.seal, cfg.separate);
        async move {
            if quic {
                Client::Quic(QuicClient::new(to, seal.then_some(sess), separate, rx, t).await)
            } else {
                Client::Udp(UdpClient::new(to, sess, separate, rx))
            }
        }
    };

    let rx_b = Arc::new(Mutex::new(Rx::default()));
    let b = make(to_b, sb, rx_b.clone()).await;
    for _ in 0..3 {
        b.send(AUDIO, &audio_packet(0));
        b.send(VIDEO, &video_join());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let cpu0 = cpu_ms();
    let t_connect = now_ns();
    let a = Arc::new(make(to_a, sa, Arc::new(Mutex::new(Rx::default()))).await);
    let connected_ms = (now_ns() - t_connect) as f64 / 1e6;
    let n_audio = (cfg.secs / FRAME.as_secs_f64()) as u32;
    let audio = {
        let a = a.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(FRAME);
            for seq in 1..=n_audio {
                iv.tick().await;
                a.send(AUDIO, &audio_packet(seq));
            }
        })
    };
    let video_sent = Arc::new(AtomicU64::new(0));
    let video = cfg.video.then(|| {
        let (a, vs) = (a.clone(), video_sent.clone());
        tokio::spawn(send_video(cfg.secs, cfg.video_mbps, vs, move |p| a.send(VIDEO, p)))
    });
    let (mut t_rebind_a, mut t_rebind_b) = (u64::MAX, u64::MAX);
    if cfg.rebind {
        tokio::time::sleep(Duration::from_secs_f64(cfg.secs * 0.4)).await;
        t_rebind_a = now_ns();
        a.rebind();
        tokio::time::sleep(Duration::from_secs_f64(cfg.secs * 0.3)).await;
        t_rebind_b = now_ns();
        b.rebind();
    }
    audio.await.unwrap();
    if let Some(v) = video {
        v.await.unwrap();
    }
    let wire_a = a.wire();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let wire_b = b.wire();
    let cpu = cpu_ms() - cpu0;

    let r = rx_b.lock().unwrap();
    let au = unique(&r.audio);
    let lat: Vec<f64> = au.iter().map(|x| (x.2 as f64 - x.1 as f64) / 1e6).collect();
    let settled = t_connect + 2_000_000_000;
    let lat_ss: Vec<f64> = au.iter().filter(|x| x.1 >= settled).map(|x| (x.2 as f64 - x.1 as f64) / 1e6).collect();
    let sent_ss = (n_audio as f64 - (2.0 - connected_ms / 1e3) / FRAME.as_secs_f64()) as usize;
    let mut by_rx = au.clone();
    by_rx.sort_by_key(|x| x.2);
    let transit: Vec<f64> = by_rx.iter().map(|x| x.2 as f64 - x.1 as f64).collect();
    let jitter = transit.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / transit.len().max(2) as f64 / 1e6;
    let gap = |from: u64| by_rx.windows(2).filter(|w| w[0].2 + 50_000_000 >= from && w[0].2 < from.saturating_add(2_000_000_000)).map(|w| (w[1].2 - w[0].2) as f64 / 1e6).fold(0.0, f64::max);
    let vu = unique(&r.video);
    let vlat: Vec<f64> = vu.iter().map(|x| (x.2 as f64 - x.1 as f64) / 1e6).collect();
    let after_b = (au.iter().filter(|x| x.1 >= t_rebind_b).count(), ((cfg.secs * 0.3) / FRAME.as_secs_f64()) as usize);
    let vsent = video_sent.load(Relaxed);
    let media = n_audio as u64 + vsent;
    let first = r.first_audio.map_or(f64::NAN, |f| (f as f64 - t_connect as f64) / 1e6);
    let path = match &*a {
        Client::Quic(c) => path_stats(&c.conns[0].1),
        _ => "null".into(),
    };
    let got = relay.got();
    let at_relay = |k: usize| got[k];
    println!(
        "{{\"transport\":\"{}\",\"seal\":{},\"loss\":{},\"delay\":{},\"jitter\":{},\"cap\":{},\"video\":{},\"conns\":\"{}\",\"cc\":\"{}\",\"dgbuf\":{},\"tthresh\":{},\"rebind\":{},\"reorder\":{},\
\"audio_sent\":{},\"audio_at_relay\":{},\"audio_delivered\":{},\"ss_delivered\":[{},{}],\"ss_p50\":{},\"ss_p99\":{},\"p50\":{},\"p95\":{},\"p99\":{},\"max\":{},\"jitter_ms\":{},\"max_gap_ms\":{},\
\"video_sent\":{},\"video_at_relay\":{},\"video_delivered\":{},\"video_p50\":{},\"video_p99\":{},\
\"up_bytes_per_media\":{},\"up_dgrams_per_media\":{},\"a_rx_bytes\":{},\"b_rx_bytes\":{},\"b_rx_dgrams\":{},\"b_tx_bytes\":{},\
\"cpu_ms_per_1000\":{},\"connect_ms\":{},\"first_audio_ms\":{},\"gap_after_a_switch_ms\":{},\"b_after_switch\":[{},{}],\
\"link_lost\":{},\"queue_drop\":{},\"send_fail\":{},\"path\":{}}}",
        cfg.transport, cfg.seal, cfg.link.loss, cfg.link.delay, cfg.link.jitter, cfg.link.cap_mbps, cfg.video, if cfg.separate { "separate" } else { "same" }, cfg.cc, cfg.dgbuf, cfg.tthresh, cfg.rebind, cfg.link.reorder,
        n_audio, at_relay(AUDIO), au.len(), lat_ss.len(), sent_ss, j(pct(&lat_ss, 0.5)), j(pct(&lat_ss, 0.99)), j(pct(&lat, 0.5)), j(pct(&lat, 0.95)), j(pct(&lat, 0.99)), j(pct(&lat, 1.0)), j(jitter), j(gap(0)),
        vsent, at_relay(VIDEO), vu.len(), j(pct(&vlat, 0.5)), j(pct(&vlat, 0.99)),
        j(wire_a[0] as f64 / media as f64), j(wire_a[1] as f64 / media as f64), wire_a[2], wire_b[2], wire_b[3], wire_b[0],
        j(cpu / media as f64 * 1000.0), j(connected_ms), j(first), j(if cfg.rebind { gap(t_rebind_a) } else { f64::NAN }), after_b.0, after_b.1,
        LINK_LOST.load(Relaxed), QUEUE_DROP.load(Relaxed), SEND_FAIL.load(Relaxed), path,
    );
}

fn main() {
    // --listen x and --connect x are listen=x and connect=x.
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut args = vec![];
    let mut it = raw.into_iter();
    while let Some(a) = it.next() {
        match a.strip_prefix("--") {
            Some(k) => args.push(format!("{k}={}", it.next().expect("a value"))),
            None => args.push(a),
        }
    }
    if args.iter().any(|a| a.starts_with("connect=") || a == "bind=any" || a.starts_with("listen=")) {
        BIND_ANY.store(true, Relaxed);
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let rest = args[1.min(args.len())..].to_vec();
    match args.first().map(String::as_str) {
        Some("e2e") => rt.block_on(e2e::run(&rest)),
        Some("analyze") => e2e::analyze(&rest),
        Some("serve-run") => rt.block_on(relay::serve_run(&rest)),
        Some("relay") => {
            let ports: Vec<String> = rest.iter().filter(|a| ["udp_port=", "quic_port=", "proxy_a=", "proxy_b="].iter().any(|k| a.starts_with(k))).cloned().collect();
            relay::listen(&kv(&rest).get("listen").cloned().unwrap_or("0.0.0.0:5359".into()), &ports)
        }
        _ => rt.block_on(bench(Cfg::parse(&args), &args)),
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_loses_about_its_rate_keeps_order_and_holds_to_its_cap() {
        let mut s = Shaper::new(Link { loss: 5.0, delay: 20.0, jitter: 10.0, ..Default::default() }, 3);
        let now = Instant::now();
        let at: Vec<Instant> = (0..20000).filter_map(|_| s.when(100, now)).collect();
        assert!((18800..19200).contains(&at.len()), "{}", at.len());
        assert!(at.windows(2).all(|w| w[0] <= w[1]));
        let mut c = Shaper::new(Link { cap_mbps: 8.0, queue_ms: 100.0, ..Default::default() }, 3);
        let last = (0..10000).filter_map(|_| c.when(972, now)).last().unwrap();
        assert!((last - now).as_secs_f64() <= 0.101);
    }
}
