use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::hub::Member;

pub const HEADER: usize = 16;
pub const MAX_PIECE: usize = 1100;
pub const MAX_PIECES: u16 = 4096;

pub fn valid(b: &[u8]) -> bool {
    if b.len() <= HEADER || b.len() > HEADER + MAX_PIECE || b[0] != 2 {
        return false;
    }
    let (piece, pieces) = (u16::from_be_bytes([b[6], b[7]]), u16::from_be_bytes([b[8], b[9]]));
    pieces > 0 && pieces <= MAX_PIECES && piece < pieces
}

pub const CONTROL_VERSION: u8 = 3;
const KEYFRAME: u8 = 1;
pub(crate) const RESEND: u8 = 2;
const LAYERS: u8 = 3;
const DEMAND: u8 = 4;
const CODECS: u8 = 5;
const MAX_RESEND: usize = 32;
pub const INPUT_VERSION: u8 = 4;
const INPUT_MOVE: u8 = 1;
const INPUT_EVENT: u8 = 2;
const INPUT_ACK: u8 = 3;
pub(crate) const INPUT_STATE: u8 = 4;
pub(crate) const INPUT_RATE: f64 = 500.0;
pub(crate) const INPUT_BURST: f64 = 100.0;

// Some(None) reaches the whole room; Some(Some(id)) is for one member.
pub(crate) fn input_reach(b: &[u8]) -> Option<Option<u32>> {
    if b.len() < HEADER || b.len() > HEADER + MAX_PIECE {
        return None;
    }
    match b[1] {
        INPUT_MOVE if b.len() <= HEADER + MAX_LOOK => Some(None),
        INPUT_STATE => Some(None),
        INPUT_EVENT | INPUT_ACK => Some(Some(u32::from_be_bytes([b[4], b[5], b[6], b[7]]))),
        _ => None,
    }
}
// What a move may carry: how its sender's cursor is drawn.
const MAX_LOOK: usize = 8;
const LAYERS_ALL: u8 = 0xff;
const LAYERS_NONE: u8 = 0xfe;
const KEYFRAME_GAP: Duration = Duration::from_millis(300);
const KEEP: usize = 4096;
const DEMAND_GAP: Duration = Duration::from_millis(100);
pub(crate) const AUDIO_TRACK: u8 = 0x80;

pub(crate) fn is_picture(b: &[u8]) -> bool {
    matches!(b, [2, _, track, ..] if track & AUDIO_TRACK == 0)
}

pub(crate) const RESEND_CREDIT_MAX: usize = 1 << 20;
pub(crate) const CONTROL_RATE: f64 = 500.0;
pub(crate) const CONTROL_BURST: f64 = 50.0;
const CAP_TOLERANCE: f64 = 1.5;
pub(crate) const CAP_OVER_FOR: Duration = Duration::from_secs(5);
pub(crate) const CAP_PAUSE_FOR: Duration = Duration::from_secs(30);

// A video track well over its plan's ceiling for 5 s is a client that skipped the clamp.
#[derive(Default)]
pub(crate) struct CapMeter {
    window_start: Option<Instant>,
    window_bytes: usize,
    over_since: Option<Instant>,
    paused_until: Option<Instant>,
    pub(crate) resume_keyframe: bool,
}

impl CapMeter {
    pub(crate) fn add(&mut self, now: Instant, n: usize, max_bps: i64) -> (bool, bool) {
        if self.paused_until.is_some_and(|until| now < until) {
            return (true, false);
        }
        let start = *self.window_start.get_or_insert(now);
        self.window_bytes += n;
        let elapsed = now.saturating_duration_since(start);
        if elapsed < Duration::from_secs(1) {
            return (false, false);
        }
        let rate = (self.window_bytes * 8) as f64 / elapsed.as_secs_f64();
        (self.window_start, self.window_bytes) = (Some(now), 0);
        if max_bps <= 0 || rate <= max_bps as f64 * CAP_TOLERANCE {
            self.over_since = None;
            return (false, false);
        }
        let over = *self.over_since.get_or_insert(now);
        if now.saturating_duration_since(over) < CAP_OVER_FOR {
            return (false, false);
        }
        (self.over_since, self.paused_until) = (None, Some(now + CAP_PAUSE_FOR));
        (true, true)
    }
}

