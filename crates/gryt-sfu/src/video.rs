//! `video.go` and the video half of `limits.go`: pieces of encoded frames, and a viewer's control
//! datagrams for a keyframe, a resend, the temporal layers it takes, or what it draws and how it arrives.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::hub::Member;

/// Version 2, flags, track, codec, frame u16, piece u16, pieces u16, temporal layer, a zero byte,
/// a 90 kHz timestamp u32, then the piece. Only the version and piece numbers are read.
pub const HEADER: usize = 16;
pub const MAX_PIECE: usize = 1100;
/// A frame of 4096 pieces is about 4.5 MB, room for a 4K keyframe.
pub const MAX_PIECES: u16 = 4096;

pub fn valid(b: &[u8]) -> bool {
    if b.len() <= HEADER || b.len() > HEADER + MAX_PIECE || b[0] != 2 {
        return false;
    }
    let (piece, pieces) = (u16::from_be_bytes([b[6], b[7]]), u16::from_be_bytes([b[8], b[9]]));
    pieces > 0 && pieces <= MAX_PIECES && piece < pieces
}

/// Version 3, type, track, count, the sender's video id u32, eight more bytes, then count pairs of
/// frame u16 and piece u16 for a resend. A layers request reads byte 8, a demand all eight (SFU.md).
pub const CONTROL_VERSION: u8 = 3;
const KEYFRAME: u8 = 1;
const RESEND: u8 = 2;
const LAYERS: u8 = 3;
const DEMAND: u8 = 4;
const MAX_RESEND: usize = 32;
const LAYERS_ALL: u8 = 0xff;
const LAYERS_NONE: u8 = 0xfe;
/// One keyframe request per sender and track gets through in this long, however many viewers ask.
const KEYFRAME_GAP: Duration = Duration::from_millis(300);
/// Pieces kept per sender for resends, about a second of a busy screen share.
const KEEP: usize = 4096;
/// One demand per viewer and track counts in this long; honest viewers send one a second.
const DEMAND_GAP: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PieceKey {
    track: u8,
    frame: u16,
    piece: u16,
}

pub fn piece_of(b: &[u8]) -> PieceKey {
    PieceKey { track: b[2], frame: u16::from_be_bytes([b[4], b[5]]), piece: u16::from_be_bytes([b[6], b[7]]) }
}

/// One sender's recent pieces, sender id in front, and when a keyframe was last asked of it.
#[derive(Default)]
pub struct Kept {
    ring: Vec<Option<(PieceKey, Arc<[u8]>)>>,
    next: usize,
    index: HashMap<PieceKey, usize>,
    asked: HashMap<u8, Instant>,
    /// Each viewer's latest demand, by viewer id and track, and when it came.
    demands: HashMap<(u32, u8), ([u8; 8], Instant)>,
}

impl Kept {
    /// Overwrites the oldest.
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
        KEYFRAME | LAYERS | DEMAND => count == 0 && b.len() == HEADER,
        RESEND => count > 0 && count <= MAX_RESEND && b.len() == HEADER + 4 * count,
        _ => false,
    }
}

/// Answers a viewer's request, with the hub's lock held; returns what to send once it's released.
pub fn control(room: Option<&HashMap<String, Arc<Member>>>, m: &Arc<Member>, b: &[u8], now: Instant) -> Vec<(Arc<Member>, Arc<[u8]>)> {
    if !valid_control(b) {
        return vec![];
    }
    let sender_id = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);
    let Some(sender) = room.into_iter().flat_map(|r| r.values()).find(|o| o.id == sender_id && o.id != m.id).cloned() else { return vec![] };
    let track = b[2];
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
        if kept.demands.get(&(m.id, track)).is_some_and(|(_, at)| now.saturating_duration_since(*at) < DEMAND_GAP) {
            return vec![];
        }
        kept.demands.insert((m.id, track), (b[8..16].try_into().unwrap(), now));
        let out = demand_sum(kept, track);
        drop(st);
        return vec![(sender, out)];
    }
    if b[1] == KEYFRAME {
        if kept.asked.get(&track).is_some_and(|last| now.saturating_duration_since(*last) < KEYFRAME_GAP) {
            return vec![];
        }
        kept.asked.insert(track, now);
        // From the SFU, so sender id 0 in front.
        let mut out = vec![0u8; 4];
        out.extend_from_slice(b);
        drop(st);
        return vec![(sender, out.into())];
    }
    (0..b[3] as usize)
        .filter_map(|i| {
            let at = HEADER + 4 * i;
            kept.find(&PieceKey { track, frame: u16::from_be_bytes([b[at], b[at + 1]]), piece: u16::from_be_bytes([b[at + 2], b[at + 3]]) })
        })
        .map(|out| (m.clone(), out))
        .collect()
}

/// What the sender hears about a track: how many draw it (a demand that isn't all zero), the largest
/// width, height and fps they draw, and the worst loss and delay.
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
    }
    out.into()
}

/// A viewer left the hub: each sender it had a demand with hears the new sum. Hub lock held.
pub fn viewer_left(room: &HashMap<String, Arc<Member>>, viewer: u32) -> Vec<(Arc<Member>, Arc<[u8]>)> {
    let mut sends = vec![];
    for o in room.values() {
        let mut st = o.st.lock().unwrap();
        let Some(kept) = st.video.as_mut() else { continue };
        let tracks: Vec<u8> = kept.demands.keys().filter(|(v, _)| *v == viewer).map(|(_, t)| *t).collect();
        for t in tracks {
            kept.demands.remove(&(viewer, t));
            sends.push((o.clone(), demand_sum(kept, t)));
        }
    }
    sends
}

/// Whether a viewer takes a piece from sender, by the piece's temporal layer. LAYERS_NONE is above any.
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

    fn demand(sender: u32, w: u16, h: u16, fps: u16, loss: u8, delay: u8) -> Vec<u8> {
        let mut b = control(DEMAND, sender, 0, &[]);
        for (at, v) in [(8, w), (10, h), (12, fps)] {
            b[at..at + 2].copy_from_slice(&v.to_be_bytes());
        }
        b[14..16].copy_from_slice(&[loss, delay]);
        b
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
        let got = a.lock().unwrap().clone();
        assert_eq!(got.len(), 3, "b's second inside 100 ms doesn't count");
        assert_eq!(got[0], [0, 0, 0, 0, 3, 4, 1, 1, 0, 0, 0, 0, 5, 0, 2, 208, 0, 30, 10, 3]);
        assert_eq!(got[1], [0, 0, 0, 0, 3, 4, 1, 2, 0, 0, 0, 0, 5, 0, 4, 56, 0, 60, 40, 3]);
        assert_eq!(got[2][7..], [1, 0, 0, 0, 0, 5, 0, 2, 208, 0, 30, 10, 3], "c stopped drawing");
        hub.leave(&vb);
        assert_eq!(a.lock().unwrap()[3][7..], [0; 13], "nobody draws it now");
        assert!(b.lock().unwrap().is_empty() && c.lock().unwrap().is_empty());
    }
}
