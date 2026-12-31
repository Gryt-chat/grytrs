// Sound as web players get it: a head that says what's inside, then parts with a few seconds of Opus packets each.
use std::ops::Range;

use crate::fmp4::Piece;

const MAX_WAITING: usize = 16 << 20;

const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_a966;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
// What can follow a part, for one that doesn't say how long it is.
const NEXT: [u32; 7] = [CLUSTER, 0x1c53_bb6b, 0x1254_c367, 0x1043_a770, 0x1941_a469, 0x114d_9b74, 0x1a45_dfa3];

// A number that says itself how long it is. None when it isn't all there.
fn number(b: &[u8], at: usize, keep: bool) -> Option<(u64, usize)> {
    let first = *b.get(at)?;
    let long = first.leading_zeros() as usize + 1;
    let bytes = b.get(at..at + long).filter(|_| long <= 8)?;
    let all = bytes.iter().fold(0u64, |n, v| n << 8 | u64::from(*v));
    Some((if keep { all } else { all & !(1 << (7 * long)) }, long))
}

struct Element {
    id: u32,
    inside: usize,
    // None when it goes on until something else comes.
    end: Option<usize>,
}

fn element(b: &[u8], at: usize) -> Option<Element> {
    let (id, a) = number(b, at, true)?;
    let (size, c) = number(b, at + a, false)?;
    let inside = at + a + c;
    let end = if size == (1 << (7 * c)) - 1 { None } else { Some(inside.checked_add(usize::try_from(size).ok()?)?) };
    Some(Element { id: u32::try_from(id).ok()?, inside, end })
}

fn inside(b: &[u8], within: Range<usize>) -> impl Iterator<Item = (u32, Range<usize>)> {
    let mut at = within.start;
    std::iter::from_fn(move || {
        let e = element(b, at).filter(|e| at < within.end && e.inside <= within.end)?;
        let end = e.end.unwrap_or(within.end).min(within.end);
        at = end;
        Some((e.id, e.inside..end))
    })
}

fn find(b: &[u8], within: Range<usize>, id: u32) -> Option<Range<usize>> {
    inside(b, within).find(|(i, _)| *i == id).map(|(_, r)| r)
}

fn plain(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |n, v| n << 8 | u64::from(*v))
}

// Players are handed any number of bytes at a time. This finds the whole pieces in them.
#[derive(Default)]
pub struct Cutter {
    waiting: Vec<u8>,
}

enum Whole {
    Ends(usize),
    Later,
    Never,
}

impl Cutter {
    pub fn clear(&mut self) {
        self.waiting.clear();
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Piece> {
        self.waiting.extend_from_slice(bytes);
        let mut out = vec![];
        let (mut from, mut at) = (0, 0);
        while at < self.waiting.len() {
            let Some(e) = element(&self.waiting, at) else {
                if self.waiting.len() - at > 16 {
                    self.waiting.clear();
                    return out;
                }
                break;
            };
            // Everything else is in here, so it's gone into.
            if e.id == SEGMENT {
                at = e.inside;
                continue;
            }
            let end = match self.end_of(&e) {
                Whole::Ends(end) => end,
                Whole::Later => break,
                Whole::Never => {
                    self.waiting.clear();
                    return out;
                }
            };
            match e.id {
                TRACKS => {
                    out.push(Piece::Head(self.waiting[from..end].to_vec()));
                    from = end;
                }
                CLUSTER => {
                    out.push(Piece::Part(self.waiting[at..end].to_vec()));
                    from = end;
                }
                _ => {}
            }
            at = end;
        }
        self.waiting.drain(..from);
        if self.waiting.len() > MAX_WAITING {
            self.waiting.clear();
        }
        out
    }

    fn end_of(&self, e: &Element) -> Whole {
        let b = &self.waiting;
        if let Some(end) = e.end {
            return if end - e.inside > MAX_WAITING { Whole::Never } else if end <= b.len() { Whole::Ends(end) } else { Whole::Later };
        }
        let mut at = e.inside;
        while let Some(c) = element(b, at) {
            match c.end {
                _ if NEXT.contains(&c.id) => return Whole::Ends(at),
                Some(end) if end <= b.len() => at = end,
                Some(_) => return Whole::Later,
                None => return Whole::Never,
            }
        }
        Whole::Later
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    track: u64,
    // Seconds in one tick.
    tick: f64,
}

// None for anything but Opus, and for protected sound.
pub fn head(b: &[u8]) -> Option<Head> {
    // The segment has no end here, so what's in it is looked for one by one.
    let (mut at, mut tick, mut track) = (0, 0.001, None);
    while let Some(e) = element(b, at) {
        let end = e.end.unwrap_or(b.len()).min(b.len());
        match e.id {
            SEGMENT => {
                at = e.inside;
                continue;
            }
            INFO => tick = find(b, e.inside..end, 0x2a_d7b1).map_or(tick, |r| plain(&b[r]) as f64 / 1e9),
            TRACKS => {
                track = inside(b, e.inside..end).filter(|(id, _)| *id == 0xae).find_map(|(_, t)| {
                    let opus = find(b, t.clone(), 0x86).is_some_and(|c| &b[c] == b"A_OPUS");
                    (opus && find(b, t.clone(), 0x6d80).is_none()).then(|| find(b, t, 0xd7).map(|r| plain(&b[r])))?
                });
            }
            _ => {}
        }
        if end <= at {
            break;
        }
        at = end;
    }
    track.filter(|_| tick > 0.0).map(|track| Head { track, tick })
}

// One Opus packet: when it's heard, for how long, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub time: f64,
    pub long: f64,
    pub bytes: Range<usize>,
}

// How long a packet lasts, which its first two bytes say.
fn lasts(b: &[u8]) -> Option<f64> {
    let first = *b.first()?;
    let ms = match first >> 3 {
        c @ 0..=11 => [10.0, 20.0, 40.0, 60.0][usize::from(c & 3)],
        c @ 12..=15 => [10.0, 20.0][usize::from(c & 1)],
        c => [2.5, 5.0, 10.0, 20.0][usize::from(c & 3)],
    };
    let many = match first & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => b.get(1)? & 0x3f,
    };
    Some(ms * f64::from(many) / 1000.0)
}

