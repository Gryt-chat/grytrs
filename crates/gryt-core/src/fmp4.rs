// Films as web players get them: a head that says what's inside, then parts of a few seconds each.
use std::ops::Range;

use crate::video_wire::Codec;

const MAX_WAITING: usize = 64 << 20;

fn number(b: &[u8], at: usize, long: usize) -> Option<u64> {
    b.get(at..at + long).map(|b| b.iter().fold(0, |n, v| n << 8 | u64::from(*v)))
}

// The boxes in here, by name, with where their insides are.
fn boxes(b: &[u8], within: Range<usize>) -> Vec<([u8; 4], Range<usize>)> {
    let (mut out, mut at) = (vec![], within.start);
    while at + 8 <= within.end {
        let (Some(size), Some(name)) = (number(b, at, 4), b.get(at + 4..at + 8)) else { break };
        let (head, size) = if size == 1 { (16, number(b, at + 8, 8).unwrap_or(0) as usize) } else { (8, size as usize) };
        let Some(end) = at.checked_add(size).filter(|e| size >= head && *e <= within.end) else { break };
        out.push((name.try_into().expect("four bytes"), at + head..end));
        at = end;
    }
    out
}

fn find(b: &[u8], within: Range<usize>, path: &[&[u8; 4]]) -> Option<Range<usize>> {
    path.iter().try_fold(within, |r, name| boxes(b, r).into_iter().find(|(n, _)| n == *name).map(|(_, r)| r))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Head(Vec<u8>),
    Part(Vec<u8>),
}

// Players are handed any number of bytes at a time. This finds the whole pieces in them.
#[derive(Default)]
pub struct Cutter {
    waiting: Vec<u8>,
}

impl Cutter {
    pub fn clear(&mut self) {
        self.waiting.clear();
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Piece> {
        self.waiting.extend_from_slice(bytes);
        let mut out = vec![];
        let (mut from, mut at) = (0, 0);
        while let Some(size) = number(&self.waiting, at, 4) {
            let size = if size == 1 { number(&self.waiting, at + 8, 8).unwrap_or(0) } else { size } as usize;
            if size < 8 || size > MAX_WAITING {
                self.waiting.clear();
                return out;
            }
            let Some(name) = self.waiting.get(at + 4..at + 8).filter(|_| at + size <= self.waiting.len()) else { break };
            let kind = match name {
                b"moov" => Some(Piece::Head as fn(Vec<u8>) -> Piece),
                b"mdat" => Some(Piece::Part as fn(Vec<u8>) -> Piece),
                _ => None,
            };
            at += size;
            if let Some(kind) = kind {
                out.push(kind(self.waiting[from..at].to_vec()));
                from = at;
            }
        }
        self.waiting.drain(..from);
        if self.waiting.len() > MAX_WAITING {
            self.waiting.clear();
        }
        out
    }
}

// What the head says about the picture. None for sound, for protected films, and for what isn't H.264 or AV1.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub track: u32,
    pub scale: u32,
    pub size: (u32, u32),
    pub codec: Codec,
    // What a decoder needs before anything else, as it takes it.
    pub sets: Vec<u8>,
    length: usize,
    long: u32,
    big: u32,
    flags: u32,
}

const START: [u8; 4] = [0, 0, 0, 1];

