use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) const MAX_SIDE: i64 = 32_768;
const MAX_ELEMENTS: i64 = 2_000;
const MAX_BYTES_READ: i64 = 1024 * 1024;
const MAX_TRACKS_BYTES: u64 = 256 * 1024;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

type Dims = (i64, i64);

struct Stop;

struct Src<'a> {
    size: u64,
    read: &'a mut dyn FnMut(u64, u64) -> std::io::Result<Vec<u8>>,
    elements: i64,
    bytes: i64,
}

impl Src<'_> {
    fn read(&mut self, offset: u64, length: u64) -> Result<Vec<u8>, Stop> {
        self.elements -= 1;
        self.bytes -= length as i64;
        if self.elements < 0 || self.bytes < 0 {
            return Err(Stop);
        }
        (self.read)(offset, length).map_err(|_| Stop)
    }
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

fn sane(width: f64, height: f64) -> Option<Dims> {
    let (w, h) = (width.round(), height.round());
    let ok = |n: f64| (1.0..=MAX_SIDE as f64).contains(&n);
    (ok(w) && ok(h)).then_some((w as i64, h as i64))
}

const ISO_FIRST_BOXES: [&[u8]; 7] = [b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"pnot"];

#[derive(Clone, Copy)]
struct IsoBox {
    kind: [u8; 4],
    start: u64,
    end: u64,
}

struct Boxes {
    pos: u64,
    end: u64,
}

impl Boxes {
    fn next(&mut self, src: &mut Src) -> Result<Option<IsoBox>, Stop> {
        let pos = self.pos;
        if pos + 8 > self.end {
            return Ok(None);
        }
        let head = src.read(pos, 16.min(self.end - pos))?;
        if head.len() < 8 {
            return Ok(None);
        }
        let mut size = be32(&head, 0) as u64;
        let mut header = 8;
        if size == 1 {
            if head.len() < 16 {
                return Ok(None);
            }
            let high = be32(&head, 8) as u64;
            if high > 0x1f_ffff {
                return Ok(None);
            }
            size = (high << 32) + be32(&head, 12) as u64;
            header = 16;
        } else if size == 0 {
            size = self.end - pos;
        }
        if size < header || pos + size > self.end {
            return Ok(None);
        }
        self.pos = pos + size;
        Ok(Some(IsoBox { kind: head[4..8].try_into().unwrap(), start: pos + header, end: pos + size }))
    }
}

fn children(b: IsoBox) -> Boxes {
    Boxes { pos: b.start, end: b.end }
}

fn payload(src: &mut Src, b: IsoBox, max: u64) -> Result<Vec<u8>, Stop> {
    src.read(b.start, max.min(b.end - b.start))
}

fn tkhd_dimensions(tkhd: &[u8]) -> Option<Dims> {
    let version = *tkhd.first()?;
    if version > 1 {
        return None;
    }
    let m = if version == 1 { 52 } else { 40 };
    if tkhd.len() < m + 44 {
        return None;
    }
    let a = (be32(tkhd, m) as i32 as f64).abs();
    let b = (be32(tkhd, m + 4) as i32 as f64).abs();
    let width = be32(tkhd, m + 36) as f64 / 65536.0;
    let height = be32(tkhd, m + 40) as f64 / 65536.0;
    if b > a { sane(height, width) } else { sane(width, height) }
}

fn trak_dimensions(src: &mut Src, trak: IsoBox) -> Result<Option<Dims>, Stop> {
    let (mut tkhd, mut video) = (None, false);
    let mut kids = children(trak);
    while let Some(child) = kids.next(src)? {
        if &child.kind == b"tkhd" {
            tkhd = Some(payload(src, child, 96)?);
        } else if &child.kind == b"mdia" {
            let mut inner = children(child);
            while let Some(b) = inner.next(src)? {
                if &b.kind == b"hdlr" {
                    let hdlr = payload(src, b, 12)?;
                    video = hdlr.len() >= 12 && &hdlr[8..12] == b"vide";
                }
            }
        }
    }
    Ok(if video { tkhd.as_deref().and_then(tkhd_dimensions) } else { None })
}

