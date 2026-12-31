use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub trait Out: Send + Sync {
    fn send(&self, b: &[u8]);
}

pub struct Kind {
    pub header: usize,
    pub valid: fn(&[u8]) -> bool,
    pub rate: f64,
    pub burst: f64,
    pub controls: bool,
}

const SENDER_BYTES: usize = 4;
const AUDIO_HEADER: usize = 8;
const MAX_OPUS: usize = 1275;

fn valid_audio(b: &[u8]) -> bool {
    b.len() > AUDIO_HEADER && b.len() <= AUDIO_HEADER + MAX_OPUS && b[0] == 1
}

// The voice engine's round-trip probe: flag 2 on the header, then ping 1 and a nonce, or pong 2, the nonce and a u16.
pub(crate) const PROBE_FLAG: u8 = 2;
pub(crate) const PROBE_PING: u8 = 1;
pub(crate) const PROBE_PONG: u8 = 2;
const PING_RATE: f64 = 10.0;
const PONG_RATE: f64 = 100.0;

pub const AUDIO: Kind = Kind { header: AUDIO_HEADER, valid: valid_audio, rate: 500.0, burst: 50.0, controls: false };
// A 4K240 share at its 119 Mbit/s floor is about 14200 pieces a second with its sound, so this leaves some 12% over.
pub const VIDEO: Kind = Kind { header: crate::video::HEADER, valid: crate::video::valid, rate: 16000.0, burst: crate::video::MAX_PIECES as f64, controls: true };

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Withheld {
    pub deaf: HashSet<String>,
    pub hidden: HashMap<String, HashSet<String>>,
    pub pending: HashSet<String>,
}

impl Withheld {
    fn holds(&self, to: &str, from: &str, audio: bool) -> bool {
        self.pending.contains(to) || self.pending.contains(from) || (audio && self.deaf.contains(to)) || self.hidden.get(to).is_some_and(|h| h.contains(from))
    }
}

#[derive(Default)]
pub(crate) struct Bucket {
    tokens: f64,
    last: Option<Instant>,
}

impl Bucket {
    pub(crate) fn allow(&mut self, now: Instant, rate: f64, burst: f64) -> bool {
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
    is_virtual: bool,
    out: Box<dyn Out>,
    close: Option<Box<dyn Fn() + Send + Sync>>,
    bytes: OnceLock<Arc<crate::metrics::Bytes>>,
    pub(crate) ceiling_bps: AtomicI64,
    pub(crate) st: Mutex<MemberState>,
}

#[derive(Default)]
pub(crate) struct MemberState {
    rate: Bucket,
    controls: Bucket,
    inputs: Bucket,
    states: Bucket,
    pings: Bucket,
    pongs: Bucket,
    pub(crate) resend_credit: usize,
    tracks: HashMap<u8, Instant>,
    refused: HashSet<u8>,
    meters: HashMap<u8, crate::video::CapMeter>,
    pub(crate) video: Option<Box<crate::video::Kept>>,
    pub(crate) wants: HashMap<u32, HashMap<u8, u8>>,
}

impl Member {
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
    pub changed: OnceLock<Box<dyn Fn(&str) + Send + Sync>>,
    pub server_of: OnceLock<Box<dyn Fn(&str) -> Option<String> + Send + Sync>>,
    pub may_send: OnceLock<Box<dyn Fn(&str, &str, &[u8]) -> bool + Send + Sync>>,
    pub admits: OnceLock<Box<dyn Fn(&str, &str) -> bool + Send + Sync>>,
    pub ceiling_bps: OnceLock<Box<dyn Fn(&str, &str) -> i64 + Send + Sync>>,
    withheld: Mutex<HashMap<String, Arc<Withheld>>>,
}

impl Hub {
    pub fn new(kind: Kind) -> Self {
        Hub { kind, state: Mutex::default(), changed: OnceLock::new(), server_of: OnceLock::new(), may_send: OnceLock::new(), admits: OnceLock::new(), ceiling_bps: OnceLock::new(), withheld: Mutex::default() }
    }

    fn notify(&self, room_id: &str) {
        if let Some(f) = self.changed.get() {
            f(room_id);
        }
    }

    pub fn join(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>, close: Option<Box<dyn Fn() + Send + Sync>>) -> Arc<Member> {
        self.join_as(room_id, peer_id, out, close, false)
    }