pub fn head(b: &[u8]) -> Option<Head> {
    let moov = find(b, 0..b.len(), &[b"moov"])?;
    let trak = boxes(b, moov.clone()).into_iter().filter(|(n, _)| n == b"trak").find(|(_, t)| find(b, t.clone(), &[b"mdia", b"hdlr"]).is_some_and(|h| b.get(h.start + 8..h.start + 12) == Some(b"vide")))?.1;
    let tkhd = find(b, trak.clone(), &[b"tkhd"])?;
    let track = number(b, tkhd.start + if b[tkhd.start] == 1 { 20 } else { 12 }, 4)? as u32;
    let mdhd = find(b, trak.clone(), &[b"mdia", b"mdhd"])?;
    let scale = number(b, mdhd.start + if b[mdhd.start] == 1 { 20 } else { 12 }, 4)? as u32;
    let stsd = find(b, trak, &[b"mdia", b"minf", b"stbl", b"stsd"])?;
    let (kind, entry) = boxes(b, stsd.start + 8..stsd.end).into_iter().find(|(n, _)| [b"avc1", b"avc3", b"av01"].contains(&n))?;
    let codec = if &kind == b"av01" { Codec::Av1 } else { Codec::H264 };
    let size = (number(b, entry.start + 24, 2)? as u32, number(b, entry.start + 26, 2)? as u32);
    let set = b.get(find(b, entry.start + 78..entry.end, &[if codec == Codec::Av1 { b"av1C" } else { b"avcC" }])?)?;
    let (mut sets, mut at) = (vec![], 5);
    if codec == Codec::Av1 {
        sets = set.get(4..)?.to_vec();
    }
    for mask in if codec == Codec::Av1 { &[][..] } else { &[0x1f, 0xff] } {
        let many = set.get(at)? & mask;
        at += 1;
        for _ in 0..many {
            let long = number(set, at, 2)? as usize;
            sets.extend_from_slice(&START);
            sets.extend_from_slice(set.get(at + 2..at + 2 + long)?);
            at += 2 + long;
        }
    }
    let trex = find(b, moov, &[b"mvex"]).and_then(|m| boxes(b, m).into_iter().find(|(n, r)| n == b"trex" && number(b, r.start + 4, 4) == Some(u64::from(track))).map(|(_, r)| r));
    let or = |at: usize| trex.as_ref().and_then(|t| number(b, t.start + at, 4)).unwrap_or(0) as u32;
    (scale > 0).then_some(Head { track, scale, size, codec, sets, length: usize::from(set.get(4)? & 3) + 1, long: or(12), big: or(16), flags: or(20) })
}

// One picture: when it's shown, where its bytes are, and whether it needs none before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub time: f64,
    pub long: f64,
    pub bytes: Range<usize>,
    pub whole: bool,
}

pub fn samples(h: &Head, b: &[u8]) -> Option<Vec<Sample>> {
    let (moof_at, moof) = {
        let mut at = 0;
        let all = boxes(b, 0..b.len());
        let found = all.into_iter().find_map(|(n, r)| {
            let start = std::mem::replace(&mut at, r.end);
            (&n == b"moof").then_some((start, r))
        })?;
        found
    };
    let traf = boxes(b, moof).into_iter().filter(|(n, _)| n == b"traf").find(|(_, t)| find(b, t.clone(), &[b"tfhd"]).and_then(|h| number(b, h.start + 4, 4)) == Some(u64::from(h.track)))?.1;
    let tfhd = find(b, traf.clone(), &[b"tfhd"])?;
    let on = number(b, tfhd.start + 1, 3)?;
    let mut at = tfhd.start + 8;
    let mut take = |bit: u64, long: usize| {
        (on & bit != 0).then(|| {
            let v = number(b, at, long);
            at += long;
            v
        })
    };
    let base = take(0x1, 8).flatten().unwrap_or(moof_at as u64) as usize;
    take(0x2, 4);
    let long = take(0x8, 4).flatten().map_or(h.long, |v| v as u32);
    let big = take(0x10, 4).flatten().map_or(h.big, |v| v as u32);
    let flags = take(0x20, 4).flatten().map_or(h.flags, |v| v as u32);
    let tfdt = find(b, traf.clone(), &[b"tfdt"])?;
    let mut time = number(b, tfdt.start + 4, if b[tfdt.start] == 1 { 8 } else { 4 })? as i64;
    let (mut out, mut place) = (vec![], base);
    for (_, r) in boxes(b, traf).into_iter().filter(|(n, _)| n == b"trun") {
        let on = number(b, r.start + 1, 3)?;
        let many = number(b, r.start + 4, 4)?;
        let mut at = r.start + 8;
        let mut take = |bit: u64| {
            (on & bit != 0).then(|| {
                let v = number(b, at, 4).map(|v| v as u32);
                at += 4;
                v
            })
        };
        if let Some(from) = take(0x1).flatten() {
            place = base.checked_add_signed(from as i32 as isize)?;
        }
        let first = take(0x4).flatten();
        for i in 0..many.min(100_000) {
            let long = take(0x100).map_or(Some(long), |v| v)?;
            let big = take(0x200).map_or(Some(big), |v| v)? as usize;
            let own = take(0x400).flatten();
            let later = take(0x800).flatten().unwrap_or(0) as i32;
            let flags = own.or(first.filter(|_| i == 0)).unwrap_or(flags);
            let bytes = place..place.checked_add(big).filter(|e| *e <= b.len())?;
            place = bytes.end;
            let scale = f64::from(h.scale);
            out.push(Sample { time: (time + i64::from(later)) as f64 / scale, long: f64::from(long) / scale, bytes, whole: flags & 0x1_0000 == 0 });
            time += i64::from(long);
        }
    }
    Some(out)
}