fn iso_dimensions(src: &mut Src) -> Result<Option<Dims>, Stop> {
    let mut top = Boxes { pos: 0, end: src.size };
    while let Some(moov) = top.next(src)? {
        if &moov.kind != b"moov" {
            continue;
        }
        let mut traks = children(moov);
        while let Some(trak) = traks.next(src)? {
            if &trak.kind == b"trak"
                && let Some(found) = trak_dimensions(src, trak)?
            {
                return Ok(Some(found));
            }
        }
        return Ok(None);
    }
    Ok(None)
}

const EBML_HEADER: u32 = 0x1a45_dfa3;
const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
const TRACK_ENTRY: u32 = 0xae;
const TRACK_TYPE: u32 = 0x83;
const VIDEO: u32 = 0xe0;
const PIXEL_WIDTH: u32 = 0xb0;
const PIXEL_HEIGHT: u32 = 0xba;
const DISPLAY_WIDTH: u32 = 0x54b0;
const DISPLAY_HEIGHT: u32 = 0x54ba;
const DISPLAY_UNIT: u32 = 0x54b2;

struct Element {
    id: u32,
    size: Option<u64>,
    header: usize,
}

fn element_header(buf: &[u8], pos: usize) -> Option<Element> {
    let first = *buf.get(pos).filter(|&&b| b != 0)?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 || pos + id_len > buf.len() {
        return None;
    }
    let id = buf[pos..pos + id_len].iter().fold(0u32, |n, &b| n << 8 | b as u32);
    let size_at = pos + id_len;
    let lead = *buf.get(size_at).filter(|&&b| b != 0)?;
    let size_len = lead.leading_zeros() as usize + 1;
    if size_at + size_len > buf.len() {
        return None;
    }
    let mask = 0xffu64 >> size_len;
    let mut size = lead as u64 & mask;
    let mut all_ones = size == mask;
    for &byte in &buf[size_at + 1..size_at + size_len] {
        all_ones &= byte == 0xff;
        size = size << 8 | byte as u64;
    }
    if !all_ones && size > MAX_SAFE_INTEGER {
        return None;
    }
    Some(Element { id, size: (!all_ones).then_some(size), header: id_len + size_len })
}

fn read_uint(buf: &[u8], start: usize, length: usize) -> Option<u64> {
    (1..=4).contains(&length).then(|| buf[start..start + length].iter().fold(0, |n, &b| n << 8 | b as u64))
}

fn each_child(buf: &[u8], start: usize, end: usize, visit: &mut dyn FnMut(u32, usize, usize)) -> bool {
    let mut pos = start;
    while pos < end {
        let Some(Element { id, size: Some(size), header }) = element_header(buf, pos) else {
            return false;
        };
        let at = pos + header;
        if at as u64 + size > end as u64 {
            return false;
        }
        visit(id, at, size as usize);
        pos = at + size as usize;
    }
    true
}

#[derive(Default)]
struct VideoFields {
    pixel_width: Option<u64>,
    pixel_height: Option<u64>,
    display_width: Option<u64>,
    display_height: Option<u64>,
    display_unit: Option<u64>,
}

fn video_field_dimensions(f: &VideoFields) -> Option<Dims> {
    let set = |v: Option<u64>| v.filter(|&n| n != 0);
    let (pw, ph) = (set(f.pixel_width)? as f64, set(f.pixel_height)? as f64);
    if let (Some(dw), Some(dh)) = (set(f.display_width), set(f.display_height)) {
        let (dw, dh) = (dw as f64, dh as f64);
        return if set(f.display_unit).is_none() { sane(dw, dh) } else { sane(ph * dw / dh, ph) };
    }
    sane(pw, ph)
}

fn tracks_dimensions(buf: &[u8]) -> Option<Dims> {
    let mut result = None;
    let mut malformed = false;
    let ok = each_child(buf, 0, buf.len(), &mut |id, at, length| {
        if id != TRACK_ENTRY || result.is_some() || malformed {
            return;
        }
        let mut kind = None;
        let mut fields = VideoFields::default();
        let entry_ok = each_child(buf, at, at + length, &mut |child, child_at, child_len| {
            if child == TRACK_TYPE {
                kind = read_uint(buf, child_at, child_len);
            }
            if child != VIDEO {
                return;
            }
            let video_ok = each_child(buf, child_at, child_at + child_len, &mut |field, field_at, field_len| {
                let value = read_uint(buf, field_at, field_len);
                match field {
                    PIXEL_WIDTH => fields.pixel_width = value,
                    PIXEL_HEIGHT => fields.pixel_height = value,
                    DISPLAY_WIDTH => fields.display_width = value,
                    DISPLAY_HEIGHT => fields.display_height = value,
                    DISPLAY_UNIT => fields.display_unit = value,
                    _ => {}
                }
            });
            if !video_ok {
                malformed = true;
            }
        });
        if !entry_ok {
            malformed = true;
        } else if kind == Some(1) && !malformed {
            result = video_field_dimensions(&fields);
        }
    });
    if ok && !malformed { result } else { None }
}