    pub fn admitted(&self, room_id: &str, peer_id: &str) -> bool {
        self.admits.get().is_none_or(|f| f(room_id, peer_id))
    }

    // Checked before, so a refused join replaces and announces nobody, and after, for signalling that ends in between.
    pub fn join_checked(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>, close: Option<Box<dyn Fn() + Send + Sync>>) -> Option<Arc<Member>> {
        if !self.admitted(room_id, peer_id) {
            return None;
        }
        let m = self.join(room_id, peer_id, out, close);
        if self.admitted(room_id, peer_id) {
            return Some(m);
        }
        self.end(&m);
        None
    }

    pub fn join_virtual(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>) -> Arc<Member> {
        self.join_as(room_id, peer_id, out, None, true)
    }

    fn ceiling_of(&self, room_id: &str, peer_id: &str) -> i64 {
        self.ceiling_bps.get().map_or(0, |f| f(room_id, peer_id))
    }

    fn join_as(&self, room_id: &str, peer_id: &str, out: Box<dyn Out>, close: Option<Box<dyn Fn() + Send + Sync>>, is_virtual: bool) -> Arc<Member> {
        let ceiling_bps = AtomicI64::new(if is_virtual { 0 } else { self.ceiling_of(room_id, peer_id) });
        let (old, sends) = {
            let mut s = self.state.lock().unwrap();
            s.next_id = s.next_id.wrapping_add(1);
            let m = Arc::new(Member { id: s.next_id, peer_id: peer_id.into(), room_id: room_id.into(), is_virtual, out, close, bytes: OnceLock::new(), ceiling_bps, st: Mutex::default() });
            let room = s.rooms.entry(room_id.into()).or_default();
            let old = room.insert(peer_id.into(), m.clone());
            let mut sends = vec![];
            if let Some(previous) = &old {
                for viewer in room.values() {
                    viewer.st.lock().unwrap().wants.remove(&previous.id);
                }
                // A replaced UDP member never reaches leave(), so its demands go here.
                if self.kind.controls {
                    sends = crate::video::viewer_left(room, previous.id);
                }
            }
            ((m, old), sends)
        };
        for (to, out) in sends {
            to.send(&out);
        }
        if let Some(c) = old.1.as_ref().and_then(|o| o.close.as_ref()) {
            c();
        }
        self.notify(room_id);
        old.0
    }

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

    pub fn senders(&self, room_id: &str) -> HashMap<String, u32> {
        self.state.lock().unwrap().rooms.get(room_id).map(|r| r.iter().map(|(p, m)| (p.clone(), m.id)).collect()).unwrap_or_default()
    }

    pub fn holds(&self, peer_id: &str) -> bool {
        self.state.lock().unwrap().rooms.values().any(|r| r.contains_key(peer_id))
    }

    pub fn active_tracks(&self, now: Instant, within: Duration) -> usize {
        let s = self.state.lock().unwrap();
        s.rooms.values().flat_map(|r| r.values()).map(|m| m.st.lock().unwrap().tracks.values().filter(|at| now.saturating_duration_since(**at) <= within).count()).sum()
    }

    pub fn drop_peer(&self, peer_id: &str) {
        let found: Vec<Arc<Member>> = self.state.lock().unwrap().rooms.values().filter_map(|r| r.get(peer_id).cloned()).collect();
        for m in found {
            self.end(&m);
        }
    }

    pub fn end(&self, m: &Arc<Member>) {
        if let Some(c) = &m.close {
            c();
        }
        self.leave(m);
    }

    pub fn set_withheld(&self, room_id: &str, w: Withheld) {
        let mut all = self.withheld.lock().unwrap();
        if w == Withheld::default() {
            all.remove(room_id);
        } else {
            all.insert(room_id.into(), Arc::new(w));
        }
    }

    fn withheld_in(&self, room_id: &str) -> Option<Arc<Withheld>> {
        self.withheld.lock().unwrap().get(room_id).cloned()
    }

    pub fn refresh_ceilings(&self, room_id: &str) {
        let members: Vec<Arc<Member>> = self.state.lock().unwrap().rooms.get(room_id).into_iter().flat_map(|r| r.values()).filter(|m| !m.is_virtual).cloned().collect();
        for m in members {
            m.ceiling_bps.store(self.ceiling_of(&m.room_id, &m.peer_id), Ordering::Relaxed);
        }
    }