pub(crate) fn keyframe_request(sender: u32, track: u8) -> Arc<[u8]> {
    let mut out = vec![0, 0, 0, 0, CONTROL_VERSION, KEYFRAME, track, 0];
    out.extend_from_slice(&sender.to_be_bytes());
    out.resize(4 + HEADER, 0);
    out.into()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PieceKey {
    track: u8,
    frame: u16,
    piece: u16,
}

pub fn piece_of(b: &[u8]) -> PieceKey {
    PieceKey { track: b[2], frame: u16::from_be_bytes([b[4], b[5]]), piece: u16::from_be_bytes([b[6], b[7]]) }
}

#[derive(Default)]
pub struct Kept {
    ring: Vec<Option<(PieceKey, Arc<[u8]>)>>,
    next: usize,
    index: HashMap<PieceKey, usize>,
    asked: HashMap<u8, Instant>,
    demands: HashMap<(u32, u8), ([u8; 12], Instant)>,
    codecs: HashMap<(u32, u8), (u8, Instant)>,
    decodes: HashMap<u8, u8>,
}

impl Kept {
    pub fn keep(&mut self, key: PieceKey, out: Arc<[u8]>) {
        if self.ring.is_empty() {
            self.ring.resize(KEEP, None);
        }
        if let Some((old, _)) = &self.ring[self.next]
            && self.index.get(old) == Some(&self.next)
        {
            self.index.remove(old);
        }
        self.ring[self.next] = Some((key, out));
        self.index.insert(key, self.next);
        self.next = (self.next + 1) % KEEP;
    }

    fn find(&self, key: &PieceKey) -> Option<Arc<[u8]>> {
        self.index.get(key).and_then(|i| self.ring[*i].as_ref()).map(|(_, out)| out.clone())
    }
}

fn valid_control(b: &[u8]) -> bool {
    if b.len() < HEADER || b[0] != CONTROL_VERSION {
        return false;
    }
    let count = b[3] as usize;
    match b[1] {
        KEYFRAME | LAYERS | CODECS => count == 0 && b.len() == HEADER,
        DEMAND => count == 0 && (b.len() == HEADER || b.len() == HEADER + 4),
        RESEND => count > 0 && count <= MAX_RESEND && b.len() == HEADER + 4 * count,
        _ => false,
    }
}

pub fn control(room: Option<&HashMap<String, Arc<Member>>>, m: &Arc<Member>, b: &[u8], now: Instant, withheld: impl Fn(&Member, bool) -> bool) -> Vec<(Arc<Member>, Arc<[u8]>)> {
    if !valid_control(b) {
        return vec![];
    }
    let sender_id = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    let Some(sender) = room.into_iter().flat_map(|r| r.values()).find(|o| o.id == sender_id && o.id != m.id).cloned() else { return vec![] };
    let track = b[2];
    if withheld(&sender, track & AUDIO_TRACK != 0) {
        return vec![];
    }
    if b[1] == LAYERS {
        let mut st = m.st.lock().unwrap();
        if b[8] == LAYERS_ALL {
            if let Some(w) = st.wants.get_mut(&sender_id) {
                w.remove(&track);
            }
        } else {
            st.wants.entry(sender_id).or_default().insert(track, b[8]);
        }
        return vec![];
    }
    let mut st = sender.st.lock().unwrap();
    let kept = st.video.get_or_insert_default();
    if b[1] == DEMAND {
        let mut d = [0; 12];
        d[..b.len() - 8].copy_from_slice(&b[8..]);
        let before = kept.demands.get(&(m.id, track)).copied();
        let quiet = before.is_some_and(|(was, at)| (was[..6] == [0; 6]) == (d[..6] == [0; 6]) && now.saturating_duration_since(at) < DEMAND_GAP);
        if quiet {
            return vec![];
        }
        kept.demands.insert((m.id, track), (d, now));
        let out = demand_sum(kept, track);
        let codecs = codecs_sum(kept, track, true);
        drop(st);
        return [Some(out), codecs].into_iter().flatten().map(|o| (sender.clone(), o)).collect();
    }
    if b[1] == CODECS {
        let quiet = kept.codecs.get(&(m.id, track)).is_some_and(|(_, at)| now.saturating_duration_since(*at) < DEMAND_GAP);
        let at = if quiet { kept.codecs[&(m.id, track)].1 } else { now };
        kept.codecs.insert((m.id, track), (b[8], at));
        if quiet {
            return vec![];
        }
        let out = codecs_sum(kept, track, true);
        drop(st);
        return out.into_iter().map(|o| (sender.clone(), o)).collect();
    }
    if b[1] == KEYFRAME {
        if kept.asked.get(&track).is_some_and(|last| now.saturating_duration_since(*last) < KEYFRAME_GAP) {
            return vec![];
        }
        kept.asked.insert(track, now);
        let mut out = vec![0u8; 4];
        out.extend_from_slice(b);
        drop(st);
        return vec![(sender, out.into())];
    }
    let found: Vec<Arc<[u8]>> = (0..b[3] as usize)
        .filter_map(|i| {
            let at = HEADER + 4 * i;
            kept.find(&PieceKey { track, frame: u16::from_be_bytes([b[at], b[at + 1]]), piece: u16::from_be_bytes([b[at + 2], b[at + 3]]) })
        })
        .collect();
    drop(st);
    let mut st = m.st.lock().unwrap();
    found
        .into_iter()
        .filter(|out| {
            let ok = out.len() <= st.resend_credit;
            st.resend_credit -= if ok { out.len() } else { 0 };
            ok
        })
        .map(|out| (m.clone(), out))
        .collect()
}

fn demand_sum(kept: &Kept, track: u8) -> Arc<[u8]> {
    let mut out = vec![0, 0, 0, 0, CONTROL_VERSION, DEMAND, track, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for ((_, t), (d, _)) in &kept.demands {
        if *t != track || d[..6] == [0; 6] {
            continue;
        }
        out[7] = out[7].saturating_add(1);
        for at in [0, 2, 4] {
            let v = u16::from_be_bytes([d[at], d[at + 1]]).max(u16::from_be_bytes([out[12 + at], out[13 + at]]));
            out[12 + at..14 + at].copy_from_slice(&v.to_be_bytes());
        }
        out[18] = out[18].max(d[6]);
        out[19] = out[19].max(d[7]);
        let (rate, low) = (u32::from_be_bytes([d[8], d[9], d[10], d[11]]), u32::from_be_bytes([out[8], out[9], out[10], out[11]]));
        if rate > 0 && (low == 0 || rate < low) {
            out[8..12].copy_from_slice(&rate.to_be_bytes());
        }
    }
    out.into()
}

// Every drawing viewer must have said it decodes a codec (an old client never says); with none drawing, the last answer stands.
fn codecs_sum(kept: &mut Kept, track: u8, always: bool) -> Option<Arc<[u8]>> {
    let mut watchers = kept.demands.iter().filter(|((_, t), (d, _))| *t == track && d[..6] != [0; 6]).map(|((v, _), _)| *v).peekable();
    let last = kept.decodes.get(&track).copied().unwrap_or(0);
    let all = if watchers.peek().is_none() { last } else { watchers.fold(0xff, |all, v| all & kept.codecs.get(&(v, track)).map_or(0, |c| c.0)) };
    if kept.decodes.insert(track, all).unwrap_or(0) == all && !always {
        return None;
    }
    Some(vec![0, 0, 0, 0, CONTROL_VERSION, CODECS, track, 0, 0, 0, 0, 0, all, 0, 0, 0, 0, 0, 0, 0].into())
}

pub fn viewer_left(room: &HashMap<String, Arc<Member>>, viewer: u32) -> Vec<(Arc<Member>, Arc<[u8]>)> {
    let mut sends = vec![];
    for o in room.values() {
        let mut st = o.st.lock().unwrap();
        let Some(kept) = st.video.as_mut() else { continue };
        let tracks: Vec<u8> = kept.demands.keys().filter(|(v, _)| *v == viewer).map(|(_, t)| *t).collect();
        kept.codecs.retain(|(v, _), _| *v != viewer);
        for t in tracks {
            kept.demands.remove(&(viewer, t));
            sends.push((o.clone(), demand_sum(kept, t)));
            sends.extend(codecs_sum(kept, t, false).map(|c| (o.clone(), c)));
        }
    }
    sends
}

pub fn wants_piece(viewer: &Member, sender: u32, b: &[u8]) -> bool {
    viewer.st.lock().unwrap().wants.get(&sender).and_then(|w| w.get(&b[2])).is_none_or(|top| *top != LAYERS_NONE && b[10] <= *top)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::hub::{Hub, Out, VIDEO};

    struct Rec(Arc<Mutex<Vec<Vec<u8>>>>);
    impl Out for Rec {
        fn send(&self, b: &[u8]) {
            self.0.lock().unwrap().push(b.to_vec());
        }
    }

    fn feed(m: &mut CapMeter, start: Instant, d: Duration, bps: usize, max_bps: i64) -> Option<Instant> {
        let step = Duration::from_millis(100);
        (0..(d.as_millis() / 100) as u32).map(|i| start + step * i).find(|now| m.add(*now, bps / 8 / 10, max_bps).0)
    }

    #[test]
    fn the_cap_meter_pauses_as_go_does() {
        let start = Instant::now();
        assert!(feed(&mut CapMeter::default(), start, Duration::from_secs(30), 1_400_000, 1_000_000).is_none(), "1.4x its ceiling was paused; the tolerance is 1.5x");
        assert!(feed(&mut CapMeter::default(), start, Duration::from_secs(30), 50_000_000, 0).is_none(), "paused with no ceiling");
        let mut m = CapMeter::default();
        assert!(feed(&mut m, start, Duration::from_secs(3), 5_000_000, 1_000_000).is_none(), "three seconds over was enough");
        assert!(feed(&mut m, start + Duration::from_secs(3), Duration::from_secs(10), 500_000, 1_000_000).is_none(), "a track back under the ceiling was paused");
        let mut m = CapMeter::default();
        let at = feed(&mut m, start, Duration::from_secs(20), 5_000_000, 1_000_000).expect("5x its ceiling for 20 s was never paused");
        assert!(at.duration_since(start) >= CAP_OVER_FOR, "paused before the grace");
        assert!(m.add(at + CAP_PAUSE_FOR - Duration::from_secs(1), 10, 1_000_000).0, "the pause ended early");
        assert!(!m.add(at + CAP_PAUSE_FOR + Duration::from_secs(1), 10, 1_000_000).0, "still paused after the pause ran out");
    }

    #[test]
    fn a_sender_over_its_ceiling_is_paused_and_asked_for_a_keyframe_after() {
        let hub = Hub::new(VIDEO);
        let _ = hub.ceiling_bps.set(Box::new(|_, peer| if peer == "a" { 125_000 } else { 0 }));
        let (sent, got) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let ma = hub.join("r", "a", Box::new(Rec(sent.clone())), None);
        let _mb = hub.join("r", "b", Box::new(Rec(got.clone())), None);
        let piece = |track: u8, i: u32| {
            let mut b = vec![2, 0, track, 0, (i >> 8) as u8, i as u8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            b.resize(HEADER + MAX_PIECE, 0xaa);
            b
        };
        let refused = || crate::metrics::TRACKS_REFUSED.load(std::sync::atomic::Ordering::Relaxed);
        let refused_before = refused();
        let start = Instant::now();
        let ms = |n: u32| start + Duration::from_millis(u64::from(n));
        for i in 0..800 {
            hub.forward(&ma, &piece(1, i), ms(10 * i));
            hub.forward(&ma, &piece(0x81, i), ms(10 * i));
        }
        let heard = |track: u8| got.lock().unwrap().iter().filter(|p| p[6] == track).count();
        assert_eq!(heard(0x81), 800, "share sound was held to the video ceiling");
        assert!(heard(1) < 800 && heard(1) > 500, "a share at 7x its ceiling went out for {} of 800 pieces", heard(1));
        assert!(sent.lock().unwrap().is_empty());
        assert!(refused() > refused_before, "a pause wasn't counted as a refused track");
        hub.forward(&ma, &piece(1, 900), ms(8000) + CAP_PAUSE_FOR);
        assert_eq!(*sent.lock().unwrap(), [keyframe_request(ma.id, 1).to_vec()], "no keyframe asked for when the pause ended");
    }

    #[test]
    fn pieces_the_rate_limit_drops_do_not_count_toward_the_ceiling() {
        let hub = Hub::new(VIDEO);
        let _ = hub.ceiling_bps.set(Box::new(|_, _| 125_000));
        let got = Arc::new(Mutex::new(vec![]));
        let ma = hub.join("r", "a", Box::new(Rec(Arc::default())), None);
        let _mb = hub.join("r", "b", Box::new(Rec(got.clone())), None);
        let mut big = vec![2, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        big.resize(HEADER + MAX_PIECE, 0xaa);
        let mut sound = piece(0, 0, 0);
        sound[2] = 0x81;
        let start = Instant::now();
        // The sound uses up the rate, so the video is dropped there before it can run over its ceiling.
        for i in 0..600 {
            let at = start + Duration::from_millis(10 * i);
            for _ in 0..400 {
                hub.forward(&ma, &sound, at);
            }
            hub.forward(&ma, &big, at);
        }
        got.lock().unwrap().clear();
        hub.forward(&ma, &big, start + Duration::from_millis(6100));
        assert_eq!(got.lock().unwrap().len(), 1, "the track was paused for pieces that never went out");
    }

    fn piece(frame: u16, piece: u16, layer: u8) -> Vec<u8> {
        let mut b = vec![2, 0, 1, 0, 0, 0, 0, 0, 0, 2, layer, 0, 0, 0, 0, 0, 0xaa];
        b[4..6].copy_from_slice(&frame.to_be_bytes());
        b[6..8].copy_from_slice(&piece.to_be_bytes());
        b
    }

    fn control(kind: u8, sender: u32, byte8: u8, pairs: &[(u16, u16)]) -> Vec<u8> {
        let mut b = vec![3, kind, 1, pairs.len() as u8];
        b.extend_from_slice(&sender.to_be_bytes());
        b.extend_from_slice(&[byte8, 0, 0, 0, 0, 0, 0, 0]);
        for (f, p) in pairs {
            b.extend_from_slice(&f.to_be_bytes());
            b.extend_from_slice(&p.to_be_bytes());
        }
        b
    }

    #[test]
    fn keyframes_resends_and_layers() {
        let hub = Hub::new(VIDEO);
        let (a, b) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let sa = hub.join("r", "a", Box::new(Rec(a.clone())), None);
        let vb = hub.join("r", "b", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        hub.forward(&sa, &piece(7, 0, 0), now);
        hub.forward(&sa, &piece(7, 1, 1), now);
        assert_eq!(b.lock().unwrap().len(), 2);
        hub.forward(&vb, &control(KEYFRAME, sa.id, 0, &[]), now);
        hub.forward(&vb, &control(KEYFRAME, sa.id, 0, &[]), now + Duration::from_millis(100));
        hub.forward(&vb, &control(KEYFRAME, sa.id, 0, &[]), now + Duration::from_millis(400));
        assert_eq!(a.lock().unwrap().len(), 2);
        assert_eq!(a.lock().unwrap()[0][..8], [0, 0, 0, 0, 3, 1, 1, 0]);
        hub.forward(&vb, &control(RESEND, sa.id, 0, &[(7, 1), (7, 9)]), now);
        assert_eq!(b.lock().unwrap().last().unwrap()[4..], piece(7, 1, 1));
        hub.forward(&vb, &control(LAYERS, sa.id, 0, &[]), now);
        hub.forward(&sa, &piece(8, 0, 0), now);
        hub.forward(&sa, &piece(8, 1, 1), now);
        assert_eq!(b.lock().unwrap().len(), 4);
        hub.forward(&vb, &control(LAYERS, sa.id, LAYERS_NONE, &[]), now);
        hub.forward(&sa, &piece(9, 0, 0), now);
        assert_eq!(b.lock().unwrap().len(), 4);
        hub.forward(&vb, &control(LAYERS, sa.id, LAYERS_ALL, &[]), now);
        hub.forward(&sa, &piece(9, 1, 1), now);
        assert_eq!(b.lock().unwrap().len(), 5);
    }

    #[test]
    fn resends_add_up_to_what_the_viewer_was_sent_and_requests_have_their_own_rate() {
        let hub = Hub::new(VIDEO);
        let (a, b) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let sa = hub.join("r", "a", Box::new(Rec(a.clone())), None);
        let vb = hub.join("r", "b", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        for p in 0..2 {
            hub.forward(&sa, &piece(7, p, 0), now);
        }
        let all = control(RESEND, sa.id, 0, &[(7, 0), (7, 1)]);
        hub.forward(&vb, &all, now);
        hub.forward(&vb, &all, now);
        assert_eq!(b.lock().unwrap().len(), 4, "2 pieces and 2 resends, then nothing past the budget");
        hub.forward(&sa, &piece(8, 0, 0), now);
        hub.forward(&vb, &control(RESEND, sa.id, 0, &[(7, 0)]), now);
        assert_eq!(b.lock().unwrap().len(), 6, "a new piece earned another resend");

        let later = now + Duration::from_secs(1);
        vb.st.lock().unwrap().resend_credit = RESEND_CREDIT_MAX;
        let before = b.lock().unwrap().len();
        for _ in 0..CONTROL_BURST as usize + 10 {
            hub.forward(&vb, &control(RESEND, sa.id, 0, &[(7, 0)]), later);
        }
        assert_eq!(b.lock().unwrap().len() - before, CONTROL_BURST as usize, "requests past their rate went through");
        hub.forward(&vb, &piece(9, 0, 0), later);
        assert_eq!(a.lock().unwrap().len(), 1, "the requests took the viewer's own sending with them");
    }

    fn demand(sender: u32, w: u16, h: u16, fps: u16, loss: u8, delay: u8) -> Vec<u8> {
        let mut b = control(DEMAND, sender, 0, &[]);
        for (at, v) in [(8, w), (10, h), (12, fps)] {
            b[at..at + 2].copy_from_slice(&v.to_be_bytes());
        }
        b[14..16].copy_from_slice(&[loss, delay]);
        b
    }

    #[test]
    fn a_replaced_viewer_takes_its_demand_with_it() {
        let hub = Hub::new(VIDEO);
        let a = Arc::new(Mutex::new(vec![]));
        let sa = hub.join("r", "a", Box::new(Rec(a.clone())), None);
        let vb = hub.join("r", "b", Box::new(Rec(Arc::default())), None);
        hub.forward(&vb, &demand(sa.id, 1280, 720, 30, 10, 3), Instant::now());
        let _vb2 = hub.join("r", "b", Box::new(Rec(Arc::default())), None);
        let last = a.lock().unwrap().iter().rfind(|m| m[5] == DEMAND).cloned().unwrap();
        assert_eq!(last[7..], [0; 13], "the old b still draws a's video");
        assert!(sa.st.lock().unwrap().video.as_ref().is_none_or(|k| k.demands.is_empty() && k.codecs.is_empty()));
    }

    #[test]
    fn demands_reach_the_sender_summed() {
        let hub = Hub::new(VIDEO);
        let (a, b, c) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let sa = hub.join("r", "a", Box::new(Rec(a.clone())), None);
        let vb = hub.join("r", "b", Box::new(Rec(b.clone())), None);
        let vc = hub.join("r", "c", Box::new(Rec(c.clone())), None);
        let now = Instant::now();
        hub.forward(&vb, &demand(sa.id, 1280, 720, 30, 10, 3), now);
        hub.forward(&vb, &demand(sa.id, 1280, 720, 30, 99, 99), now + Duration::from_millis(50));
        hub.forward(&vc, &demand(sa.id, 640, 1080, 60, 40, 1), now + Duration::from_millis(60));
        hub.forward(&vc, &demand(sa.id, 0, 0, 0, 200, 200), now + Duration::from_millis(200));
        let rated = |rate: u32| [demand(sa.id, 1280, 720, 30, 10, 3), rate.to_be_bytes().to_vec()].concat();
        hub.forward(&vc, &rated(3000)[..19], now + Duration::from_millis(400));
        hub.forward(&vc, &rated(3000), now + Duration::from_millis(400));
        hub.forward(&vb, &rated(1950), now + Duration::from_millis(500));
        let demands = |got: &[Vec<u8>]| got.iter().filter(|m| m[5] == DEMAND).cloned().collect::<Vec<_>>();
        let got = demands(&a.lock().unwrap());
        assert_eq!(got.len(), 5, "b's second inside 100 ms doesn't count, nor a demand of 19 bytes");
        assert_eq!(got[0], [0, 0, 0, 0, 3, 4, 1, 1, 0, 0, 0, 0, 5, 0, 2, 208, 0, 30, 10, 3]);
        assert_eq!(got[1], [0, 0, 0, 0, 3, 4, 1, 2, 0, 0, 0, 0, 5, 0, 4, 56, 0, 60, 40, 3]);
        assert_eq!(got[2][7..], [1, 0, 0, 0, 0, 5, 0, 2, 208, 0, 30, 10, 3], "c stopped drawing");
        assert_eq!(got[3][7..12], [2, 0, 0, 11, 184], "c's rate, b's old demand has none");
        assert_eq!(got[4][7..12], [2, 0, 0, 7, 158], "the lowest rate");
        hub.leave(&vb);
        assert_eq!(demands(&a.lock().unwrap())[5][7..12], [1, 0, 0, 11, 184], "b left");
        hub.leave(&vc);
        assert_eq!(demands(&a.lock().unwrap())[6][7..], [0; 13], "nobody draws it now");
        assert!(b.lock().unwrap().is_empty() && c.lock().unwrap().is_empty());
    }

    #[test]
    fn a_stop_right_after_a_demand_still_reaches_the_sender() {
        let hub = Hub::new(VIDEO);
        let (a, b) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let sa = hub.join("r", "a", Box::new(Rec(a.clone())), None);
        let vb = hub.join("r", "b", Box::new(Rec(b.clone())), None);
        let now = Instant::now();
        hub.forward(&vb, &demand(sa.id, 1280, 720, 30, 0, 0), now);
        hub.forward(&vb, &demand(sa.id, 0, 0, 0, 0, 0), now + Duration::from_millis(20));
        hub.forward(&vb, &demand(sa.id, 1280, 720, 30, 0, 0), now + Duration::from_millis(40));
        let watchers: Vec<u8> = a.lock().unwrap().iter().filter(|m| m[5] == DEMAND).map(|m| m[7]).collect();
        assert_eq!(watchers, [1, 0, 1]);
    }

    #[test]
    fn hevc_only_when_every_viewer_decodes_it() {
        let hub = Hub::new(VIDEO);
        let (a, b, c) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        let sa = hub.join("r", "a", Box::new(Rec(a.clone())), None);
        let vb = hub.join("r", "b", Box::new(Rec(b.clone())), None);
        let vc = hub.join("r", "c", Box::new(Rec(c.clone())), None);
        let now = Instant::now();
        let codecs = |got: &[Vec<u8>]| got.iter().filter(|m| m[5] == CODECS).map(|m| (m.len(), m[12])).map(|(n, c)| { assert_eq!(n, 20); c }).collect::<Vec<_>>();
        hub.forward(&vb, &control(CODECS, sa.id, 1, &[]), now);
        hub.forward(&vb, &demand(sa.id, 1280, 720, 30, 0, 0), now);
        assert_eq!(codecs(&a.lock().unwrap()), [0, 1], "b alone decodes it once it draws");
        hub.forward(&vc, &demand(sa.id, 1280, 720, 30, 0, 0), now);
        assert_eq!(codecs(&a.lock().unwrap()), [0, 1, 0], "c never said, so it's an old client");
        hub.forward(&vc, &control(CODECS, sa.id, 1, &[]), now);
        assert_eq!(codecs(&a.lock().unwrap()), [0, 1, 0, 1]);
        hub.forward(&vc, &control(CODECS, sa.id, 0, &[]), now + Duration::from_millis(50));
        assert_eq!(codecs(&a.lock().unwrap()), [0, 1, 0, 1], "inside 100 ms it's kept but not passed on");
        hub.forward(&vc, &demand(sa.id, 1280, 720, 30, 0, 0), now + Duration::from_millis(200));
        assert_eq!(codecs(&a.lock().unwrap()), [0, 1, 0, 1, 0], "every demand repeats it, so a lost one is made good");
        hub.forward(&vc, &control(CODECS, sa.id, 1, &[]), now + Duration::from_millis(300));
        hub.leave(&vc);
        hub.leave(&vb);
        assert_eq!(codecs(&a.lock().unwrap()), [0, 1, 0, 1, 0, 1], "with nobody drawing, the last answer stands");
    }
}
