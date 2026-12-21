use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use base64::Engine;
use ring::aead::LessSafeKey;
use serde_json::{Value, json};
use tokio::net::UdpSocket;

use crate::hub::{Hub, Member, Out, PROBE_FLAG, PROBE_PING, PROBE_PONG};
use crate::seal::{self, FROM_SFU, PREFIX, Replay, TAG, TO_SFU};

const SESSION_TTL: Duration = Duration::from_secs(30);
const SOCKET_BUFFER: usize = 8 << 20;
const CHALLENGE_GAP: Duration = Duration::from_millis(250);
const CHALLENGE_PATIENCE: Duration = Duration::from_secs(2);
const NONCES_KEPT: usize = 4;
const ADDR_TTL: Duration = Duration::from_secs(30);
const PONG_RATE: f64 = 20.0;
const BACKLOG: usize = 256;

pub type Spent = Arc<OnceLock<Box<dyn Fn(&str) + Send + Sync>>>;

#[derive(Default)]
struct Live {
    replay: Replay,
    addr: Option<SocketAddr>,
    out: u32,
    member: Option<Arc<Member>>,
    heard: Option<Instant>,
    pending: Option<SocketAddr>,
    nonces: Vec<u32>,
    challenged: Option<Instant>,
    minted: Option<Instant>,
    pongs: crate::hub::Bucket,
}

impl Live {
    fn next(&mut self) -> Option<u32> {
        self.out = self.out.checked_add(1)?;
        Some(self.out)
    }

    fn proven(&self, now: Instant) -> Option<SocketAddr> {
        self.addr.filter(|_| self.heard.is_some_and(|h| now.saturating_duration_since(h) <= ADDR_TTL))
    }

    fn prove(&mut self, addr: SocketAddr, now: Instant) {
        (self.addr, self.heard, self.pending) = (Some(addr), Some(now), None);
        self.nonces.clear();
    }
}

// Go's WriteToUDP waits for room in the send buffer. This waits in a short per-session queue instead.
type Waiting = VecDeque<(Vec<u8>, SocketAddr)>;

struct Backlog {
    sock: Arc<UdpSocket>,
    queue: Mutex<(Waiting, bool)>,
}

// macOS answers a full UDP buffer with ENOBUFS, not WouldBlock, and tokio won't wait on that one.
fn full(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock || (cfg!(target_os = "macos") && e.raw_os_error() == Some(55))
}

