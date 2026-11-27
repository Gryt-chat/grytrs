//! `udp.go`: the native engine's way in. Plain UDP, every packet sealed with a key only the
//! signalling WebSocket carried; a packet that opens with it is the proof, so there's no handshake.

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

/// An offered session that never sends a valid packet is forgotten after this.
const SESSION_TTL: Duration = Duration::from_secs(30);
/// Several keyframes' worth of pieces; the OS default holds far fewer.
const SOCKET_BUFFER: usize = 8 << 20;

#[derive(Default)]
struct Live {
    replay: Replay,
    addr: Option<SocketAddr>,
    out: u32,
    member: Option<Arc<Member>>,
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

/// Seals a forwarded packet for this receiver and sends it where its newest genuine packet came
/// from, so a phone that changes network is followed.
struct SessionOut(Weak<Session>);

impl Out for SessionOut {
    fn send(&self, b: &[u8]) {
        let Some(s) = self.0.upgrade() else { return };
        let clear = 4 + s.hub.kind.header;
        let (addr, counter) = {
            let mut l = s.live.lock().unwrap();
            l.out = l.out.wrapping_add(1);
            (l.addr, l.out)
        };
        if let Some(addr) = addr.filter(|_| b.len() >= clear) {
            let _ = s.sock.try_send_to(&seal::seal(&s.key, FROM_SFU, s.id, counter, &b[..clear], &b[clear..]), addr);
        }
    }
}

pub struct Udp {
    sock: Arc<UdpSocket>,
    hosts: Vec<String>,
    port: u16,
    sessions: Mutex<HashMap<u32, Arc<Session>>>,
}

/// Every address, both families where the host has them, as Go's `:port` binds.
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

/// `net.JoinHostPort`.
pub(crate) fn join_host_port(host: &str, port: u16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

impl Udp {
    pub fn listen(port: u16, hosts: Vec<String>) -> std::io::Result<Arc<Udp>> {
        let sock = Arc::new(UdpSocket::from_std(bind(port)?)?);
        Ok(Arc::new(Udp { sock, hosts, port, sessions: Mutex::default() }))
    }

    /// A session on `hub` for a joined peer: `{addrs, session, key}`.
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

    /// A peer's sessions that never joined; joined ones go with the hub's drop.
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

    /// Nothing is read before the tag holds except the session id.
    fn receive(self: &Arc<Self>, b: &[u8], addr: SocketAddr, now: Instant) {
        if b.len() < PREFIX + TAG {
            return;
        }
        let Some(s) = self.sessions.lock().unwrap().get(&u32::from_be_bytes([b[0], b[1], b[2], b[3]])).cloned() else { return };
        let (opened, member, echo) = {
            let mut l = s.live.lock().unwrap();
            let newest = l.replay.newest(u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
            let Some(opened) = seal::open(&s.key, TO_SFU, b, s.hub.kind.header, &mut l.replay) else { return };
            // QUIC's migration rule: a late packet from the old path doesn't pull the session back.
            if newest {
                l.addr = Some(addr);
            }
            let echo = opened.1.is_empty().then(|| {
                l.out = l.out.wrapping_add(1);
                l.out
            });
            (opened, l.member.clone(), echo)
        };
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
        // Answered so a client knows UDP gets back to it, even alone in the room.
        if let Some(counter) = echo {
            let _ = self.sock.try_send_to(&seal::seal(&s.key, FROM_SFU, s.id, counter, &vec![0; 4 + s.hub.kind.header], &[]), addr);
        }
        let mut packet = opened.0;
        packet.extend_from_slice(&opened.1);
        s.hub.forward(&m, &packet, now);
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
        assert_eq!(addr(), Some(old), "a replay, a forgery, another key or a late counter moved the session");
        udp.receive(&keep_alive(6), new, now);
        assert_eq!(addr(), Some(new));
        udp.receive(&seal::seal(&key, TO_SFU, id, 8, &[1, 0, 0, 0, 0, 0, 0, 0], b"opus"), new, now);
        assert_eq!(*heard.lock().unwrap(), 1);
    }
}
