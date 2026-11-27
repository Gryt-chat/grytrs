//! `hub.go` and `limits.go`: fans each datagram out to everyone else in its room. The sender id
//! in front comes from the member, which came from the signalling join, never from the packet.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// What a member's session can do with a forwarded datagram; a full or closed one loses it.
pub trait Out: Send + Sync {
    fn send(&self, b: &[u8]);
}

/// What a hub carries: the clear header's length, what counts as a packet, and how fast one may come.
pub struct Kind {
    pub header: usize,
    pub valid: fn(&[u8]) -> bool,
    pub rate: f64,
    pub burst: f64,
    /// Video's: version 3 datagrams are requests to the SFU, not pieces to fan out.
    pub controls: bool,
}

const SENDER_BYTES: usize = 4;
const AUDIO_HEADER: usize = 8;
const MAX_OPUS: usize = 1275;

/// `validDatagram`: the voice engine's 8-byte header, version 1 first, then one Opus packet.
fn valid_audio(b: &[u8]) -> bool {
    b.len() > AUDIO_HEADER && b.len() <= AUDIO_HEADER + MAX_OPUS && b[0] == 1
}

/// One sender at 2.5 ms frames sends 400 a second; a little over that and a short burst pass.
pub const AUDIO: Kind = Kind { header: AUDIO_HEADER, valid: valid_audio, rate: 500.0, burst: 50.0, controls: false };
/// About 105 Mbit/s of video, with room for one whole keyframe at once.
pub const VIDEO: Kind = Kind { header: crate::video::HEADER, valid: crate::video::valid, rate: 12000.0, burst: crate::video::MAX_PIECES as f64, controls: true };

#[derive(Default)]
struct Bucket {
    tokens: f64,
    last: Option<Instant>,
}

impl Bucket {
    fn allow(&mut self, now: Instant, rate: f64, burst: f64) -> bool {
        self.tokens = match self.last {
            None => burst,
            Some(last) => (self.tokens + now.saturating_duration_since(last).as_secs_f64() * rate).min(burst),
        };
        self.last = Some(now);
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }
}

pub struct Member {
    pub id: u32,
    pub peer_id: String,
    pub room_id: String,
    /// Spoken for by the Gryt server; virtual members don't hear each other, or a bridge would echo.
    is_virtual: bool,
    out: Box<dyn Out>,
    close: Option<Box<dyn Fn() + Send + Sync>>,
    /// Its room's server, once the room's owner is known.
    bytes: OnceLock<Arc<crate::metrics::Bytes>>,
    pub(crate) st: Mutex<MemberState>,
}

#[derive(Default)]
pub(crate) struct MemberState {
    rate: Bucket,
    /// A video sender's kept pieces, made on its first piece or first request about it.
    pub(crate) video: Option<Box<crate::video::Kept>>,
    /// The top temporal layer this viewer takes, by sender id and track; no entry means all.
    pub(crate) wants: HashMap<u32, HashMap<u8, u8>>,
}

impl Member {
    /// `ForRoom`: an unresolved room counts under "unknown" and is asked again next time.
    fn counters(&self, hub: &Hub) -> Arc<crate::metrics::Bytes> {
        if let Some(b) = self.bytes.get() {
            return b.clone();
        }
        match hub.server_of.get().and_then(|f| f(&self.room_id)) {
            Some(server) => self.bytes.get_or_init(|| crate::metrics::for_server(&server)).clone(),
            None => crate::metrics::for_server("unknown"),
        }
    }

    pub(crate) fn send(&self, b: &[u8]) {
        self.out.send(b);
    }
}

#[derive(Default)]
struct State {
    rooms: HashMap<String, HashMap<String, Arc<Member>>>,
    next_id: u32,
}

pub struct Hub {
    pub kind: Kind,
    state: Mutex<State>,
    /// Told a room's member list moved, outside the lock.
    pub changed: OnceLock<Box<dyn Fn(&str) + Send + Sync>>,
    /// A room's server, for counting its bytes.
    pub server_of: OnceLock<Box<dyn Fn(&str) -> Option<String> + Send + Sync>>,
}

impl Hub {
    pub fn new(kind: Kind) -> Self {
        Hub { kind, state: Mutex::default(), changed: OnceLock::new(), server_of: OnceLock::new() }
    }

    fn notify(&self, room_id: &str) {
        if let Some(f) = self.changed.get() {
            f(room_id);
        }
    }

    /// A peer already there (a reconnect) has its old session closed.
    pub fn join(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>, close: Option<Box<dyn Fn() + Send + Sync>>) -> Arc<Member> {
        self.join_as(room_id, peer_id, out, close, false)
    }

    /// `JoinVirtual`: out gets the clients' datagrams, never another virtual member's.
    pub fn join_virtual(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>) -> Arc<Member> {
        self.join_as(room_id, peer_id, out, None, true)
    }

    fn join_as(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>, close: Option<Box<dyn Fn() + Send + Sync>>, is_virtual: bool) -> Arc<Member> {
        let old = {
            let mut s = self.state.lock().unwrap();
            s.next_id = s.next_id.wrapping_add(1);
            let m = Arc::new(Member { id: s.next_id, peer_id: peer_id.into(), room_id: room_id.into(), is_virtual, out, close, bytes: OnceLock::new(), st: Mutex::default() });
            let old = s.rooms.entry(room_id.into()).or_default().insert(peer_id.into(), m.clone());
            (m, old)
        };
        if let Some(c) = old.1.as_ref().and_then(|o| o.close.as_ref()) {
            c();
        }
        self.notify(room_id);
        old.0
    }

