use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use base64::Engine;
use ring::aead::LessSafeKey;
use serde_json::{Value, json};
use tokio::net::UdpSocket;

use crate::hub::{Hub, Member, Out};
use crate::seal::{self, FROM_SFU, PREFIX, Replay, TAG, TO_SFU};

const SESSION_TTL: Duration = Duration::from_secs(30);
const SOCKET_BUFFER: usize = 8 << 20;
const CHALLENGE_GAP: Duration = Duration::from_millis(250);
// The voice engine's round-trip probe: flag 2 on the header, then ping 1 and a nonce, or pong 2, the nonce and a u16.
const PROBE_FLAG: u8 = 2;
const PROBE_PING: u8 = 1;
const PROBE_PONG: u8 = 2;

#[derive(Default)]
struct Live {
    replay: Replay,
    addr: Option<SocketAddr>,
    out: u32,
    member: Option<Arc<Member>>,
    pending: Option<(SocketAddr, u32)>,
    challenged: Option<Instant>,
}

impl Live {
    fn next(&mut self) -> Option<u32> {
        self.out = self.out.checked_add(1)?;
        Some(self.out)
    }
}

struct Session {
    id: u32,
    key: LessSafeKey,
    peer_id: String,
    room_id: String,
    created: Instant,
    hub: Arc<Hub>,
    sock: Arc<UdpSocket>,
    live: Mutex<Live>,
}

struct SessionOut(Weak<Session>);

impl Out for SessionOut {
    fn send(&self, b: &[u8]) {
        let Some(s) = self.0.upgrade() else { return };
        let addr = s.live.lock().unwrap().addr;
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
            Some(counter) => drop(self.sock.try_send_to(&seal::seal(&self.key, FROM_SFU, self.id, counter, &b[..clear], &b[clear..]), addr)),
            None => member.into_iter().for_each(|m| self.hub.end(&m)),
        }
    }
}

pub struct Udp {
    sock: Arc<UdpSocket>,
    hosts: Vec<String>,
    port: u16,
    sessions: Mutex<HashMap<u32, Arc<Session>>>,
}