// When a part starts and ends.
pub fn span(s: &[Sample]) -> Option<(f64, f64)> {
    let from = s.iter().map(|s| s.time).min_by(f64::total_cmp)?;
    let to = s.iter().map(|s| s.time + s.long).max_by(f64::total_cmp)?;
    Some((from, to))
}

// A picture's bytes the way decoders take them. A whole one brings what's needed to start from it.
pub fn picture(h: &Head, part: &[u8], s: &Sample) -> Option<Vec<u8>> {
    let mut rest = part.get(s.bytes.clone())?;
    let mut out = if s.whole { h.sets.clone() } else { vec![] };
    if h.codec == Codec::Av1 {
        out.extend_from_slice(rest);
        return Some(out);
    }
    while rest.len() > h.length {
        let long = number(rest, 0, h.length)? as usize;
        out.extend_from_slice(&START);
        out.extend_from_slice(rest.get(h.length..h.length + long)?);
        rest = &rest[h.length + long..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Two seconds made with ffmpeg: 64x32, 10 pictures a second with some that need later ones, a new part each second.
    const FILM: &[u8] = include_bytes!("../tests/film.mp4");

    #[test]
    fn a_film_is_cut_the_same_however_it_arrives() {
        let whole = Cutter::default().push(FILM);
        let parts = whole.iter().filter(|p| matches!(p, Piece::Part(_))).count();
        assert!(matches!(whole[0], Piece::Head(_)) && parts == 2, "{parts}");
        for step in [1, 7, 1000] {
            let mut c = Cutter::default();
            assert_eq!(FILM.chunks(step).flat_map(|b| c.push(b)).collect::<Vec<_>>(), whole, "{step} at a time");
        }
        assert!(Cutter::default().push(&[0, 0, 0, 2, 1, 1, 1, 1]).is_empty(), "not a film");
    }

    #[test]
    fn every_picture_has_its_time_and_can_be_started_from_a_whole_one() {
        let pieces = Cutter::default().push(FILM);
        let Piece::Head(h) = &pieces[0] else { panic!() };
        let h = head(h).unwrap();
        assert_eq!((h.size, h.sets[..4].to_vec(), h.sets[4] & 0x1f), ((64, 32), START.to_vec(), 7));
        let mut all = vec![];
        for p in &pieces[1..] {
            let Piece::Part(b) = p else { panic!() };
            let s = samples(&h, b).unwrap();
            assert!(s[0].whole && s.len() == 10 && s.iter().filter(|s| s.whole).count() == 1);
            assert!(s.windows(2).any(|p| p[1].time < p[0].time), "some come before they're shown");
            assert_eq!(picture(&h, b, &s[0]).unwrap()[4] & 0x1f, 7, "starts with the sets");
            assert_ne!(picture(&h, b, &s[1]).unwrap()[4] & 0x1f, 7);
            all.push(span(&s).unwrap());
        }
        assert!((all[0].1 - all[1].0).abs() < 0.01 && (all[1].1 - all[0].0 - 2.0).abs() < 0.01, "{all:?}");
    }

    #[test]
    fn av1_is_read_too() {
        let pieces = Cutter::default().push(include_bytes!("../tests/av1.mp4"));
        let (Piece::Head(h), Piece::Part(p)) = (&pieces[0], &pieces[1]) else { panic!() };
        let h = head(h).unwrap();
        let s = samples(&h, p).unwrap();
        assert!(h.codec == Codec::Av1 && h.size == (64, 64) && !h.sets.is_empty() && s[0].whole);
        assert_eq!(picture(&h, p, &s[1]).unwrap(), p[s[1].bytes.clone()]);
    }

    #[test]
    fn broken_films_are_refused_and_never_crash() {
        let pieces = Cutter::default().push(FILM);
        let (Piece::Head(h), Piece::Part(p)) = (&pieces[0], &pieces[1]) else { panic!() };
        let good = head(h).unwrap();
        for cut in 0..h.len() {
            let _ = head(&h[..cut]);
        }
        for cut in (0..p.len()).step_by(3) {
            if let Some(s) = samples(&good, &p[..cut]) {
                s.iter().for_each(|s| drop(picture(&good, &p[..cut], s)));
            }
        }
        for at in 0..p.len().min(900) {
            let mut bad = p.clone();
            bad[at] ^= 0xff;
            if let Some(s) = samples(&good, &bad) {
                s.iter().for_each(|s| drop(picture(&good, &bad, s)));
            }
        }
        for at in 0..h.len() {
            let mut bad = h.clone();
            bad[at] ^= 0xff;
            let _ = head(&bad);
        }
    }
}