fn dropped() {
    crate::metrics::UDP_SEND_DROPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

impl Backlog {
    fn new(sock: Arc<UdpSocket>) -> Arc<Self> {
        Arc::new(Backlog { sock, queue: Mutex::default() })
    }

    fn send(self: &Arc<Self>, datagram: Vec<u8>, addr: SocketAddr) {
        let mut q = self.queue.lock().unwrap();
        let (waiting, draining) = &mut *q;
        if !*draining {
            match self.sock.try_send_to(&datagram, addr) {
                Ok(_) => return,
                Err(e) if full(&e) => {}
                Err(_) => return dropped(),
            }
        }
        if waiting.len() >= BACKLOG {
            return dropped();
        }
        waiting.push_back((datagram, addr));
        if !*draining {
            let Ok(rt) = tokio::runtime::Handle::try_current() else {
                waiting.clear();
                return dropped();
            };
            *draining = true;
            rt.spawn(self.clone().drain());
        }
    }

    async fn drain(self: Arc<Self>) {
        loop {
            let Some((datagram, addr)) = ({
                let mut q = self.queue.lock().unwrap();
                let next = q.0.pop_front();
                q.1 = next.is_some();
                next
            }) else {
                return;
            };
            let mut tries = 0;
            loop {
                match self.sock.send_to(&datagram, addr).await {
                    Err(e) if full(&e) && tries < 50 => {
                        tries += 1;
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    Err(_) => break dropped(),
                    Ok(_) => break,
                }
            }
        }
    }
}

struct Session {
    id: u32,
    key: LessSafeKey,
    peer_id: String,
    room_id: String,
    created: Instant,
    hub: Arc<Hub>,
    out: Arc<Backlog>,
    spent: Spent,
    live: Mutex<Live>,
}

struct SessionOut(Weak<Session>);

impl Out for SessionOut {
    fn send(&self, b: &[u8]) {
        let Some(s) = self.0.upgrade() else { return };
        let addr = s.live.lock().unwrap().proven(Instant::now());
        if let Some(addr) = addr {
            s.send_to(addr, b);
        }
    }
}

impl Session {
    fn send_to(&self, addr: SocketAddr, b: &[u8]) {
        let clear = 4 + self.hub.kind.header;
        if b.len() < clear {
            return;
        }
        let (counter, member) = {
            let mut l = self.live.lock().unwrap();
            (l.next(), l.member.clone())
        };
        match counter {
            Some(counter) => self.out.send(seal::seal(&self.key, FROM_SFU, self.id, counter, &b[..clear], &b[clear..]), addr),
            None => {
                member.into_iter().for_each(|m| self.hub.end(&m));
                if let Some(f) = self.spent.get() {
                    f(&self.peer_id);
                }
            }
        }
    }
}

pub struct Udp {
    sock: Arc<UdpSocket>,
    hosts: Vec<String>,
    port: u16,
    sessions: Mutex<HashMap<u32, Arc<Session>>>,
    pub spent: Spent,
}

pub(crate) fn bind(host: &str, port: u16) -> std::io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Socket, Type};
    let s = if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        let at = SocketAddr::new(ip, port);
        let s = Socket::new(Domain::for_address(at), Type::DGRAM, None)?;
        s.bind(&at.into())?;
        s
    } else {
        let v6 = Socket::new(Domain::IPV6, Type::DGRAM, None).and_then(|s| {
            s.set_only_v6(false)?;
            s.bind(&SocketAddr::from(([0u16; 8], port)).into())?;
            Ok(s)
        });
        match v6 {
            Ok(s) => s,
            Err(_) => {
                let s = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
                s.bind(&SocketAddr::from(([0u8; 4], port)).into())?;
                s
            }
        }
    };
    let _ = s.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = s.set_send_buffer_size(SOCKET_BUFFER);
    s.set_nonblocking(true)?;
    Ok(s.into())
}

