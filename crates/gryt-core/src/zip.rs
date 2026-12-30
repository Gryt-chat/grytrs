use crate::lang::tr;
use crate::trf;
use std::io::{Read, Seek, SeekFrom};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadDeflate;

struct Bits<'a> {
    data: &'a [u8],
    limit: usize,
    pos: usize,
    buf: u32,
    cnt: u32,
}

impl Bits<'_> {
    fn bits(&mut self, n: u32) -> Result<u32, BadDeflate> {
        while self.cnt < n {
            let b = *self.data.get(self.pos).ok_or(BadDeflate)?;
            self.pos += 1;
            self.buf |= u32::from(b) << self.cnt;
            self.cnt += 8;
        }
        let v = self.buf & ((1u32 << n) - 1);
        self.buf = if n == 32 { 0 } else { self.buf >> n };
        self.cnt -= n;
        Ok(v)
    }
}

struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

fn huffman(lengths: &[u8]) -> (Huffman, i32) {
    let mut count = [0u16; 16];
    for &l in lengths {
        count[l as usize] += 1;
    }
    let mut left: i32 = 1;
    for len in 1..16 {
        left <<= 1;
        left -= i32::from(count[len]);
        if left < 0 {
            return (Huffman { count, symbol: Vec::new() }, left);
        }
    }
    let mut offs = [0u16; 16];
    for len in 1..15 {
        offs[len + 1] = offs[len] + count[len];
    }
    let mut symbol = vec![0u16; lengths.len()];
    for (s, &l) in lengths.iter().enumerate() {
        if l != 0 {
            symbol[offs[l as usize] as usize] = s as u16;
            offs[l as usize] += 1;
        }
    }
    (Huffman { count, symbol }, if count[0] as usize == lengths.len() { 0 } else { left })
}

fn usable(lengths: &[u8], code_lengths: bool) -> Result<Huffman, BadDeflate> {
    let (h, left) = huffman(lengths);
    let max = (1..16).rev().find(|&l| h.count[l] != 0).unwrap_or(0);
    if left < 0 || (left > 0 && max != 0 && (code_lengths || max != 1)) {
        return Err(BadDeflate);
    }
    Ok(h)
}

fn decode(b: &mut Bits, h: &Huffman) -> Result<u16, BadDeflate> {
    let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
    for len in 1..16 {
        code |= b.bits(1)? as i32;
        let count = i32::from(h.count[len]);
        if code - count < first {
            return Ok(h.symbol[(index + (code - first)) as usize]);
        }
        index += count;
        first += count;
        first <<= 1;
        code <<= 1;
    }
    Err(BadDeflate)
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn codes(b: &mut Bits, out: &mut Vec<u8>, lit: &Huffman, dist: &Huffman) -> Result<(), BadDeflate> {
    loop {
        if out.len() > b.limit {
            return Err(BadDeflate);
        }
        let sym = decode(b, lit)? as usize;
        match sym {
            0..=255 => out.push(sym as u8),
            256 => return Ok(()),
            257..=285 => {
                let s = sym - 257;
                let len = LBASE[s] as usize + b.bits(u32::from(LEXT[s]))? as usize;
                let d = decode(b, dist)? as usize;
                if d >= 30 {
                    return Err(BadDeflate);
                }
                let back = DBASE[d] as usize + b.bits(u32::from(DEXT[d]))? as usize;
                if back > out.len() {
                    return Err(BadDeflate);
                }
                let from = out.len() - back;
                for i in 0..len {
                    out.push(out[from + i]);
                }
            }
            _ => return Err(BadDeflate),
        }
    }
}

pub fn inflate(data: &[u8]) -> Result<Vec<u8>, BadDeflate> {
    inflate_at_most(data, usize::MAX)
}

// A few KB can inflate to gigabytes, so stop past what the entry says it holds.
pub fn inflate_at_most(data: &[u8], limit: usize) -> Result<Vec<u8>, BadDeflate> {
    let mut b = Bits { data, limit, pos: 0, buf: 0, cnt: 0 };
    let mut out = Vec::new();
    loop {
        let last = b.bits(1)?;
        match b.bits(2)? {
            0 => {
                b.buf = 0;
                b.cnt = 0;
                let len = b.bits(16)?;
                if b.bits(16)? != !len & 0xffff {
                    return Err(BadDeflate);
                }
                let end = b.pos + len as usize;
                out.extend_from_slice(data.get(b.pos..end).ok_or(BadDeflate)?);
                b.pos = end;
                if out.len() > limit {
                    return Err(BadDeflate);
                }
            }
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let (lit, _) = huffman(&l);
                let (dist, _) = huffman(&[5u8; 30]);
                codes(&mut b, &mut out, &lit, &dist)?;
            }
            2 => {
                let nlen = b.bits(5)? as usize + 257;
                let ndist = b.bits(5)? as usize + 1;
                let ncode = b.bits(4)? as usize + 4;
                if nlen > 286 || ndist > 30 {
                    return Err(BadDeflate);
                }
                let mut cl = [0u8; 19];
                for &i in &ORDER[..ncode] {
                    cl[i] = b.bits(3)? as u8;
                }
                let lencode = usable(&cl, true)?;
                let mut lengths = vec![0u8; nlen + ndist];
                let mut i = 0;
                while i < nlen + ndist {
                    let sym = decode(&mut b, &lencode)?;
                    if sym < 16 {
                        lengths[i] = sym as u8;
                        i += 1;
                        continue;
                    }
                    let (value, times) = match sym {
                        16 => (*lengths.get(i.wrapping_sub(1)).ok_or(BadDeflate)?, 3 + b.bits(2)?),
                        17 => (0, 3 + b.bits(3)?),
                        _ => (0, 11 + b.bits(7)?),
                    };
                    if i + times as usize > nlen + ndist {
                        return Err(BadDeflate);
                    }
                    lengths[i..i + times as usize].fill(value);
                    i += times as usize;
                }
                if lengths[256] == 0 {
                    return Err(BadDeflate);
                }
                let lit = usable(&lengths[..nlen], false)?;
                let dist = usable(&lengths[nlen..], false)?;
                codes(&mut b, &mut out, &lit, &dist)?;
            }
            _ => return Err(BadDeflate),
        }
        if last == 1 {
            return if b.pos == data.len() { Ok(out) } else { Err(BadDeflate) };
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZipError {
    NotZip,
    TooBig,
    Truncated,
    Missing(String),
    Damaged(String),
    Packing(String),
    Inflate,
    Io(String),
}

impl std::fmt::Display for ZipError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::NotZip => f.write_str(tr("That file isn't a zip.")),
            Self::TooBig => f.write_str(tr("That zip is too big to read here.")),
            Self::Truncated => f.write_str(tr("That zip is cut short.")),
            Self::Missing(n) => f.write_str(&trf!("{file} isn't in the zip.", file = n)),
            Self::Damaged(n) => f.write_str(&trf!("{file} is damaged in the zip.", file = n)),
            Self::Packing(n) => f.write_str(&trf!("{file} is packed in a way this can't read.", file = n)),
            Self::Inflate => f.write_str(tr("Failed to fetch")),
            Self::Io(e) => f.write_str(e),
        }
    }
}

