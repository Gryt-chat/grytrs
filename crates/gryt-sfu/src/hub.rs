//! `hub.go` and `limits.go`: fans each datagram out to everyone else in its room. The sender id
//! in front comes from the member, which came from the signalling join, never from the packet.

use std::collections::HashMap;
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
}

const SENDER_BYTES: usize = 4;
const AUDIO_HEADER: usize = 8;
const MAX_OPUS: usize = 1275;

/// `validDatagram`: the voice engine's 8-byte header, version 1 first, then one Opus packet.
fn valid_audio(b: &[u8]) -> bool {
    b.len() > AUDIO_HEADER && b.len() <= AUDIO_HEADER + MAX_OPUS && b[0] == 1
}

/// One sender at 2.5 ms frames sends 400 a second; a little over that and a short burst pass.
pub const AUDIO: Kind = Kind { header: AUDIO_HEADER, valid: valid_audio, rate: 500.0, burst: 50.0 };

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
    out: Box<dyn Out>,
    close: Option<Box<dyn Fn() + Send + Sync>>,
    rate: Mutex<Bucket>,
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
}

impl Hub {
    pub fn new(kind: Kind) -> Self {
        Hub { kind, state: Mutex::default(), changed: OnceLock::new() }
    }

    fn notify(&self, room_id: &str) {
        if let Some(f) = self.changed.get() {
            f(room_id);
        }
    }

    /// A peer already there (a reconnect) has its old session closed.
    pub fn join(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>, close: Option<Box<dyn Fn() + Send + Sync>>) -> Arc<Member> {
        let old = {
            let mut s = self.state.lock().unwrap();
            s.next_id = s.next_id.wrapping_add(1);
            let m = Arc::new(Member { id: s.next_id, peer_id: peer_id.into(), room_id: room_id.into(), out, close, rate: Mutex::default() });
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
        let left = {
            let mut s = self.state.lock().unwrap();
            let Some(room) = s.rooms.get_mut(&m.room_id) else { return };
            let left = room.get(&m.peer_id).is_some_and(|x| Arc::ptr_eq(x, m));
            if left {
                room.remove(&m.peer_id);
            }
            if room.is_empty() {
                s.rooms.remove(&m.room_id);
            }
            left
        };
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

    pub fn forward(&self, m: &Member, b: &[u8], now: Instant) {
        if !(self.kind.valid)(b) || !m.rate.lock().unwrap().allow(now, self.kind.rate, self.kind.burst) {
            return;
        }
        let mut out = Vec::with_capacity(SENDER_BYTES + b.len());
        out.extend_from_slice(&m.id.to_be_bytes());
        out.extend_from_slice(b);
        let others: Vec<Arc<Member>> = self.state.lock().unwrap().rooms.get(&m.room_id).into_iter().flat_map(|r| r.values()).filter(|o| o.id != m.id).cloned().collect();
        for o in others {
            o.out.send(&out);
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
        let (a, b) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = hub.join("r", "pa", Box::new(Rec(a.clone())), None);
        let _mb = hub.join("r", "pb", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        hub.forward(&ma, &[2, 0, 0, 0, 0, 0, 0, 0, 9], now);
        hub.forward(&ma, &[1; 8], now);
        assert_eq!(*b.lock().unwrap(), [vec![0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 9]]);
        assert!(a.lock().unwrap().is_empty());
        for _ in 0..60 {
            hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        }
        assert_eq!(b.lock().unwrap().len(), 50);
        assert_eq!(hub.senders("r").len(), 2);
        hub.drop_peer("pa");
        assert_eq!(hub.senders("r").keys().collect::<Vec<_>>(), ["pb"]);
    }
}
