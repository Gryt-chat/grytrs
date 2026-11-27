//! Puts a sender's pieces back into frames for the decoder. A frame goes out the moment its last
//! piece lands, in order. A hole asks the SFU for the piece again, and a frame that stays broken asks
//! the sender for a keyframe, dropping everything until it arrives. Once a second each stream sends a
//! demand saying how it's arriving, for the sender's bitrate.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::video_rate::Tally;
use crate::video_wire::{self, Demand, Header, LAYERS_ALL, after};

/// How long a frame may sit with a hole before the missing pieces are asked for, and how often after.
pub const RESEND_AFTER: Duration = Duration::from_millis(15);
pub const RESEND_EVERY: Duration = Duration::from_millis(40);
/// A frame still not whole after this is lost, and the stream waits for a keyframe.
pub const GIVE_UP: Duration = Duration::from_millis(250);
/// The SFU passes on one keyframe request per sender and track in 300 ms, so asking faster is wasted.
pub const KEYFRAME_EVERY: Duration = Duration::from_millis(300);
/// Room for a GIVE_UP's worth of frames at 240 fps, so a keyframe waiting on a resend isn't cleared first.
const MAX_PENDING: usize = 64;
/// A frame number this far behind the last one delivered means the sender restarted, not a late piece.
const RESTART_GAP: u16 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub sender: u32,
    pub track: u8,
    pub codec: u8,
    pub keyframe: bool,
    pub frame: u16,
    pub timestamp: u32,
    pub data: Vec<u8>,
}

struct Partial {
    frame: u16,
    /// None for a frame none of whose pieces came, known only from the gap in frame numbers.
    head: Option<Header>,
    parts: Vec<Option<Vec<u8>>>,
    have: usize,
    seen: Instant,
    touched: Instant,
    asked: Option<Instant>,
}

impl Partial {
    fn whole(&self) -> bool {
        self.head.is_some() && self.have == self.parts.len()
    }

    fn missing(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        let unknown = self.head.is_none().then_some((self.frame, 0));
        let holes = self.parts.iter().enumerate().filter(|(_, p)| p.is_none()).map(|(i, _)| (self.frame, i as u16));
        unknown.into_iter().chain(holes)
    }
}

struct Stream {
    last: Option<u16>,
    broken: bool,
    /// The top layer asked for. Under all of them a skipped frame number may be on purpose, not a loss.
    top: u8,
    pending: Vec<Partial>,
    keyframe_asked: Option<Instant>,
    tally: Tally,
    /// The newest frame number a piece came for.
    newest: Option<u16>,
}

impl Default for Stream {
    fn default() -> Self {
        Stream { last: None, broken: true, top: LAYERS_ALL, pending: Vec::new(), keyframe_asked: None, tally: Tally::default(), newest: None }
    }
}

#[derive(Default)]
pub struct Assembler {
    streams: HashMap<(u32, u8), Stream>,
}

impl Assembler {
    /// What we asked the SFU for, so a frame the SFU skips on purpose isn't taken for a lost one.
    pub fn set_layers(&mut self, sender: u32, track: u8, top: u8) {
        self.streams.entry((sender, track)).or_default().top = top;
    }

    pub fn forget(&mut self, sender: u32) {
        self.streams.retain(|(s, _), _| *s != sender);
    }

    /// One forwarded piece, sender id already taken off. Returns the frames it finished, oldest first.
    pub fn push(&mut self, sender: u32, piece: &[u8], now: Instant) -> Vec<Frame> {
        let Some(h) = Header::parse(piece) else { return Vec::new() };
        let s = self.streams.entry((sender, h.track)).or_default();
        s.tally.received();
        if let Some(last) = s.last.filter(|last| !after(h.frame, *last)) {
            if last.wrapping_sub(h.frame) < RESTART_GAP {
                return Vec::new();
            }
            // Far behind what was delivered: the sender started its count over, so this is a new stream.
            *s = Stream { top: s.top, ..Stream::default() };
        }
        // Queueing is timed on a frame's first piece: the last can be a resend, and a broken stream completes none.
        if s.newest.is_none_or(|n| after(h.frame, n) || n.wrapping_sub(h.frame) >= RESTART_GAP) {
            s.newest = Some(h.frame);
            s.tally.arrived(h.timestamp, now);
        }
        if s.top == LAYERS_ALL && !s.broken {
            if let Some(last) = s.last.or(s.pending.last().map(|p| p.frame)) {
                let mut f = last.wrapping_add(1);
                while after(h.frame, f) && s.pending.len() < MAX_PENDING {
                    if !s.pending.iter().any(|p| p.frame == f) {
                        insert(&mut s.pending, placeholder(f, now));
                    }
                    f = f.wrapping_add(1);
                }
            }
        }
        let at = match s.pending.iter().position(|p| p.frame == h.frame) {
            Some(i) => i,
            None => insert(&mut s.pending, placeholder(h.frame, now)),
        };
        let p = &mut s.pending[at];
        if p.head.is_none() {
            p.head = Some(h);
            p.parts = vec![None; h.pieces as usize];
        }
        let ph = p.head.unwrap();
        if ph.pieces != h.pieces || ph.codec != h.codec {
            return Vec::new();
        }
        if p.parts[h.piece as usize].is_none() {
            p.parts[h.piece as usize] = Some(piece[video_wire::HEADER..].to_vec());
            p.have += 1;
        }
        p.touched = now;
        if s.pending.len() > MAX_PENDING {
            s.pending.clear();
            s.broken = true;
        }
        drain(sender, h.track, s)
    }