pub trait Source {
    fn size(&self) -> u64;
    fn slice(&self, start: u64, end: u64) -> std::io::Result<Vec<u8>>;
}

impl Source for [u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn slice(&self, start: u64, end: u64) -> std::io::Result<Vec<u8>> {
        let end = end.min(self.size());
        Ok(self.get(start.min(end) as usize..end as usize).unwrap_or_default().to_vec())
    }
}

impl Source for std::fs::File {
    fn size(&self) -> u64 {
        self.metadata().map(|m| m.len()).unwrap_or(0)
    }
    fn slice(&self, start: u64, end: u64) -> std::io::Result<Vec<u8>> {
        let end = end.min(self.size());
        let mut f = self;
        f.seek(SeekFrom::Start(start.min(end)))?;
        let mut out = Vec::new();
        f.take(end.saturating_sub(start)).read_to_end(&mut out)?;
        Ok(out)
    }
}

const EOCD: u64 = 0x0605_4b50;
const CENTRAL: u64 = 0x0201_4b50;
const LOCAL: u64 = 0x0403_4b50;

fn u16_at(b: &[u8], at: usize) -> Result<u64, ZipError> {
    b.get(at..at + 2).map(|s| u64::from(u16::from_le_bytes([s[0], s[1]]))).ok_or(ZipError::Truncated)
}

fn u32_at(b: &[u8], at: usize) -> Result<u64, ZipError> {
    b.get(at..at + 4).map(|s| u64::from(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))).ok_or(ZipError::Truncated)
}

fn utf8(b: &[u8]) -> String {
    String::from_utf8_lossy(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).into_owned()
}