pub(crate) fn bind(port: u16) -> std::io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Socket, Type};
    let v6 = Socket::new(Domain::IPV6, Type::DGRAM, None).and_then(|s| {
        s.set_only_v6(false)?;
        s.bind(&SocketAddr::from(([0u16; 8], port)).into())?;
        Ok(s)
    });
    let s = match v6 {
        Ok(s) => s,
        Err(_) => {
            let s = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
            s.bind(&SocketAddr::from(([0u8; 4], port)).into())?;
            s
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
    pub fn listen(port: u16, hosts: Vec<String>) -> std::io::Result<Arc<Udp>> {
        let sock = Arc::new(UdpSocket::from_std(bind(port)?)?);
        Ok(Arc::new(Udp { sock, hosts, port, sessions: Mutex::default() }))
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
        let s = Session { id, key: seal::key(&raw), peer_id: peer_id.into(), room_id: room_id.into(), created: now, hub: hub.clone(), sock: self.sock.clone(), live: Mutex::default() };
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
                Err(e) => return eprintln!("❌ Native audio UDP stopped: {e}"),
            }
        }
    }

    fn receive(self: &Arc<Self>, b: &[u8], addr: SocketAddr, now: Instant) {
        if b.len() < PREFIX + TAG {
            return;
        }
        let Some(s) = self.sessions.lock().unwrap().get(&u32::from_be_bytes([b[0], b[1], b[2], b[3]])).cloned() else { return };
        let (opened, member, moved) = {
            let mut l = s.live.lock().unwrap();
            let newest = l.replay.newest(u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
            let Some(opened) = seal::open(&s.key, TO_SFU, b, s.hub.kind.header, &mut l.replay) else { return };
            // QUIC's migration rule: a late packet from the old path doesn't pull the session back.
            let moved = newest && l.addr.is_some_and(|a| a != addr);
            l.addr.get_or_insert(addr);
            (opened, l.member.clone(), moved)
        };
        if moved && self.follow(&s, addr, &opened, now) {
            return;
        }
        let m = member.unwrap_or_else(|| {
            let (udp, id) = (Arc::downgrade(self), s.id);
            let close = move || {
                if let Some(u) = udp.upgrade() {
                    u.sessions.lock().unwrap().remove(&id);
                }
            };
            let m = s.hub.join(&s.room_id, &s.peer_id, Box::new(SessionOut(Arc::downgrade(&s))), Some(Box::new(close)));
            s.live.lock().unwrap().member = Some(m.clone());
            m
        });
        if opened.1.is_empty() {
            s.send_to(addr, &vec![0; 4 + s.hub.kind.header]);
        }
        let mut packet = opened.0;
        packet.extend_from_slice(&opened.1);
        s.hub.forward(&m, &packet, now);
    }

    // Audio moves on a pong to our ping, which goes no further; video has no ping, so it follows its audio's IP.
    fn follow(&self, s: &Session, addr: SocketAddr, (clear, secret): &(Vec<u8>, Vec<u8>), now: Instant) -> bool {
        if s.hub.kind.controls {
            if self.audio_at(&s.peer_id, addr) {
                s.live.lock().unwrap().addr = Some(addr);
            }
            return false;
        }
        let nonce = {
            let mut l = s.live.lock().unwrap();
            if let Some((at, nonce)) = l.pending
                && at == addr
                && clear[1] & PROBE_FLAG != 0
                && secret.len() == 7
                && secret[0] == PROBE_PONG
                && secret[1..5] == nonce.to_be_bytes()
            {
                (l.addr, l.pending) = (Some(addr), None);
                return true;
            }
            if l.challenged.is_some_and(|at| now.saturating_duration_since(at) < CHALLENGE_GAP) {
                return false;
            }
            let nonce = rand_core::RngCore::next_u32(&mut rand_core::OsRng);
            (l.pending, l.challenged) = (Some((addr, nonce)), Some(now));
            nonce
        };
        let mut ping = vec![0u8; 4 + s.hub.kind.header + 5];
        ping[4..6].copy_from_slice(&[1, PROBE_FLAG]);
        ping[4 + s.hub.kind.header] = PROBE_PING;
        ping[5 + s.hub.kind.header..].copy_from_slice(&nonce.to_be_bytes());
        s.send_to(addr, &ping);
        false
    }

    fn audio_at(&self, peer_id: &str, addr: SocketAddr) -> bool {
        let audio: Vec<Arc<Session>> = self.sessions.lock().unwrap().values().filter(|s| s.peer_id == peer_id && !s.hub.kind.controls).cloned().collect();
        audio.iter().any(|s| s.live.lock().unwrap().addr.is_some_and(|a| a.ip() == addr.ip()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_sealed_packet_joins_and_reaches_the_other_session() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen(0, vec!["127.0.0.1".into(), "::1".into()]).unwrap();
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
        socks[1].send_to(&seal::seal(&keys[1], TO_SFU, ids[1], 1, &[1, 0, 0, 0, 0, 0, 0, 0], b"hi"), &to).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        socks[0].send_to(&seal::seal(&keys[0], TO_SFU, ids[0], 1, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus"), &to).unwrap();
        let mut buf = [0u8; 2048];
        let n = tokio::task::spawn_blocking(move || socks[1].recv(&mut buf).map(|n| buf[..n].to_vec())).await.unwrap().unwrap();
        let got = seal::open(&keys[1], FROM_SFU, &n, 12, &mut Replay::default()).unwrap();
        assert_eq!((&got.0[4..], got.1.as_slice()), (&[1u8, 0, 0, 0, 0, 0, 0, 0][..], &b"opus"[..]));
        assert_eq!(u32::from_be_bytes(got.0[..4].try_into().unwrap()), hub.senders("room")["a"]);
        hub.drop_peer("a");
        assert_eq!(udp.sessions.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_keep_alive_is_answered_with_an_empty_packet() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen(0, vec!["127.0.0.1".into()]).unwrap();
        let port = udp.sock.local_addr().unwrap().port();
        tokio::spawn(udp.clone().serve());
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        sock.send_to(&seal::seal(&key, TO_SFU, id, 1, &[0; 8], &[]), ("127.0.0.1", port)).unwrap();
        let mut buf = [0u8; 2048];
        let n = tokio::task::spawn_blocking(move || sock.recv(&mut buf).map(|n| buf[..n].to_vec())).await.unwrap().unwrap();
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
        let udp = Udp::listen(0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let heard = Arc::new(Mutex::new(0));
        hub.join("room", "b", Box::new(Count(heard.clone())), None);
        let (old, new): (SocketAddr, SocketAddr) = ("127.0.0.1:40001".parse().unwrap(), "127.0.0.1:40002".parse().unwrap());
        let keep_alive = |c: u32| seal::seal(&key, TO_SFU, id, c, &[0; 8], &[]);
        let addr = || udp.sessions.lock().unwrap()[&id].live.lock().unwrap().addr;
        let now = Instant::now();

        udp.receive(&keep_alive(5), old, now);
        assert_eq!((addr(), *heard.lock().unwrap()), (Some(old), 0));
        udp.receive(&keep_alive(5), new, now);
        let mut forged = keep_alive(6);
        forged[9] ^= 1;
        udp.receive(&forged, new, now);
        udp.receive(&seal::seal(&seal::key(&[9; 32]), TO_SFU, id, 7, &[0; 8], &[]), new, now);
        udp.receive(&keep_alive(3), new, now);
        let pending = || udp.sessions.lock().unwrap()[&id].live.lock().unwrap().pending;
        assert_eq!((addr(), pending()), (Some(old), None), "a replay, a forgery, another key or a late counter moved the session");
        udp.receive(&keep_alive(6), new, now);
        let (at, nonce) = pending().unwrap();
        assert_eq!((addr(), at), (Some(old), new), "moved before the new address answered");
        udp.receive(&keep_alive(7), new, now + Duration::from_millis(100));
        assert_eq!(pending().unwrap().1, nonce, "challenged twice inside 250 ms");
        let pong = |c: u32, n: u32| seal::seal(&key, TO_SFU, id, c, &[1, PROBE_FLAG, 0, 0, 0, 0, 0, 0], &[[PROBE_PONG].as_slice(), &n.to_be_bytes(), &[0, 0]].concat());
        udp.receive(&pong(8, nonce ^ 1), new, now);
        assert_eq!(addr(), Some(old), "a pong to another nonce moved the session");
        udp.receive(&pong(9, nonce), new, now);
        assert_eq!((addr(), pending(), *heard.lock().unwrap()), (Some(new), None, 1), "the answering pong goes no further");
        udp.receive(&seal::seal(&key, TO_SFU, id, 10, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus"), new, now);
        assert_eq!(*heard.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn video_follows_only_to_the_ip_its_audio_is_at() {
        let (audio, video) = (Arc::new(Hub::new(crate::hub::AUDIO)), Arc::new(Hub::new(crate::hub::VIDEO)));
        let udp = Udp::listen(0, vec!["127.0.0.1".into()]).unwrap();
        let ids: Vec<u32> = [&audio, &video].iter().map(|h| udp.offer(h, "a", "room")["session"].as_u64().unwrap() as u32).collect();
        let session = |i: usize| udp.sessions.lock().unwrap()[&ids[i]].clone();
        session(0).live.lock().unwrap().addr = Some("10.0.0.1:5".parse().unwrap());
        session(1).live.lock().unwrap().addr = Some("10.0.0.2:6".parse().unwrap());
        let none = (vec![], vec![]);
        udp.follow(&session(1), "10.0.0.9:7".parse().unwrap(), &none, Instant::now());
        assert_eq!(session(1).live.lock().unwrap().addr, Some("10.0.0.2:6".parse().unwrap()));
        udp.follow(&session(1), "10.0.0.1:9".parse().unwrap(), &none, Instant::now());
        assert_eq!(session(1).live.lock().unwrap().addr, Some("10.0.0.1:9".parse().unwrap()));
    }

    #[tokio::test]
    async fn the_last_counter_is_used_once_then_the_session_ends() {
        let hub = Arc::new(Hub::new(crate::hub::AUDIO));
        let udp = Udp::listen(0, vec!["127.0.0.1".into()]).unwrap();
        let o = udp.offer(&hub, "a", "room");
        let raw: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(o["key"].as_str().unwrap()).unwrap().try_into().unwrap();
        let (id, key) = (o["session"].as_u64().unwrap() as u32, seal::key(&raw));
        let at: SocketAddr = "127.0.0.1:40003".parse().unwrap();
        udp.receive(&seal::seal(&key, TO_SFU, id, 1, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus"), at, Instant::now());
        let s = udp.sessions.lock().unwrap()[&id].clone();
        s.live.lock().unwrap().out = u32::MAX - 1;
        s.send_to(at, &[0; 13]);
        assert_eq!((s.live.lock().unwrap().out, hub.senders("room").len()), (u32::MAX, 1));
        s.send_to(at, &[0; 13]);
        assert_eq!(s.live.lock().unwrap().out, u32::MAX);
        assert!(hub.senders("room").is_empty() && !udp.sessions.lock().unwrap().contains_key(&id), "the spent session is still joined");
    }
}