    /// Removes m, but not a newer session that has replaced it.
    pub fn leave(&self, m: &Arc<Member>) {
        let (left, sends) = {
            let mut s = self.state.lock().unwrap();
            let Some(room) = s.rooms.get_mut(&m.room_id) else { return };
            let left = room.get(&m.peer_id).is_some_and(|x| Arc::ptr_eq(x, m));
            let mut sends = vec![];
            if left {
                room.remove(&m.peer_id);
                for o in room.values() {
                    o.st.lock().unwrap().wants.remove(&m.id);
                }
            }
            // A replaced session's id is gone too, so its demands go whether or not it was the current one.
            if self.kind.controls {
                sends = crate::video::viewer_left(room, m.id);
            }
            if room.is_empty() {
                s.rooms.remove(&m.room_id);
            }
            (left, sends)
        };
        for (to, out) in sends {
            to.send(&out);
        }
        if left {
            self.notify(&m.room_id);
        }
    }

    /// Who sends under which id in a room, by peer.
    pub fn senders(&self, room_id: &str) -> HashMap<String, u32> {
        self.state.lock().unwrap().rooms.get(room_id).map(|r| r.iter().map(|(p, m)| (p.clone(), m.id)).collect()).unwrap_or_default()
    }

    /// Closes a peer's sessions when it leaves voice over the WebSocket.
    pub fn drop_peer(&self, peer_id: &str) {
        let found: Vec<Arc<Member>> = self.state.lock().unwrap().rooms.values().filter_map(|r| r.get(peer_id).cloned()).collect();
        for m in found {
            if let Some(c) = &m.close {
                c();
            }
            self.leave(&m);
        }
    }

    pub fn forward(&self, m: &Arc<Member>, b: &[u8], now: Instant) {
        let s = self.state.lock().unwrap();
        let allow = |m: &Member| m.st.lock().unwrap().rate.allow(now, self.kind.rate, self.kind.burst);
        if self.kind.controls && b.first() == Some(&crate::video::CONTROL_VERSION) {
            if !allow(m) {
                return;
            }
            let sends = crate::video::control(s.rooms.get(&m.room_id), m, b, now);
            drop(s);
            for (to, out) in sends {
                to.send(&out);
            }
            return;
        }
        if !(self.kind.valid)(b) || !allow(m) {
            return;
        }
        let others: Vec<Arc<Member>> = s.rooms.get(&m.room_id).into_iter().flat_map(|r| r.values()).filter(|o| o.id != m.id && !(o.is_virtual && m.is_virtual) && (!self.kind.controls || crate::video::wants_piece(o, m.id, b))).cloned().collect();
        let mut out = Vec::with_capacity(SENDER_BYTES + b.len());
        out.extend_from_slice(&m.id.to_be_bytes());
        out.extend_from_slice(b);
        let out: Arc<[u8]> = out.into();
        if self.kind.controls {
            m.st.lock().unwrap().video.get_or_insert_default().keep(crate::video::piece_of(b), out.clone());
        }
        drop(s);
        let bytes = m.counters(self);
        bytes.ingress.fetch_add(b.len() as u64, Ordering::Relaxed);
        bytes.egress.fetch_add((out.len() * others.len()) as u64, Ordering::Relaxed);
        for o in others {
            o.send(&out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rec(Arc<Mutex<Vec<Vec<u8>>>>);
    impl Out for Rec {
        fn send(&self, b: &[u8]) {
            self.0.lock().unwrap().push(b.to_vec());
        }
    }

    #[test]
    fn fans_out_with_the_sender_id_and_limits_the_rate() {
        let hub = Hub::new(AUDIO);
        let _ = hub.server_of.set(Box::new(|_| Some("hub-test".into())));
        let (a, b) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = hub.join("r", "pa", Box::new(Rec(a.clone())), None);
        let _mb = hub.join("r", "pb", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        hub.forward(&ma, &[2, 0, 0, 0, 0, 0, 0, 0, 9], now);
        hub.forward(&ma, &[1; 8], now);
        assert_eq!(*b.lock().unwrap(), [vec![0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 9]]);
        assert!(a.lock().unwrap().is_empty());
        let bytes = crate::metrics::for_server("hub-test");
        assert_eq!((bytes.ingress.load(Ordering::Relaxed), bytes.egress.load(Ordering::Relaxed)), (9, 13));
        for _ in 0..60 {
            hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        }
        assert_eq!(b.lock().unwrap().len(), 50);
        assert_eq!(hub.senders("r").len(), 2);
        hub.drop_peer("pa");
        assert_eq!(hub.senders("r").keys().collect::<Vec<_>>(), ["pb"]);
    }

    #[test]
    fn virtual_members_do_not_hear_each_other() {
        let hub = Hub::new(AUDIO);
        let (a, v) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = hub.join("r", "pa", Box::new(Rec(a.clone())), None);
        let v1 = hub.join_virtual("r", "virtual:1", Box::new(Rec(v.clone())));
        let _v2 = hub.join_virtual("r", "virtual:2", Box::new(Rec(v.clone())));
        let now = Instant::now();
        hub.forward(&v1, &[1, 0, 0, 0, 0, 0, 0, 0, 7], now);
        hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        assert_eq!(a.lock().unwrap().len(), 1);
        assert_eq!(v.lock().unwrap().iter().map(|b| b[12]).collect::<Vec<_>>(), [9, 9]);
    }
}