fn text(b: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| {
        let units = rest.chunks(2).map(|c| match c {
            [a, b] if le => Ok(u16::from_le_bytes([*a, *b])),
            [a, b] => Ok(u16::from_be_bytes([*a, *b])),
            _ => Err(()),
        });
        let mut out = String::new();
        let mut whole = Vec::new();
        for u in units {
            match u {
                Ok(u) => whole.push(u),
                Err(()) => {
                    out.extend(char::decode_utf16(whole.drain(..)).map(|c| c.unwrap_or('\u{fffd}')));
                    out.push('\u{fffd}');
                }
            }
        }
        out.extend(char::decode_utf16(whole).map(|c| c.unwrap_or('\u{fffd}')));
        out
    };
    match b {
        [0xff, 0xfe, rest @ ..] => utf16(rest, true),
        [0xfe, 0xff, rest @ ..] => utf16(rest, false),
        _ => utf8(b),
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    method: u64,
    compressed_size: u64,
    size: u64,
    local_offset: u64,
}

pub struct Zip<S: Source + ?Sized> {
    entries: Vec<(String, Entry)>,
    file: Box<S>,
}

const MAX_ENTRY: u64 = 1 << 30;

fn io(e: std::io::Error) -> ZipError {
    ZipError::Io(e.to_string())
}

impl<S: Source + ?Sized> Zip<S> {
    pub fn open(file: Box<S>) -> Result<Self, ZipError> {
        let size = file.size();
        let tail_size = size.min(65_557);
        let tail = file.slice(size - tail_size, size).map_err(io)?;
        let eocd = (0..=(tail_size as i64 - 22)).rev().find(|&i| u32_at(&tail, i as usize) == Ok(EOCD)).ok_or(ZipError::NotZip)? as usize;
        let count = u16_at(&tail, eocd + 10)?;
        let dir_size = u32_at(&tail, eocd + 12)?;
        let dir_offset = u32_at(&tail, eocd + 16)?;
        if dir_offset == 0xffff_ffff {
            return Err(ZipError::TooBig);
        }
        let dir = file.slice(dir_offset, dir_offset + dir_size).map_err(io)?;
        let mut entries: Vec<(String, Entry)> = Vec::new();
        let mut p = 0usize;
        let mut n = 0;
        while n < count && u32_at(&dir, p)? == CENTRAL {
            let name_length = u16_at(&dir, p + 28)? as usize;
            let name = utf8(dir.get(p + 46..p + 46 + name_length).ok_or(ZipError::Truncated)?);
            if !name.ends_with('/') {
                let e = Entry { method: u16_at(&dir, p + 10)?, compressed_size: u32_at(&dir, p + 20)?, size: u32_at(&dir, p + 24)?, local_offset: u32_at(&dir, p + 42)? };
                match entries.iter_mut().find(|(k, _)| *k == name) {
                    Some(slot) => slot.1 = e,
                    None => entries.push((name, e)),
                }
            }
            p += 46 + name_length + u16_at(&dir, p + 30)? as usize + u16_at(&dir, p + 32)? as usize;
            n += 1;
        }
        Ok(Self { entries, file })
    }

    pub fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|(n, _)| n.as_str()).collect()
    }

    pub fn size(&self, name: &str) -> Option<u64> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, e)| e.size)
    }

    fn unpack(&self, name: &str) -> Result<(u64, Vec<u8>), ZipError> {
        let size = self.size(name).unwrap_or(0).min(MAX_ENTRY) as usize;
        match self.stored(name)? {
            (0, data) => Ok((0, data)),
            (8, data) => inflate_at_most(&data, size).map(|b| (8, b)).map_err(|_| ZipError::Inflate),
            _ => Err(ZipError::Packing(name.to_string())),
        }
    }

    fn stored(&self, name: &str) -> Result<(u64, Vec<u8>), ZipError> {
        let e = self.entries.iter().find(|(n, _)| n == name).ok_or_else(|| ZipError::Missing(name.to_string()))?.1;
        let head = self.file.slice(e.local_offset, e.local_offset + 30).map_err(io)?;
        if u32_at(&head, 0)? != LOCAL {
            return Err(ZipError::Damaged(name.to_string()));
        }
        let start = e.local_offset + 30 + u16_at(&head, 26)? + u16_at(&head, 28)?;
        Ok((e.method, self.file.slice(start, start + e.compressed_size).map_err(io)?))
    }

    pub fn read(&self, name: &str) -> Result<String, ZipError> {
        let (method, bytes) = self.unpack(name)?;
        Ok(if method == 0 { text(&bytes) } else { utf8(&bytes) })
    }

    pub fn read_bytes(&self, name: &str) -> Result<Vec<u8>, ZipError> {
        self.unpack(name).map(|(_, b)| b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inflate_stops_past_its_limit() {
        let stored = |n: u16| [&[1u8][..], &n.to_le_bytes(), &(!n).to_le_bytes(), &vec![7u8; n as usize]].concat();
        assert_eq!(inflate_at_most(&stored(100), 100).map(|b| b.len()), Ok(100));
        assert!(inflate_at_most(&stored(100), 99).is_err());
        // Fixed Huffman: one literal, then the longest copy over and over, ends far past the limit.
        let mut bomb = Vec::new();
        let mut w = BitWriter::default();
        w.put(1, 1);
        w.put(1, 2);
        w.code(0b00110000, 8);
        for _ in 0..10_000 {
            w.code(0b11000101, 8);
            w.code(0, 5);
        }
        w.code(0, 7);
        bomb.extend(w.done());
        assert_eq!(inflate(&bomb).map(|b| b.len()), Ok(1 + 10_000 * 258));
        assert!(inflate_at_most(&bomb, 1000).is_err());
    }

    #[derive(Default)]
    struct BitWriter {
        out: Vec<u8>,
        acc: u32,
        n: u32,
    }

    impl BitWriter {
        fn put(&mut self, v: u32, bits: u32) {
            self.acc |= v << self.n;
            self.n += bits;
            while self.n >= 8 {
                self.out.push(self.acc as u8);
                self.acc >>= 8;
                self.n -= 8;
            }
        }
        fn code(&mut self, v: u32, bits: u32) {
            for i in (0..bits).rev() {
                self.put((v >> i) & 1, 1);
            }
        }
        fn done(mut self) -> Vec<u8> {
            if self.n > 0 {
                self.out.push(self.acc as u8);
            }
            self.out
        }
    }
}