    fn held_to_ceiling(&self, m: &Arc<Member>, track: u8, n: usize, now: Instant) -> bool {
        let max = m.ceiling_bps.load(Ordering::Relaxed);
        let (paused, resume) = {
            let mut st = m.st.lock().unwrap();
            let meter = st.meters.entry(track).or_default();
            let (paused, started) = meter.add(now, n, max);
            if started {
                meter.resume_keyframe = true;
                crate::metrics::TRACKS_REFUSED.fetch_add(1, Ordering::Relaxed);
                log!("⏸️  Pausing video track {track} from {} for {:?}: over 1.5x its server's ceiling of {} kbps for {:?}", m.peer_id, crate::video::CAP_PAUSE_FOR, max / 1000, crate::video::CAP_OVER_FOR);
            }
            (paused, !paused && std::mem::take(&mut meter.resume_keyframe))
        };
        if resume {
            m.send(&crate::video::keyframe_request(m.id, track));
        }
        paused
    }

    fn forward_input(&self, m: &Arc<Member>, b: &[u8], now: Instant) {
        use crate::video::{INPUT_BURST, INPUT_RATE, input_reach};
        let Some(reach) = input_reach(b) else { return };
        if !m.st.lock().unwrap().inputs.allow(now, INPUT_RATE, INPUT_BURST) {
            return;
        }
        if b[1] == crate::video::INPUT_STATE {
            let shares = self.may_send.get().is_none_or(|f| f(&m.room_id, &m.peer_id, b));
            if !shares || !m.st.lock().unwrap().states.allow(now, 10.0, 10.0) {
                return;
            }
        }
        let w = self.withheld_in(&m.room_id);
        let others: Vec<Arc<Member>> = {
            let s = self.state.lock().unwrap();
            let Some(room) = s.rooms.get(&m.room_id) else { return };
            let holds = |to: &Member, from: &Member| w.as_ref().is_some_and(|w| w.holds(&to.peer_id, &from.peer_id, false));
            // Whose page a cursor or a click is for. Someone kept from that page neither sends nor sees them.
            let page = room.values().find(|o| b[4..8] == o.id.to_be_bytes());
            if page.is_some_and(|p| holds(m, p)) {
                return;
            }
            room.values().filter(|o| o.id != m.id && !o.is_virtual && reach.is_none_or(|to| to == o.id) && !holds(o, m) && !page.is_some_and(|p| holds(o, p))).cloned().collect()
        };
        let out = [&m.id.to_be_bytes(), b].concat();
        let bytes = m.counters(self);
        bytes.ingress.fetch_add(b.len() as u64, Ordering::Relaxed);
        bytes.egress.fetch_add((out.len() * others.len()) as u64, Ordering::Relaxed);
        for o in others {
            o.send(&out);
        }
    }