fn ebml_dimensions(src: &mut Src) -> Result<Option<Dims>, Stop> {
    let mut pos = 0;
    let mut segment_end = None;
    while pos < segment_end.unwrap_or(src.size) {
        let Some(el) = element_header(&src.read(pos, 12)?, 0) else {
            return Ok(None);
        };
        let data = pos + el.header as u64;
        if el.id == SEGMENT && segment_end.is_none() {
            segment_end = Some(el.size.map_or(src.size, |s| src.size.min(data + s)));
            pos = data;
            continue;
        }
        let Some(size) = el.size.filter(|_| el.id != CLUSTER) else {
            return Ok(None);
        };
        if el.id == TRACKS
            && let Some(end) = segment_end
        {
            if size > MAX_TRACKS_BYTES || data + size > end {
                return Ok(None);
            }
            let tracks = src.read(data, size)?;
            return Ok(if (tracks.len() as u64) < size { None } else { tracks_dimensions(&tracks) });
        }
        pos = data + size;
    }
    Ok(None)
}

fn read_dimensions(size: u64, read: &mut dyn FnMut(u64, u64) -> std::io::Result<Vec<u8>>) -> Option<Dims> {
    let src = &mut Src { size, read, elements: MAX_ELEMENTS, bytes: MAX_BYTES_READ };
    let run = |src: &mut Src| -> Result<Option<Dims>, Stop> {
        let head = src.read(0, 12)?;
        if head.len() >= 4 && be32(&head, 0) == EBML_HEADER {
            return ebml_dimensions(src);
        }
        if head.len() >= 8 && ISO_FIRST_BOXES.contains(&&head[4..8]) {
            return iso_dimensions(src);
        }
        Ok(None)
    };
    run(src).ok().flatten()
}

pub(crate) fn from_file(path: &Path) -> Option<Dims> {
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    read_dimensions(size, &mut |offset, length| {
        let mut buf = Vec::new();
        file.seek(SeekFrom::Start(offset))?;
        (&mut file).take(length.min(size.saturating_sub(offset))).read_to_end(&mut buf)?;
        Ok(buf)
    })
}