pub fn packets(h: &Head, b: &[u8]) -> Option<Vec<Packet>> {
    let e = element(b, 0).filter(|e| e.id == CLUSTER)?;
    let within = e.inside..e.end.unwrap_or(b.len()).min(b.len());
    let start = plain(&b[find(b, within.clone(), 0xe7)?]) as f64;
    let mut out = vec![];
    for (id, r) in inside(b, within) {
        let block = match id {
            0xa3 => r,
            0xa0 => find(b, r, 0xa1)?,
            _ => continue,
        };
        let (track, n) = number(b, block.start, false)?;
        let [a, c, flags] = *b.get(block.start + n..block.start + n + 3)? else { return None };
        // Several packets in one block isn't something sites do with Opus.
        if track != h.track || flags & 0x06 != 0 {
            continue;
        }
        let bytes = block.start + n + 3..block.end;
        let Some(long) = b.get(bytes.clone()).and_then(lasts) else { continue };
        out.push(Packet { time: (start + f64::from(i16::from_be_bytes([a, c]))) * h.tick, long, bytes });
    }
    Some(out)
}

pub fn span(p: &[Packet]) -> Option<(f64, f64)> {
    let last = p.last()?;
    Some((p.first()?.time, last.time + last.long))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two seconds of one tone made with ffmpeg, a new part each half second.
    const SOUND: &[u8] = include_bytes!("../tests/sound.webm");

    #[test]
    fn sound_is_cut_the_same_however_it_arrives() {
        let whole = Cutter::default().push(SOUND);
        assert!(matches!(whole[0], Piece::Head(_)) && whole.len() > 2, "{}", whole.len());
        for step in [1, 7, 1000] {
            let mut c = Cutter::default();
            assert_eq!(SOUND.chunks(step).flat_map(|b| c.push(b)).collect::<Vec<_>>(), whole, "{step} at a time");
        }
    }

    #[test]
    fn every_packet_has_its_time() {
        let pieces = Cutter::default().push(SOUND);
        let Piece::Head(h) = &pieces[0] else { panic!() };
        let h = head(h).unwrap();
        let all: Vec<Packet> = pieces[1..].iter().flat_map(|p| match p { Piece::Part(b) => packets(&h, b).unwrap(), Piece::Head(_) => panic!() }).collect();
        assert!((100..=102).contains(&all.len()) && all.iter().all(|p| p.long == 0.02 && !p.bytes.is_empty()), "{}", all.len());
        assert!(all.windows(2).all(|p| (p[1].time - p[0].time - 0.02).abs() < 0.0015));
        let (from, to) = span(&all).unwrap();
        assert!(from.abs() < 0.01 && (to - 2.0).abs() < 0.03, "{from} {to}");
    }

    #[test]
    fn a_part_that_does_not_say_how_long_it_is_ends_where_the_next_one_starts() {
        let pieces = Cutter::default().push(SOUND);
        let Piece::Part(b) = &pieces[1] else { panic!() };
        let e = element(b, 0).unwrap();
        let open = |b: &[u8]| [&CLUSTER.to_be_bytes()[..], &[0xff], &b[e.inside..]].concat();
        let two = [open(b), open(b)].concat();
        let got = Cutter::default().push(&two);
        assert_eq!(got, [Piece::Part(open(b))], "the last one can still go on");
        let h = Head { track: 1, tick: 0.001 };
        assert_eq!(packets(&h, &open(b)).unwrap().len(), packets(&h, b).unwrap().len());
    }

    #[test]
    fn broken_sound_is_refused_and_never_crashes() {
        let pieces = Cutter::default().push(SOUND);
        let (Piece::Head(h), Piece::Part(p)) = (&pieces[0], &pieces[1]) else { panic!() };
        let good = head(h).unwrap();
        for cut in 0..p.len() {
            let _ = packets(&good, &p[..cut]);
        }
        for (b, sound) in [(h, false), (p, true)] {
            for at in 0..b.len() {
                let mut bad = b.clone();
                bad[at] ^= 0xff;
                let _ = if sound { packets(&good, &bad).map(|_| ()) } else { head(&bad).map(|_| ()) };
                Cutter::default().push(&bad);
            }
        }
        for b in [&b""[..], b"\0", b"\xff\xff\xff\xff\xff\xff", &[0x1a; 40]] {
            assert!(head(b).is_none() && packets(&good, b).is_none() && Cutter::default().push(b).is_empty());
        }
    }
}