    pub fn forward(&self, m: &Arc<Member>, b: &[u8], now: Instant) {
        if self.kind.controls && b.first() == Some(&crate::video::CONTROL_VERSION) {
            let s = self.state.lock().unwrap();
            if !m.st.lock().unwrap().controls.allow(now, crate::video::CONTROL_RATE, crate::video::CONTROL_BURST) {
                return;
            }
            let w = self.withheld_in(&m.room_id);
            let sends = crate::video::control(s.rooms.get(&m.room_id), m, b, now, |sender, audio| w.as_ref().is_some_and(|w| w.holds(&m.peer_id, &sender.peer_id, audio)));
            let resent = (b.get(1) == Some(&crate::video::RESEND)).then(|| s.rooms.get(&m.room_id)?.values().find(|o| b.get(4..8) == Some(&o.id.to_be_bytes())).cloned()).flatten();
            drop(s);
            // A request carries its track at b[2], as a piece does, so the share gate reads it the same way.
            if resent.is_some_and(|o| !o.is_virtual && self.may_send.get().is_some_and(|f| !f(&o.room_id, &o.peer_id, b))) {
                return;
            }
            for (to, out) in sends {
                to.send(&out);
            }
            return;
        }
        if self.kind.controls && b.first() == Some(&crate::video::INPUT_VERSION) {
            return self.forward_input(m, b, now);
        }
        if !(self.kind.valid)(b) {
            return;
        }
        let track = if self.kind.controls { b[2] } else { 0 };
        if !m.is_virtual && self.may_send.get().is_some_and(|f| !f(&m.room_id, &m.peer_id, b)) {
            if m.st.lock().unwrap().refused.insert(track) {
                crate::metrics::TRACKS_REFUSED.fetch_add(1, Ordering::Relaxed);
            }
            return;
        }
        let allowed = {
            let mut st = m.st.lock().unwrap();
            st.refused.remove(&track);
            match (!self.kind.controls && b[1] & PROBE_FLAG != 0).then(|| b[AUDIO_HEADER]) {
                Some(PROBE_PING) => st.pings.allow(now, PING_RATE, PING_RATE),
                Some(_) => st.pongs.allow(now, PONG_RATE, PONG_RATE),
                None => st.rate.allow(now, self.kind.rate, self.kind.burst),
            }
        };
        if !allowed {
            return;
        }
        // After the rate limit, so pieces it drops don't count toward the ceiling.
        if self.kind.controls && b[2] & crate::video::AUDIO_TRACK == 0 && !m.is_virtual && self.held_to_ceiling(m, b[2], b.len(), now) {
            return;
        }
        let s = self.state.lock().unwrap();
        m.st.lock().unwrap().tracks.insert(track, now);
        let others: Vec<Arc<Member>> = s.rooms.get(&m.room_id).into_iter().flat_map(|r| r.values()).filter(|o| o.id != m.id && !(o.is_virtual && m.is_virtual) && (!self.kind.controls || crate::video::wants_piece(o, m.id, b))).cloned().collect();
        let mut out = Vec::with_capacity(SENDER_BYTES + b.len());
        out.extend_from_slice(&m.id.to_be_bytes());
        out.extend_from_slice(b);
        let out: Arc<[u8]> = out.into();
        if self.kind.controls {
            m.st.lock().unwrap().video.get_or_insert_default().keep(crate::video::piece_of(b), out.clone());
        }
        drop(s);
        let audio = !self.kind.controls || b[2] & crate::video::AUDIO_TRACK != 0;
        let w = self.withheld_in(&m.room_id);
        let others: Vec<Arc<Member>> = others.into_iter().filter(|o| !w.as_ref().is_some_and(|w| w.holds(&o.peer_id, &m.peer_id, audio))).collect();
        if self.kind.controls {
            for o in &others {
                let mut st = o.st.lock().unwrap();
                st.resend_credit = (st.resend_credit + out.len()).min(crate::video::RESEND_CREDIT_MAX);
            }
        }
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
    fn peer_probes_have_their_own_small_budgets() {
        let hub = Hub::new(AUDIO);
        let b = Arc::new(Mutex::new(vec![]));
        let ma = hub.join("r", "pa", Box::new(Rec(Arc::default())), None);
        let _mb = hub.join("r", "pb", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        let probe = |kind: u8| [vec![1, PROBE_FLAG, 0, 0, 0, 0, 0, 0, kind], vec![0; if kind == PROBE_PING { 4 } else { 6 }]].concat();
        for _ in 0..30 {
            hub.forward(&ma, &probe(PROBE_PING), now);
        }
        assert_eq!(b.lock().unwrap().len(), PING_RATE as usize, "pings past their rate went out");
        for _ in 0..200 {
            hub.forward(&ma, &probe(PROBE_PONG), now);
        }
        assert_eq!(b.lock().unwrap().len(), (PING_RATE + PONG_RATE) as usize);
        for _ in 0..60 {
            hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        }
        assert_eq!(b.lock().unwrap().len(), (PING_RATE + PONG_RATE) as usize + 50, "probes used up the audio budget");
    }

    #[test]
    fn a_4k240_share_at_its_floor_fits_the_video_rate() {
        let floor_kbps = f64::from(gryt_core::stream_quality::share_kbps_floor(3840, 2160, 240));
        let pieces = (floor_kbps * 1000.0 / 8.0 / crate::video::MAX_PIECE as f64).ceil() + 240.0 + 400.0;
        let (mut bucket, start) = (Bucket::default(), Instant::now());
        let every = std::time::Duration::from_secs_f64(1.0 / pieces);
        let allowed = (0..(pieces as u32) * 3).filter(|i| bucket.allow(start + every * *i, VIDEO.rate, VIDEO.burst)).count();
        assert_eq!(allowed, (pieces as usize) * 3, "{pieces} pieces a second");
    }

    #[test]
    fn a_sender_without_speak_reaches_nobody_until_it_has_it_back() {
        let hub = Hub::new(AUDIO);
        let may = Arc::new(Mutex::new(false));
        let m2 = may.clone();
        let _ = hub.may_send.set(Box::new(move |_, peer, _| peer != "pa" || *m2.lock().unwrap()));
        let (b, v) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = hub.join("r", "pa", Box::new(Rec(v.clone())), None);
        let _mb = hub.join("r", "pb", Box::new(Rec(b.clone())), None);
        let bot = hub.join_virtual("r", "virtual:1", Box::new(Rec(v)));
        let now = Instant::now();
        hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        assert!(b.lock().unwrap().is_empty());
        hub.forward(&bot, &[1, 0, 0, 0, 0, 0, 0, 0, 7], now);
        assert_eq!(b.lock().unwrap().len(), 1, "the server's own virtual member skips the gate");
        *may.lock().unwrap() = true;
        hub.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        assert_eq!(b.lock().unwrap().len(), 2);
    }

    #[test]
    fn refusals_count_once_a_track_and_tracks_are_active_while_they_send() {
        let hub = Hub::new(VIDEO);
        let may = Arc::new(Mutex::new(false));
        let m2 = may.clone();
        let _ = hub.may_send.set(Box::new(move |_, _, b| b[2] != 0 && *m2.lock().unwrap()));
        let ma = hub.join("r", "pa", Box::new(Rec(Arc::default())), None);
        let _mb = hub.join("r", "pb", Box::new(Rec(Arc::default())), None);
        let now = Instant::now();
        let refused = || ma.st.lock().unwrap().refused.len();
        hub.forward(&ma, &piece(1, 1), now);
        hub.forward(&ma, &piece(1, 2), now);
        hub.forward(&ma, &piece(0, 1), now);
        assert_eq!((refused(), hub.active_tracks(now, Duration::from_secs(15))), (2, 0), "a refused track counted twice or went out");
        *may.lock().unwrap() = true;
        hub.forward(&ma, &piece(1, 3), now);
        hub.forward(&ma, &piece(0x81, 3), now);
        assert_eq!((refused(), hub.active_tracks(now, Duration::from_secs(15))), (1, 2), "a granted track still counts as refused");
        assert_eq!(hub.active_tracks(now + Duration::from_secs(16), Duration::from_secs(15)), 0, "a track that went quiet is still active");
    }

    fn piece(track: u8, frame: u8) -> Vec<u8> {
        vec![2, 0, track, 0, 0, frame, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xaa]
    }

    #[test]
    fn replacing_a_sender_discards_only_its_old_layer_requests() {
        let hub = Hub::new(VIDEO);
        let join = |id| hub.join("r", id, Box::new(Rec(Arc::default())), None);
        let viewer = join("viewer");
        let other = join("other");
        let mut sender = join("sender");
        viewer.st.lock().unwrap().wants.insert(other.id, [(1, 2)].into());
        for _ in 0..8 {
            viewer.st.lock().unwrap().wants.insert(sender.id, [(1, 1)].into());
            let next = join("sender");
            assert_eq!(viewer.st.lock().unwrap().wants.len(), 1);
            viewer.st.lock().unwrap().wants.insert(next.id, [(1, 3)].into());
            hub.leave(&sender);
            assert_eq!(hub.senders("r")["sender"], next.id);
            let state = viewer.st.lock().unwrap();
            assert_eq!(state.wants[&other.id][&1], 2);
            assert_eq!(state.wants[&next.id][&1], 3);
            sender = next;
        }
    }

    #[test]
    fn the_video_gate_asks_share_video_for_a_camera_and_share_screen_for_the_rest() {
        let hub = Hub::new(VIDEO);
        let screen = Arc::new(Mutex::new(true));
        let s2 = screen.clone();
        let _ = hub.may_send.set(Box::new(move |_, _, b| if b[2] == 0 { false } else { *s2.lock().unwrap() }));
        let b = Arc::new(Mutex::new(vec![]));
        let ma = hub.join("r", "pa", Box::new(Rec(Arc::default())), None);
        let _mb = hub.join("r", "pb", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        hub.forward(&ma, &piece(0, 1), now);
        assert!(b.lock().unwrap().is_empty(), "a camera went out without share_video");
        hub.forward(&ma, &piece(1, 1), now);
        hub.forward(&ma, &piece(0x81, 1), now);
        assert_eq!(b.lock().unwrap().len(), 2);
        *screen.lock().unwrap() = false;
        hub.forward(&ma, &piece(1, 2), now);
        assert_eq!(b.lock().unwrap().len(), 2, "share_screen taken away, but the share still went out");
    }

    #[test]
    fn a_cursor_reaches_the_room_and_a_click_only_its_browser() {
        let hub = Hub::new(VIDEO);
        let [a, b, c] = [(); 3].map(|()| Rec(Arc::default()));
        let (_ma, mb, mc) = (hub.join("r", "a", Box::new(Rec(a.0.clone())), None), hub.join("r", "b", Box::new(Rec(b.0.clone())), None), hub.join("r", "c", Box::new(Rec(c.0.clone())), None));
        let packet = |kind: u8, to: u32| [&[4, kind, 1, 0], &to.to_be_bytes()[..], &[0; 8]].concat();
        let t = Instant::now();
        hub.forward(&mb, &packet(1, 0), t);
        assert_eq!((a.0.lock().unwrap().len(), b.0.lock().unwrap().len(), c.0.lock().unwrap().len()), (1, 0, 1));
        assert_eq!(a.0.lock().unwrap()[0][..4], mb.id.to_be_bytes());
        hub.forward(&mb, &packet(2, mc.id), t);
        assert_eq!((a.0.lock().unwrap().len(), c.0.lock().unwrap().len()), (1, 2));
        hub.forward(&mb, &packet(9, mc.id), t);
        hub.forward(&mb, &[4; 5], t);
        hub.forward(&mb, &[&packet(2, mc.id)[..], &[0; 1101]].concat(), t);
        assert_eq!(c.0.lock().unwrap().len(), 2);
        for _ in 0..2000 {
            hub.forward(&mb, &packet(1, 0), t);
        }
        assert!(c.0.lock().unwrap().len() < 200);
    }

    #[test]
    fn a_revoked_share_is_not_resent() {
        let hub = Hub::new(VIDEO);
        let may = Arc::new(Mutex::new(true));
        let m2 = may.clone();
        let _ = hub.may_send.set(Box::new(move |_, peer, _| peer != "a" || *m2.lock().unwrap()));
        let b = Arc::new(Mutex::new(vec![]));
        let ma = hub.join("r", "a", Box::new(Rec(Arc::default())), None);
        let mb = hub.join("r", "b", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        hub.forward(&ma, &piece(1, 7), now);
        let mut resend = vec![3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0];
        resend[4..8].copy_from_slice(&ma.id.to_be_bytes());
        mb.st.lock().unwrap().resend_credit = crate::video::RESEND_CREDIT_MAX;
        hub.forward(&mb, &resend, now);
        assert_eq!(b.lock().unwrap().len(), 2);
        *may.lock().unwrap() = false;
        hub.forward(&mb, &resend, now);
        hub.forward(&mb, &[3, 2], now);
        assert_eq!(b.lock().unwrap().len(), 2, "a kept piece went out after share_screen was taken away");
    }

    #[test]
    fn withheld_members_get_no_media_and_a_deafened_one_no_sound() {
        let hub = Hub::new(VIDEO);
        hub.set_withheld("r", Withheld { deaf: ["deaf".into()].into(), hidden: [("hider".into(), ["a".into()].into())].into(), ..Default::default() });
        let (hider, deaf) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = hub.join("r", "a", Box::new(Rec(Arc::default())), None);
        let mh = hub.join("r", "hider", Box::new(Rec(hider.clone())), None);
        let md = hub.join("r", "deaf", Box::new(Rec(deaf.clone())), None);
        let now = Instant::now();
        hub.forward(&ma, &piece(1, 7), now);
        hub.forward(&ma, &piece(0x81, 7), now);
        assert!(hider.lock().unwrap().is_empty());
        assert_eq!(deaf.lock().unwrap().iter().map(|p| p[6]).collect::<Vec<_>>(), [1]);
        mh.st.lock().unwrap().resend_credit = crate::video::RESEND_CREDIT_MAX;
        let mut resend = vec![3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0];
        resend[4..8].copy_from_slice(&ma.id.to_be_bytes());
        hub.forward(&mh, &resend, now);
        assert!(hider.lock().unwrap().is_empty(), "a resend got around the block");
        md.st.lock().unwrap().resend_credit = crate::video::RESEND_CREDIT_MAX;
        hub.forward(&md, &resend, now);
        resend[2] = 0x81;
        hub.forward(&md, &resend, now);
        assert_eq!(deaf.lock().unwrap().iter().map(|p| p[6]).collect::<Vec<_>>(), [1, 1], "a deafened member got share sound by resend");

        let audio = Hub::new(AUDIO);
        audio.set_withheld("r", Withheld { deaf: ["deaf".into()].into(), ..Default::default() });
        let (b, deaf) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = audio.join("r", "a", Box::new(Rec(Arc::default())), None);
        let _mb = audio.join("r", "b", Box::new(Rec(b.clone())), None);
        let _md = audio.join("r", "deaf", Box::new(Rec(deaf.clone())), None);
        audio.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        assert_eq!((b.lock().unwrap().len(), deaf.lock().unwrap().len()), (1, 0));
    }

    #[test]
    fn a_held_member_hears_nothing_and_is_heard_by_nobody() {
        let audio = Hub::new(AUDIO);
        audio.set_withheld("r", Withheld { pending: ["held".into()].into(), ..Default::default() });
        let (a, held) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = audio.join("r", "a", Box::new(Rec(a.clone())), None);
        let mh = audio.join("r", "held", Box::new(Rec(held.clone())), None);
        let now = Instant::now();
        audio.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        audio.forward(&mh, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        assert_eq!((a.lock().unwrap().len(), held.lock().unwrap().len()), (0, 0));
        audio.set_withheld("r", Withheld::default());
        audio.forward(&ma, &[1, 0, 0, 0, 0, 0, 0, 0, 9], now);
        assert_eq!(held.lock().unwrap().len(), 1, "admitted, still deaf");
    }

    #[test]
    fn someone_kept_from_a_page_gets_nothing_of_it_and_sends_it_nothing() {
        let hub = Hub::new(VIDEO);
        let seen: Vec<_> = (0..3).map(|_| Arc::new(Mutex::new(vec![]))).collect();
        let page = hub.join("r", "page", Box::new(Rec(seen[0].clone())), None);
        let user = hub.join("r", "user", Box::new(Rec(seen[1].clone())), None);
        let kept = hub.join("r", "kept", Box::new(Rec(seen[2].clone())), None);
        let input = |kind: u8, to: u32| [&[crate::video::INPUT_VERSION, kind, 1, 0], &to.to_be_bytes()[..], &[0; 8]].concat();
        let now = Instant::now();
        let all = |to: &[usize]| to.iter().map(|i| std::mem::take(&mut *seen[*i].lock().unwrap()).len()).collect::<Vec<_>>();
        hub.forward(&user, &input(1, page.id), now);
        assert_eq!(all(&[0, 1, 2]), [1, 0, 1], "a cursor goes to everyone");
        hub.set_withheld("r", Withheld { hidden: [("kept".into(), ["page".into()].into())].into(), ..Default::default() });
        hub.forward(&page, &piece(1, 7), now);
        hub.forward(&page, &input(4, 0), now);
        hub.forward(&user, &input(1, page.id), now);
        assert_eq!(all(&[0, 1, 2]), [1, 2, 0], "neither the picture, the address nor others' cursors");
        for kind in [1, 2] {
            hub.forward(&kept, &input(kind, page.id), now);
        }
        assert_eq!(all(&[0, 1, 2]), [0, 0, 0]);
    }

    #[test]
    fn a_refused_join_announces_and_replaces_nobody() {
        let hub = Hub::new(AUDIO);
        let changes = Arc::new(Mutex::new(0));
        let c = changes.clone();
        let _ = hub.changed.set(Box::new(move |_| *c.lock().unwrap() += 1));
        let _ = hub.admits.set(Box::new(|_, peer| peer != "gone"));
        let closed = Arc::new(Mutex::new(false));
        let c = closed.clone();
        hub.join("r", "gone", Box::new(Rec(Arc::default())), Some(Box::new(move || *c.lock().unwrap() = true)));
        *changes.lock().unwrap() = 0;
        assert!(hub.join_checked("r", "gone", Box::new(Rec(Arc::default())), None).is_none());
        assert_eq!((*changes.lock().unwrap(), *closed.lock().unwrap()), (0, false), "a refused join told the room or closed the live session");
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