#[cfg(test)]
fn from_bytes(buf: &[u8]) -> Option<Dims> {
    let size = buf.len() as u64;
    read_dimensions(size, &mut |offset, length| {
        let start = offset.min(size) as usize;
        Ok(buf[start..(offset + length).min(size) as usize].to_vec())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso_box(kind: &[u8], body: &[u8]) -> Vec<u8> {
        [&(8 + body.len() as u32).to_be_bytes()[..], kind, body].concat()
    }

    fn trak(handler: &[u8], width: u32, height: u32, quarter_turn: bool) -> Vec<u8> {
        let mut t = vec![0u8; 84];
        let m = 40;
        let (a, b) = if quarter_turn { (0, 0x10000) } else { (0x10000, 0) };
        t[m..m + 4].copy_from_slice(&(a as u32).to_be_bytes());
        t[m + 4..m + 8].copy_from_slice(&(b as u32).to_be_bytes());
        t[m + 36..m + 40].copy_from_slice(&(width << 16).to_be_bytes());
        t[m + 40..m + 44].copy_from_slice(&(height << 16).to_be_bytes());
        let mut h = vec![0u8; 24];
        h[8..12].copy_from_slice(handler);
        iso_box(b"trak", &[iso_box(b"tkhd", &t), iso_box(b"mdia", &iso_box(b"hdlr", &h))].concat())
    }

    fn mp4(traks: &[Vec<u8>]) -> Vec<u8> {
        [iso_box(b"ftyp", b"isom\0\0\0\0isom"), iso_box(b"moov", &traks.concat())].concat()
    }

    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        [id, &[0x80 | body.len() as u8], body].concat()
    }

    fn uint(id: &[u8], n: u16) -> Vec<u8> {
        el(id, &n.to_be_bytes())
    }

    fn webm(entry: &[u8]) -> Vec<u8> {
        let tracks = el(&[0x16, 0x54, 0xae, 0x6b], &el(&[0xae], entry));
        [&el(&[0x1a, 0x45, 0xdf, 0xa3], &[])[..], &[0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], &tracks].concat()
    }

    #[test]
    fn mp4_reads_the_video_track_and_its_rotation() {
        assert_eq!(from_bytes(&mp4(&[trak(b"soun", 0, 0, false), trak(b"vide", 1920, 1080, false)])), Some((1920, 1080)));
        assert_eq!(from_bytes(&mp4(&[trak(b"vide", 1920, 1080, true)])), Some((1080, 1920)));
        assert_eq!(from_bytes(&mp4(&[trak(b"text", 640, 80, false)])), None);
        assert_eq!(from_bytes(&mp4(&[trak(b"vide", 40_000, 1080, false)])), None);
    }

    #[test]
    fn webm_prefers_display_size_and_refuses_damage() {
        let video = |extra: &[u8]| [&el(&[0x83], &[1])[..], &el(&[0xe0], &[&uint(&[0xb0], 320)[..], &uint(&[0xba], 240), extra].concat())].concat();
        assert_eq!(from_bytes(&webm(&video(&[]))), Some((320, 240)));
        let display = [uint(&[0x54, 0xb0], 640), uint(&[0x54, 0xba], 240)].concat();
        assert_eq!(from_bytes(&webm(&video(&display))), Some((640, 240)));
        let ratio = [display.clone(), uint(&[0x54, 0xb2], 3)].concat();
        assert_eq!(from_bytes(&webm(&video(&ratio))), Some((640, 240)));
        let file = webm(&video(&[]));
        for cut in 0..file.len() {
            assert_eq!(from_bytes(&file[..cut]), None, "cut at {cut}");
        }
        assert_eq!(from_bytes(b"not a video at all"), None);
    }

    fn counted(buf: &[u8], size: u64) -> Option<Dims> {
        let (mut calls, mut bytes) = (0i64, 0i64);
        let found = read_dimensions(size, &mut |offset, length| {
            calls += 1;
            bytes += length as i64;
            let end = offset.saturating_add(length).min(buf.len() as u64) as usize;
            Ok(buf[(offset.min(buf.len() as u64) as usize).min(end)..end].to_vec())
        });
        assert!(calls <= MAX_ELEMENTS && bytes <= MAX_BYTES_READ, "{calls} reads, {bytes} bytes");
        found
    }

    #[test]
    fn hostile_input_stays_bounded() {
        let mut seed = 2532u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        let video = [&el(&[0x83], &[1])[..], &el(&[0xe0], &[uint(&[0xb0], 320), uint(&[0xba], 240)].concat())].concat();
        let free = [&iso_box(b"ftyp", b"isom")[..], &iso_box(b"free", b"").repeat(5_000)].concat();
        let bases = [mp4(&[trak(b"soun", 0, 0, false), trak(b"vide", 1920, 1080, true)]), webm(&video), free];
        for base in &bases {
            for cut in 0..base.len() {
                counted(&base[..cut], cut as u64);
            }
            for _ in 0..20_000 {
                let mut b = base.clone();
                for _ in 0..1 + next() % 4 {
                    let at = next() as usize % b.len();
                    b[at] = [0, 1, 0x7f, 0x80, 0xff, next() as u8][next() as usize % 6];
                }
                counted(&b, b.len() as u64);
                counted(&b, 1 << 52);
            }
        }
        for len in [0, 1, 7, 8, 12, 16, 100, 5_000] {
            let garbage: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            counted(&garbage, garbage.len() as u64);
        }
        let unknown_sizes = [&[0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff][..], &[0xec, 0x81, 0x00].repeat(10_000)].concat();
        assert_eq!(counted(&unknown_sizes, unknown_sizes.len() as u64), None);
        let large = [&1u32.to_be_bytes()[..], b"ftyp", &0x001f_ffffu32.to_be_bytes(), &u32::MAX.to_be_bytes()].concat();
        assert_eq!(counted(&large, 1 << 60), None);
    }
}