pub(crate) fn join_host_port(host: &str, port: u16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

impl Udp {
    pub fn listen(bind_host: &str, port: u16, hosts: Vec<String>) -> std::io::Result<Arc<Udp>> {
        let sock = Arc::new(UdpSocket::from_std(bind(bind_host, port)?)?);
        Ok(Arc::new(Udp { sock, hosts, port, sessions: Mutex::default(), spent: Spent::default() }))
    }

    pub fn offer(&self, hub: &Arc<Hub>, peer_id: &str, room_id: &str) -> Value {
        let mut raw = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut raw);
        let now = Instant::now();
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|_, s| s.live.lock().unwrap().member.is_some() || now.duration_since(s.created) <= SESSION_TTL);
        let mut id = 0;
        while id == 0 || sessions.contains_key(&id) {
            id = rand_core::RngCore::next_u32(&mut rand_core::OsRng);
        }
        let s = Session { id, key: seal::key(&raw), peer_id: peer_id.into(), room_id: room_id.into(), created: now, hub: hub.clone(), out: Backlog::new(self.sock.clone()), spent: self.spent.clone(), live: Mutex::default() };
        sessions.insert(id, Arc::new(s));
        let addrs: Vec<String> = self.hosts.iter().map(|h| join_host_port(h, self.port)).collect();
        json!({ "addrs": addrs, "session": id, "key": base64::engine::general_purpose::STANDARD.encode(raw) })
    }

    pub fn forget(&self, peer_id: &str) {
        self.sessions.lock().unwrap().retain(|_, s| s.peer_id != peer_id || s.live.lock().unwrap().member.is_some());
    }

    pub async fn serve(self: Arc<Self>) {
        let mut buf = vec![0u8; 2048];
        loop {
            match self.sock.recv_from(&mut buf).await {
                Ok((n, addr)) => self.receive(&buf[..n], addr, Instant::now()),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue,
                Err(e) => return log!("❌ Native audio UDP stopped: {e}"),
            }
        }
    }

    fn receive(self: &Arc<Self>, b: &[u8], addr: SocketAddr, now: Instant) {
        if b.len() < PREFIX + TAG {
            return;
        }
        let Some(s) = self.sessions.lock().unwrap().get(&u32::from_be_bytes([b[0], b[1], b[2], b[3]])).cloned() else { return };
        let (opened, member, unproven) = {
            let mut l = s.live.lock().unwrap();
            let newest = l.replay.newest(u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
            let Some(opened) = seal::open(&s.key, TO_SFU, b, s.hub.kind.header, &mut l.replay) else { return };
            let proven = l.proven(now) == Some(addr);
            if proven {
                l.heard = Some(now);
            }
            // QUIC's migration rule: a late packet from the old path doesn't pull the session back.
            (opened, l.member.clone(), newest && !proven)
        };
        if unproven && self.follow(&s, addr, &opened, now) {
            return;
        }
        let m = match member {
            Some(m) => m,
            None => {
                let (udp, id) = (Arc::downgrade(self), s.id);
                let close = move || {
                    if let Some(u) = udp.upgrade() {
                        u.sessions.lock().unwrap().remove(&id);
                    }
                };
                let Some(m) = s.hub.join_checked(&s.room_id, &s.peer_id, Box::new(SessionOut(Arc::downgrade(&s))), Some(Box::new(close))) else { return };
                s.live.lock().unwrap().member = Some(m.clone());
                m
            }
        };
        if opened.1.is_empty() && s.live.lock().unwrap().proven(now) == Some(addr) {
            s.send_to(addr, &vec![0; 4 + s.hub.kind.header]);
        }
        let mut packet = opened.0;
        packet.extend_from_slice(&opened.1);
        s.hub.forward(&m, &packet, now);
    }

    // Audio moves on a pong to our ping, which goes no further; video has no ping, so it follows its audio's IP.
    fn follow(&self, s: &Session, addr: SocketAddr, (clear, secret): &(Vec<u8>, Vec<u8>), now: Instant) -> bool {
        if s.hub.kind.controls {
            if self.audio_at(&s.peer_id, addr, now) {
                s.live.lock().unwrap().prove(addr, now);
            }
            return false;
        }
        let nonce = {
            let mut l = s.live.lock().unwrap();
            let same = l.pending == Some(addr);
            if same
                && clear[1] & PROBE_FLAG != 0
                && secret.len() == 7
                && secret[0] == PROBE_PONG
                && l.pongs.allow(now, PONG_RATE, PONG_RATE)
                && l.nonces.iter().any(|n| secret[1..5] == n.to_be_bytes())
            {
                l.prove(addr, now);
                return true;
            }
            if l.challenged.is_some_and(|at| now.saturating_duration_since(at) < CHALLENGE_GAP) {
                return false;
            }
            if !same {
                l.nonces.clear();
            }
            if !same || l.minted.is_none_or(|at| now.saturating_duration_since(at) >= CHALLENGE_PATIENCE) {
                l.nonces.push(rand_core::RngCore::next_u32(&mut rand_core::OsRng));
                l.minted = Some(now);
            }
            if l.nonces.len() > NONCES_KEPT {
                l.nonces.remove(0);
            }
            (l.pending, l.challenged) = (Some(addr), Some(now));
            *l.nonces.last().expect("a nonce was just made or kept")
        };
        let mut ping = vec![0u8; 4 + s.hub.kind.header + 5];
        ping[4..6].copy_from_slice(&[1, PROBE_FLAG]);
        ping[4 + s.hub.kind.header] = PROBE_PING;
        ping[5 + s.hub.kind.header..].copy_from_slice(&nonce.to_be_bytes());
        s.send_to(addr, &ping);
        false
    }

    fn audio_at(&self, peer_id: &str, addr: SocketAddr, now: Instant) -> bool {
        let audio: Vec<Arc<Session>> = self.sessions.lock().unwrap().values().filter(|s| s.peer_id == peer_id && !s.hub.kind.controls).cloned().collect();
        audio.iter().any(|s| s.live.lock().unwrap().proven(now).is_some_and(|a| a.ip() == addr.ip()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_ping(sock: &std::net::UdpSocket, key: &LessSafeKey, id: u32, counter: u32) {
        let mut buf = [0u8; 2048];
        let n = sock.recv(&mut buf).unwrap();
        let (clear, secret) = seal::open(key, FROM_SFU, &buf[..n], 12, &mut Replay::default()).unwrap();
        assert_eq!((&clear[..6], secret[0], secret.len()), (&[0, 0, 0, 0, 1, PROBE_FLAG][..], PROBE_PING, 5), "an unproven address got something other than the ping");
        let pong = [&[PROBE_PONG][..], &secret[1..5], &[0, 0]].concat();
        sock.send(&seal::seal(key, TO_SFU, id, counter, &[1, PROBE_FLAG, 0, 0, 0, 0, 0, 0], &pong)).unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_sealed_packet_joins_and_reaches_the_other_session() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into(), "::1".into()]).unwrap();
        let port = udp.sock.local_addr().unwrap().port();
        tokio::spawn(udp.clone().serve());
        let offers: Vec<Value> = ["a", "b"].iter().map(|p| udp.offer(&hub, p, "room")).collect();
        assert_eq!(offers[0]["addrs"], json!(["127.0.0.1:0", "[::1]:0"]));
        let keyed = |o: &Value| {
            let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
            (o["session"].as_u64().unwrap() as u32, seal::key(&raw))
        };
        let (ids, keys): (Vec<u32>, Vec<LessSafeKey>) = offers.iter().map(keyed).unzip();
        let socks = [std::net::UdpSocket::bind("127.0.0.1:0").unwrap(), std::net::UdpSocket::bind("127.0.0.1:0").unwrap()];
        for s in &socks {
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        }
        let to = format!("127.0.0.1:{port}");
        for s in &socks {
            s.connect(&to).unwrap();
        }
        socks[1].send(&seal::seal(&keys[1], TO_SFU, ids[1], 1, &[1, 0, 0, 0, 0, 0, 0, 0], b"hi")).unwrap();
        answer_ping(&socks[1], &keys[1], ids[1], 2);
        tokio::time::sleep(Duration::from_millis(100)).await;
        socks[0].send(&seal::seal(&keys[0], TO_SFU, ids[0], 1, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus")).unwrap();
        let mut buf = [0u8; 2048];
        let n = socks[1].recv(&mut buf).map(|n| buf[..n].to_vec()).unwrap();
        let got = seal::open(&keys[1], FROM_SFU, &n, 12, &mut Replay::default()).unwrap();
        assert_eq!((&got.0[4..], got.1.as_slice()), (&[1u8, 0, 0, 0, 0, 0, 0, 0][..], &b"opus"[..]));
        assert_eq!(u32::from_be_bytes(got.0[..4].try_into().unwrap()), hub.senders("room")["a"]);
        hub.drop_peer("a");
        assert_eq!(udp.sessions.lock().unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn doctor_verifies_the_offered_media_path_without_a_microphone() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let addr = udp.sock.local_addr().unwrap();
        tokio::spawn(udp.clone().serve());
        let mut offer: gryt_core::sfu::AudioUdp = serde_json::from_value(udp.offer(&hub, "probe", "room")).unwrap();
        offer.addrs = vec![format!("127.0.0.1:{}", addr.port())];
        assert!(gryt_core::sfu::probe_audio(&offer).await);
        let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        offer.addrs = vec![silent.local_addr().unwrap().to_string()];
        assert!(!gryt_core::sfu::probe_audio(&offer).await);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_keep_alive_is_answered_with_an_empty_packet_once_the_address_is_proven() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let port = udp.sock.local_addr().unwrap().port();
        tokio::spawn(udp.clone().serve());
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        sock.connect(("127.0.0.1", port)).unwrap();
        sock.send(&seal::seal(&key, TO_SFU, id, 1, &[0; 8], &[])).unwrap();
        answer_ping(&sock, &key, id, 2);
        sock.send(&seal::seal(&key, TO_SFU, id, 3, &[0; 8], &[])).unwrap();
        let mut buf = [0u8; 2048];
        let n = sock.recv(&mut buf).map(|n| buf[..n].to_vec()).unwrap();
        let got = seal::open(&key, FROM_SFU, &n, 12, &mut Replay::default()).unwrap();
        assert_eq!((got.0.as_slice(), got.1.as_slice()), (&[0u8; 12][..], &[][..]));
    }

    struct Count(Arc<Mutex<usize>>);
    impl Out for Count {
        fn send(&self, _: &[u8]) {
            *self.0.lock().unwrap() += 1;
        }
    }

    #[tokio::test]
    async fn only_a_genuine_newest_packet_moves_the_session_and_a_keep_alive_goes_nowhere() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let heard = Arc::new(Mutex::new(0));
        hub.join("room", "b", Box::new(Count(heard.clone())), None);
        let (old, new): (SocketAddr, SocketAddr) = ("127.0.0.1:40001".parse().unwrap(), "127.0.0.1:40002".parse().unwrap());
        let keep_alive = |c: u32| seal::seal(&key, TO_SFU, id, c, &[0; 8], &[]);
        let addr = || udp.sessions.lock().unwrap()[&id].live.lock().unwrap().addr;
        let now = Instant::now();

        let pending = || {
            let s = udp.sessions.lock().unwrap()[&id].clone();
            let l = s.live.lock().unwrap();
            l.pending.map(|at| (at, *l.nonces.last().unwrap()))
        };
        let pong = |c: u32, n: u32| seal::seal(&key, TO_SFU, id, c, &[1, PROBE_FLAG, 0, 0, 0, 0, 0, 0], &[[PROBE_PONG].as_slice(), &n.to_be_bytes(), &[0, 0]].concat());
        let opus = |c: u32| seal::seal(&key, TO_SFU, id, c, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus");

        udp.receive(&keep_alive(5), old, now);
        let (at, first) = pending().unwrap();
        assert_eq!((addr(), at, *heard.lock().unwrap()), (None, old, 0), "the first address went unproven");
        let t = now + Duration::from_millis(300);
        udp.receive(&pong(6, first), old, t);
        assert_eq!(addr(), Some(old));
        udp.receive(&keep_alive(6), new, t);
        let mut forged = keep_alive(7);
        forged[9] ^= 1;
        udp.receive(&forged, new, t);
        udp.receive(&seal::seal(&seal::key(&[9; 32]), TO_SFU, id, 8, &[0; 8], &[]), new, t);
        udp.receive(&keep_alive(3), new, t);
        assert_eq!((addr(), pending()), (Some(old), None), "a replay, a forgery, another key or a late counter moved the session");
        udp.receive(&keep_alive(7), new, t);
        let (at, nonce) = pending().unwrap();
        assert_eq!((addr(), at), (Some(old), new), "moved before the new address answered");
        udp.receive(&keep_alive(8), new, t + Duration::from_millis(100));
        assert_eq!(pending().unwrap().1, nonce, "challenged twice inside 250 ms");
        for c in 9..9 + PONG_RATE as u32 {
            udp.receive(&pong(c, nonce ^ 1), new, t);
        }
        udp.receive(&pong(100, nonce), new, t);
        assert_eq!(addr(), Some(old), "a wrong pong, or one past the pong rate, moved the session");
        let (soon, before) = (t + Duration::from_millis(100), *heard.lock().unwrap());
        udp.receive(&pong(101, nonce), new, soon);
        assert_eq!((addr(), pending(), *heard.lock().unwrap()), (Some(new), None, before), "the answering pong goes no further");
        udp.receive(&opus(102), new, soon);
        assert_eq!(*heard.lock().unwrap(), before + 1);

        let later = soon + ADDR_TTL + Duration::from_secs(1);
        udp.receive(&opus(103), new, later);
        assert_eq!(pending().map(|p| p.0), Some(new), "an address quiet past its TTL wasn't proven again");
    }

    #[tokio::test]
    async fn a_slow_pong_still_proves_the_address_after_a_second_ping() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let (at, elsewhere): (SocketAddr, SocketAddr) = ("127.0.0.1:40004".parse().unwrap(), "127.0.0.1:40005".parse().unwrap());
        let session = || udp.sessions.lock().unwrap()[&id].clone();
        let nonces = || session().live.lock().unwrap().nonces.clone();
        let opus = |c: u32| seal::seal(&key, TO_SFU, id, c, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus");
        let pong = |c: u32, n: u32| seal::seal(&key, TO_SFU, id, c, &[1, PROBE_FLAG, 0, 0, 0, 0, 0, 0], &[[PROBE_PONG].as_slice(), &n.to_be_bytes(), &[0, 0]].concat());
        let now = Instant::now();
        let ms = |n: u64| now + Duration::from_millis(n);

        for c in 1..=50 {
            udp.receive(&opus(c), at, ms(20 * u64::from(c)));
        }
        let first = nonces();
        assert_eq!(first.len(), 1, "a talking user's audio replaced the challenge inside 2 s");
        udp.receive(&opus(51), at, ms(2100));
        assert_eq!(nonces().len(), 2);
        udp.receive(&pong(52, first[0]), at, ms(2200));
        assert_eq!(session().live.lock().unwrap().addr, Some(at), "a pong to the first ping was refused after the second");

        udp.receive(&opus(53), elsewhere, ms(2400));
        let gone = nonces();
        assert_eq!(gone.len(), 1, "another address didn't start over");
        for (i, c) in (54..58).enumerate() {
            udp.receive(&opus(c), elsewhere, ms(2400 + 2100 * (i as u64 + 1)));
        }
        assert_eq!(nonces().len(), NONCES_KEPT);
        udp.receive(&pong(58, gone[0]), elsewhere, ms(11_000));
        assert_eq!(session().live.lock().unwrap().addr, Some(at), "a nonce past the last few still proved the address");
    }

    #[tokio::test]
    async fn a_lost_ping_is_sent_again_with_the_same_nonce_and_only_to_its_address() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let (a, b): (SocketAddr, SocketAddr) = ("127.0.0.1:40006".parse().unwrap(), "127.0.0.1:40007".parse().unwrap());
        let session = || udp.sessions.lock().unwrap()[&id].clone();
        let (nonces, pings) = (|| session().live.lock().unwrap().nonces.clone(), || session().live.lock().unwrap().out);
        let opus = |c: u32| seal::seal(&key, TO_SFU, id, c, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus");
        let pong = |c: u32, n: u32| seal::seal(&key, TO_SFU, id, c, &[1, PROBE_FLAG, 0, 0, 0, 0, 0, 0], &[[PROBE_PONG].as_slice(), &n.to_be_bytes(), &[0, 0]].concat());
        let now = Instant::now();
        let ms = |n: u64| now + Duration::from_millis(n);

        for c in 1..=14 {
            udp.receive(&opus(c), a, ms(20 * u64::from(c)));
        }
        assert_eq!((pings(), nonces().len()), (2, 1), "a lost first ping wasn't sent again within 250 ms, with the same nonce");
        let sent_to_a = nonces()[0];
        udp.receive(&opus(15), b, ms(600));
        udp.receive(&pong(16, sent_to_a), b, ms(700));
        assert_eq!(session().live.lock().unwrap().addr, None, "a nonce sent to one address proved another");
    }

    #[tokio::test]
    async fn video_follows_only_to_the_ip_its_audio_is_at() {
        let (audio, video) = (Arc::new(Hub::new(crate::hub::AUDIO)), Arc::new(Hub::new(crate::hub::VIDEO)));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let ids: Vec<u32> = [&audio, &video].iter().map(|h| udp.offer(h, "a", "room")["session"].as_u64().unwrap() as u32).collect();
        let session = |i: usize| udp.sessions.lock().unwrap()[&ids[i]].clone();
        let now = Instant::now();
        session(1).live.lock().unwrap().prove("10.0.0.2:6".parse().unwrap(), now);
        let none = (vec![], vec![]);
        udp.follow(&session(1), "10.0.0.1:9".parse().unwrap(), &none, now);
        assert_eq!(session(1).live.lock().unwrap().addr, Some("10.0.0.2:6".parse().unwrap()), "followed audio that has no proven address");
        session(0).live.lock().unwrap().prove("10.0.0.1:5".parse().unwrap(), now);
        udp.follow(&session(1), "10.0.0.9:7".parse().unwrap(), &none, now);
        assert_eq!(session(1).live.lock().unwrap().addr, Some("10.0.0.2:6".parse().unwrap()));
        udp.follow(&session(1), "10.0.0.1:9".parse().unwrap(), &none, now + ADDR_TTL * 2);
        assert_eq!(session(1).live.lock().unwrap().addr, Some("10.0.0.2:6".parse().unwrap()), "followed audio whose address had expired");
        udp.follow(&session(1), "10.0.0.1:9".parse().unwrap(), &none, now);
        assert_eq!(session(1).live.lock().unwrap().addr, Some("10.0.0.1:9".parse().unwrap()));
    }

    #[tokio::test]
    async fn a_datagram_the_socket_refuses_is_counted() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let s = udp.sessions.lock().unwrap()[&(o["session"].as_u64().unwrap() as u32)].clone();
        let dropped = || crate::metrics::UDP_SEND_DROPPED.load(std::sync::atomic::Ordering::Relaxed);
        let before = dropped();
        s.send_to("[::1]:40008".parse().unwrap(), &[0; 13]);
        for _ in 0..100 {
            if dropped() > before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(dropped() > before, "an IPv6 send from an IPv4 socket failed without being counted");
    }

    #[test]
    fn a_full_buffer_is_would_block_everywhere_and_enobufs_on_macos() {
        assert!(full(&std::io::ErrorKind::WouldBlock.into()));
        assert_eq!(full(&std::io::Error::from_raw_os_error(55)), cfg!(target_os = "macos"));
        assert!(!full(&std::io::ErrorKind::AddrNotAvailable.into()));
    }

    #[tokio::test]
    async fn a_full_send_buffer_queues_in_order_up_to_the_backlog_then_counts() {
        let sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let viewer = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let at = viewer.local_addr().unwrap();
        let out = Backlog::new(sock);
        out.queue.lock().unwrap().1 = true;
        let dropped = || crate::metrics::UDP_SEND_DROPPED.load(std::sync::atomic::Ordering::Relaxed);
        let before = dropped();
        for i in 0..BACKLOG as u16 + 10 {
            out.send(i.to_be_bytes().to_vec(), at);
        }
        assert_eq!(out.queue.lock().unwrap().0.len(), BACKLOG);
        assert!(dropped() - before >= 10, "the overflow past the backlog wasn't counted");
        tokio::spawn(out.clone().drain());
        let mut buf = [0u8; 16];
        for i in 0..BACKLOG as u16 {
            let n = tokio::time::timeout(Duration::from_secs(2), viewer.recv(&mut buf)).await.unwrap().unwrap();
            assert_eq!(&buf[..n], i.to_be_bytes(), "the backlog went out of order");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(*out.queue.lock().unwrap(), (VecDeque::new(), false));
        out.send(b"now".to_vec(), at);
        let n = tokio::time::timeout(Duration::from_secs(2), viewer.recv(&mut buf)).await.unwrap().unwrap();
        assert_eq!(&buf[..n], b"now");
    }

    #[tokio::test]
    async fn the_last_counter_is_used_once_then_the_session_ends() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen("127.0.0.1", 0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let at: SocketAddr = "127.0.0.1:40003".parse().unwrap();
        let spent = Arc::new(Mutex::new(vec![]));
        let s2 = spent.clone();
        let _ = udp.spent.set(Box::new(move |peer| s2.lock().unwrap().push(peer.to_string())));
        udp.receive(&seal::seal(&key, TO_SFU, id, 1, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus"), at, Instant::now());
        let s = udp.sessions.lock().unwrap()[&id].clone();
        s.live.lock().unwrap().out = u32::MAX - 1;
        s.send_to(at, &[0; 13]);
        assert_eq!((s.live.lock().unwrap().out, hub.senders("room").len(), spent.lock().unwrap().len()), (u32::MAX, 1, 0));
        s.send_to(at, &[0; 13]);
        assert_eq!(s.live.lock().unwrap().out, u32::MAX);
        assert!(hub.senders("room").is_empty() && !udp.sessions.lock().unwrap().contains_key(&id), "the spent session is still joined");
        assert_eq!(*spent.lock().unwrap(), ["a"], "the peer wasn't told to join again");
    }
}