    /// The requests that are due: resends for holes, keyframes for broken streams. Drops frames given up on.
    pub fn poll(&mut self, now: Instant) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for (&(sender, track), s) in &mut self.streams {
            if s.pending.first().is_some_and(|p| now.duration_since(p.seen) >= GIVE_UP) {
                let lost = s.pending.remove(0);
                s.last = Some(lost.frame);
                s.broken = true;
                drain(sender, track, s);
            }
            let mut ask = Vec::new();
            for p in &mut s.pending {
                let due = p.asked.is_none_or(|a| now.duration_since(a) >= RESEND_EVERY);
                if !p.whole() && now.duration_since(p.touched) >= RESEND_AFTER && due {
                    ask.extend(p.missing());
                    p.asked = Some(now);
                }
            }
            s.tally.resent(ask.len());
            for chunk in ask.chunks(video_wire::MAX_RESEND) {
                out.push(video_wire::resend_request(sender, track, chunk));
            }
            if s.broken && s.keyframe_asked.is_none_or(|a| now.duration_since(a) >= KEYFRAME_EVERY) {
                out.push(video_wire::keyframe_request(sender, track));
                s.keyframe_asked = Some(now);
            }
            if let Some((loss, delay)) = s.tally.tick(now) {
                let all = Demand { width: 0xffff, height: 0xffff, fps: 0xffff, loss, delay };
                out.push(video_wire::demand_request(sender, track, &all));
            }
        }
        out
    }
}

fn placeholder(frame: u16, now: Instant) -> Partial {
    Partial { frame, head: None, parts: Vec::new(), have: 0, seen: now, touched: now, asked: None }
}

fn insert(pending: &mut Vec<Partial>, p: Partial) -> usize {
    let at = pending.iter().position(|q| after(q.frame, p.frame)).unwrap_or(pending.len());
    pending.insert(at, p);
    at
}

fn drain(sender: u32, track: u8, s: &mut Stream) -> Vec<Frame> {
    if let Some(k) = s.pending.iter().rposition(|p| p.whole() && p.head.unwrap().keyframe) {
        s.pending.drain(..k);
        s.broken = false;
    }
    let mut out = Vec::new();
    while let Some(p) = s.pending.first() {
        let keyframe = p.head.is_some_and(|h| h.keyframe);
        if s.broken && !keyframe {
            s.last = Some(s.pending.remove(0).frame);
            continue;
        }
        if !p.whole() {
            break;
        }
        let p = s.pending.remove(0);
        let h = p.head.unwrap();
        s.last = Some(p.frame);
        out.push(Frame {
            sender,
            track,
            codec: h.codec,
            keyframe: h.keyframe,
            frame: p.frame,
            timestamp: h.timestamp,
            data: p.parts.into_iter().flatten().flatten().collect(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_wire::{Codec, HEADER, split};

    fn frame(no: u16, keyframe: bool, size: usize) -> Vec<Vec<u8>> {
        let head = Header { keyframe, track: 1, codec: Codec::H264 as u8, frame: no, piece: 0, pieces: 1, layer: 0, timestamp: no as u32 * 3000 };
        split(head, &vec![no as u8; size]).unwrap()
    }

    fn feed(a: &mut Assembler, pieces: &[Vec<u8>], now: Instant) -> Vec<u16> {
        pieces.iter().flat_map(|p| a.push(9, p, now)).map(|f| f.frame).collect()
    }

    fn resends(requests: &[Vec<u8>]) -> Vec<(u16, u16)> {
        requests
            .iter()
            .filter(|r| r[1] == video_wire::CONTROL_RESEND)
            .flat_map(|r| r[HEADER..].chunks(4).map(|c| (u16::from_be_bytes([c[0], c[1]]), u16::from_be_bytes([c[2], c[3]]))).collect::<Vec<_>>())
            .collect()
    }

    fn keyframes(requests: &[Vec<u8>]) -> usize {
        requests.iter().filter(|r| r[1] == video_wire::CONTROL_KEYFRAME).count()
    }

    #[test]
    fn a_stream_sends_its_demand_once_a_second() {
        let mut a = Assembler::default();
        let now = Instant::now();
        assert_eq!(feed(&mut a, &frame(0, true, 10), now), vec![0]);
        feed(&mut a, &frame(2, false, 10), now);
        assert_eq!(resends(&a.poll(now + RESEND_AFTER)), vec![(1, 0)]);
        let due = a.poll(now + crate::video_rate::TICK + RESEND_AFTER);
        let d = due.iter().find(|r| r[1] == video_wire::CONTROL_DEMAND).expect("a demand");
        assert_eq!(d[..15], [3, 4, 1, 0, 0, 0, 0, 9, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 128], "one asked again for two that came");
    }

    #[test]
    fn queueing_is_timed_on_a_frames_first_piece() {
        let mut a = Assembler::default();
        let now = Instant::now();
        let ms = |n: u64| now + Duration::from_millis(n);
        feed(&mut a, &frame(0, true, 10), now);
        a.poll(now);
        let late = frame(1, false, 3000);
        assert!(late.len() > 1);
        feed(&mut a, &late[..late.len() - 1], ms(3));
        assert_eq!(feed(&mut a, &late[late.len() - 1..], ms(60)), vec![1]);
        feed(&mut a, &frame(2, false, 10), ms(6));
        let d = a.poll(ms(1000)).into_iter().find(|r| r[1] == video_wire::CONTROL_DEMAND).expect("a demand");
        assert_eq!(d[15], 0, "a last piece resent read as queueing");
    }

    #[test]
    fn a_sender_that_starts_its_count_over_is_a_new_stream() {
        let mut a = Assembler::default();
        let now = Instant::now();
        assert_eq!(feed(&mut a, &frame(5000, true, 10), now), vec![5000]);
        assert_eq!(feed(&mut a, &frame(5001, false, 10), now), vec![5001]);
        assert!(feed(&mut a, &frame(4990, false, 10), now).is_empty(), "a late frame is still dropped");
        assert!(feed(&mut a, &frame(1, false, 10), now).is_empty(), "the restart waits for its keyframe");
        assert_eq!(keyframes(&a.poll(now)), 1);
        assert_eq!(feed(&mut a, &frame(2, true, 10), now), vec![2]);
        assert_eq!(feed(&mut a, &frame(3, false, 10), now), vec![3]);
    }

    #[test]
    fn a_whole_frame_goes_out_on_its_last_piece() {
        let mut a = Assembler::default();
        let now = Instant::now();
        let key = frame(0, true, 2500);
        assert!(feed(&mut a, &key[..2], now).is_empty());
        let out = a.push(9, &key[2], now);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].data, vec![0; 2500]);
        assert!(out[0].keyframe);
        assert_eq!(feed(&mut a, &frame(1, false, 10), now), vec![1]);
    }

    #[test]
    fn nothing_goes_out_before_the_first_keyframe() {
        let mut a = Assembler::default();
        let now = Instant::now();
        assert!(feed(&mut a, &frame(4, false, 10), now).is_empty());
        assert_eq!(keyframes(&a.poll(now)), 1);
        assert_eq!(keyframes(&a.poll(now + KEYFRAME_EVERY / 2)), 0, "asked again inside the SFU's gap");
        assert_eq!(feed(&mut a, &frame(5, true, 10), now), vec![5]);
        assert_eq!(keyframes(&a.poll(now + KEYFRAME_EVERY)), 0, "asked once the keyframe came");
    }

    #[test]
    fn a_hole_is_asked_for_and_the_frames_behind_it_wait() {
        let mut a = Assembler::default();
        let now = Instant::now();
        feed(&mut a, &frame(0, true, 10), now);
        let one = frame(1, false, 3000);
        assert!(feed(&mut a, &[one[0].clone(), one[2].clone()], now).is_empty());
        assert!(feed(&mut a, &frame(2, false, 10), now).is_empty(), "frame 2 jumped the hole in frame 1");
        assert!(resends(&a.poll(now)).is_empty(), "asked before the hole had time to fill");
        assert_eq!(resends(&a.poll(now + RESEND_AFTER)), vec![(1, 1)]);
        assert!(resends(&a.poll(now + RESEND_AFTER + RESEND_EVERY / 2)).is_empty(), "asked twice too soon");
        assert_eq!(feed(&mut a, &one[1..2], now + RESEND_AFTER), vec![1, 2]);
    }

    #[test]
    fn a_frame_that_never_came_is_asked_for_by_its_first_piece() {
        let mut a = Assembler::default();
        let now = Instant::now();
        feed(&mut a, &frame(0, true, 10), now);
        assert!(feed(&mut a, &frame(3, false, 10), now).is_empty());
        assert_eq!(resends(&a.poll(now + RESEND_AFTER)), vec![(1, 0), (2, 0)]);
        assert!(feed(&mut a, &frame(1, false, 10), now).len() == 1);
        assert_eq!(feed(&mut a, &frame(2, false, 10), now), vec![2, 3]);
    }

    #[test]
    fn a_capped_viewer_takes_skipped_frame_numbers_as_skipped() {
        let mut a = Assembler::default();
        let now = Instant::now();
        a.set_layers(9, 1, 0);
        feed(&mut a, &frame(0, true, 10), now);
        assert_eq!(feed(&mut a, &frame(4, false, 10), now), vec![4]);
        assert!(a.poll(now + GIVE_UP).is_empty());
    }

    #[test]
    fn a_lost_frame_drops_the_rest_until_a_keyframe() {
        let mut a = Assembler::default();
        let now = Instant::now();
        feed(&mut a, &frame(0, true, 10), now);
        let one = frame(1, false, 3000);
        feed(&mut a, &one[..1], now);
        feed(&mut a, &frame(2, false, 10), now);
        assert_eq!(keyframes(&a.poll(now + GIVE_UP)), 1);
        assert!(feed(&mut a, &frame(3, false, 10), now + GIVE_UP).is_empty(), "decoded past a lost frame");
        assert!(feed(&mut a, &one[1..], now + GIVE_UP).is_empty(), "the lost frame came back to life");
        assert_eq!(feed(&mut a, &frame(4, true, 10), now + GIVE_UP), vec![4]);
        assert_eq!(feed(&mut a, &frame(5, false, 10), now + GIVE_UP), vec![5]);
    }

    #[test]
    fn a_keyframe_with_a_hole_survives_the_frames_queued_behind_it() {
        let mut a = Assembler::default();
        let now = Instant::now();
        let key = frame(0, true, 3000);
        feed(&mut a, &[key[0].clone(), key[2].clone()], now);
        for no in 1..=20 {
            assert!(feed(&mut a, &frame(no, false, 10), now).is_empty(), "decoded past a keyframe with a hole");
        }
        assert_eq!(resends(&a.poll(now + RESEND_AFTER)), vec![(0, 1)]);
        assert_eq!(feed(&mut a, &key[1..2], now + RESEND_AFTER), (0..=20).collect::<Vec<_>>());
    }

    #[test]
    fn a_keyframe_skips_what_was_still_missing() {
        let mut a = Assembler::default();
        let now = Instant::now();
        feed(&mut a, &frame(0, true, 10), now);
        feed(&mut a, &frame(1, false, 3000)[..1], now);
        assert_eq!(feed(&mut a, &frame(2, true, 10), now), vec![2]);
        assert!(a.poll(now + GIVE_UP).is_empty(), "still asking about a frame the keyframe replaced");
    }

    #[test]
    fn duplicates_and_late_pieces_are_ignored() {
        let mut a = Assembler::default();
        let now = Instant::now();
        let key = frame(0, true, 10);
        assert_eq!(feed(&mut a, &key, now), vec![0]);
        assert!(feed(&mut a, &key, now).is_empty());
        assert_eq!(feed(&mut a, &frame(1, false, 10), now), vec![1]);
    }

    #[test]
    fn frame_numbers_wrap() {
        let mut a = Assembler::default();
        let now = Instant::now();
        assert_eq!(feed(&mut a, &frame(65535, true, 10), now), vec![65535]);
        assert_eq!(feed(&mut a, &frame(0, false, 10), now), vec![0]);
    }

    #[test]
    fn senders_and_tracks_are_kept_apart() {
        let mut a = Assembler::default();
        let now = Instant::now();
        feed(&mut a, &frame(0, true, 10), now);
        assert!(a.push(8, &frame(1, false, 10)[0], now).is_empty(), "another sender's delta decoded on ours");
        a.forget(9);
        assert!(feed(&mut a, &frame(1, false, 10), now).is_empty(), "a forgotten sender carried on");
    }
}
