use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use gpui::{Image, ImageFormat};

const CAP: usize = 4 * 1024 * 1024;

type Held = Arc<Mutex<HashMap<String, Option<Arc<Image>>>>>;

pub struct Images {
    held: Held,
    asked: Mutex<HashSet<String>>,
    unreadable: Arc<Mutex<HashMap<String, usize>>>,
    tx: Sender<String>,
}

static LOCAL: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

pub fn allow_local(path: &str) {
    LOCAL.lock().expect("images").insert(path.to_string());
}

pub fn local_allowed(url: &str) -> bool {
    LOCAL.lock().expect("images").contains(url)
}

pub fn cache() -> &'static Images {
    static IMAGES: OnceLock<Images> = OnceLock::new();
    IMAGES.get_or_init(Images::new)
}

fn is_avif(content_type: &str, bytes: &[u8]) -> bool {
    content_type.split(';').next().unwrap_or("").trim() == "image/avif"
        || (bytes.len() > 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"avif" | b"avis"))
}

fn avif_as_pam(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Avif)
        .map_err(|e| eprintln!("image    avif: {e}"))
        .ok()?
        .into_rgba8();
    let mut pam = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", picture.width(), picture.height()).into_bytes();
    pam.extend_from_slice(picture.as_raw());
    Some(pam)
}

const MAX_SIDE: u32 = 8192;
const MAX_FRAMES: usize = 2000;
const MAX_PIXELS: u64 = 1 << 27;
const MAX_STILL_PIXELS: u64 = 1 << 26;

pub fn too_big(content_type: &str, bytes: &[u8]) -> bool {
    let (canvas, frames) = if is_avif(content_type, bytes) {
        let sizes = avif_frame_sides(bytes);
        if sizes.is_empty() {
            return true;
        }
        if sizes.iter().map(|&(w, h)| w as u64 * h as u64).sum::<u64>() > MAX_PIXELS {
            return true;
        }
        ((0, 0), sizes)
    } else {
        match format_of(content_type, bytes) {
            Some(ImageFormat::Gif) => gif_frames(bytes),
            Some(ImageFormat::Webp) => webp_frames(bytes),
            // A tiny PNG can claim 20k x 20k pixels, so read the size from the header before decoding.
            _ => {
                let side = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
                return side.is_some_and(|(w, h)| w as u64 * h as u64 > MAX_STILL_PIXELS || w > MAX_SIDE * 2 || h > MAX_SIDE * 2);
            }
        }
    };
    let pixels = (canvas.0 as u64).saturating_mul(canvas.1 as u64).saturating_mul(frames.len().max(1) as u64);
    frames.len() > MAX_FRAMES || pixels > MAX_PIXELS || frames.iter().chain([&canvas]).any(|&(w, h)| w > MAX_SIDE || h > MAX_SIDE)
}

pub fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    if too_big("", bytes) {
        return None;
    }
    image::load_from_memory(bytes).ok()
}

fn avif_frame_sides(b: &[u8]) -> Vec<(u32, u32)> {
    let Ok(avif) = mp4parse::read_avif(&mut std::io::Cursor::new(b), mp4parse::ParseStrictness::Normal) else { return Vec::new() };
    [avif.primary_item_coded_data(), avif.alpha_item_coded_data()].into_iter().flatten().flat_map(av1_max_frame_sides).collect()
}

fn av1_max_frame_sides(mut data: &[u8]) -> Vec<(u32, u32)> {
    let mut sides = Vec::new();
    while let Some((&header, rest)) = data.split_first() {
        let rest = if header & 0x04 != 0 { rest.get(1..).unwrap_or_default() } else { rest };
        let (payload, next) = match (header & 0x02 != 0).then(|| leb128(rest)) {
            Some(Some((size, rest))) => (rest.get(..size).unwrap_or(rest), rest.get(size..).unwrap_or_default()),
            Some(None) => break,
            None => (rest, &[][..]),
        };
        if (header >> 3) & 0x0f == 1 {
            sides.push(sequence_max_frame(payload).unwrap_or((u32::MAX, u32::MAX)));
        }
        data = next;
    }
    sides
}

fn leb128(b: &[u8]) -> Option<(usize, &[u8])> {
    let mut value = 0u64;
    for (i, &byte) in b.iter().take(8).enumerate() {
        value |= ((byte & 0x7f) as u64) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((usize::try_from(value).ok()?, &b[i + 1..]));
        }
    }
    None
}

fn sequence_max_frame(payload: &[u8]) -> Option<(u32, u32)> {
    let mut at = 0usize;
    let mut f = |n: u32| -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | ((*payload.get(at / 8)? >> (7 - at % 8)) & 1) as u32;
            at += 1;
        }
        Some(v)
    };
    f(4)?;
    if f(1)? == 1 {
        f(5)?;
    } else {
        let mut buffer_delay_bits = 0;
        let mut decoder_model = false;
        if f(1)? == 1 {
            f(32)?;
            f(32)?;
            if f(1)? == 1 {
                let mut zeros = 0;
                while f(1)? == 0 {
                    zeros += 1;
                    if zeros == 32 {
                        break;
                    }
                }
                if zeros < 32 {
                    f(zeros)?;
                }
            }
            decoder_model = f(1)? == 1;
            if decoder_model {
                buffer_delay_bits = f(5)? + 1;
                f(32)?;
                f(10)?;
            }
        }
        let display_model = f(1)? == 1;
        for _ in 0..=f(5)? {
            f(12)?;
            if f(5)? > 7 {
                f(1)?;
            }
            if decoder_model && f(1)? == 1 {
                f(buffer_delay_bits * 2 + 1)?;
            }
            if display_model && f(1)? == 1 {
                f(4)?;
            }
        }
    }
    let (width_bits, height_bits) = (f(4)? + 1, f(4)? + 1);
    Some((f(width_bits)? + 1, f(height_bits)? + 1))
}

fn gif_frames(b: &[u8]) -> ((u32, u32), Vec<(u32, u32)>) {
    let le = |at: usize| Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as u32);
    let table = |packed: u8| -> usize { if packed & 0x80 != 0 { 3 << ((packed & 7) + 1) } else { 0 } };
    let skip_blocks = |mut at: usize| loop {
        let n = *b.get(at)? as usize;
        at += 1 + n;
        if n == 0 {
            return Some(at);
        }
    };
    let (Some(canvas), Some(&packed)) = (le(6).zip(le(8)), b.get(10)) else { return ((0, 0), Vec::new()) };
    let mut frames = Vec::new();
    let mut at = Some(13 + table(packed));
    while let Some(here) = at {
        at = match b.get(here) {
            Some(0x21) => skip_blocks(here + 2),
            Some(0x2c) => {
                frames.extend(le(here + 5).zip(le(here + 7)));
                b.get(here + 9).and_then(|&p| skip_blocks(here + 10 + table(p) + 1))
            }
            _ => None,
        };
    }
    (canvas, frames)
}

fn webp_frames(b: &[u8]) -> ((u32, u32), Vec<(u32, u32)>) {
    let le24 = |at: usize| Some(u32::from_le_bytes([*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, 0]) + 1);
    let le14 = |at: usize| Some((u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) & 0x3fff) as u32);
    let canvas = (b.get(12..16) == Some(b"VP8X")).then(|| le24(24).zip(le24(27))).flatten();
    let mut frames = Vec::new();
    let mut at = 12usize;
    while let Some(head) = b.get(at..).and_then(|rest| rest.get(..8)) {
        let (tag, size) = head.split_at(4);
        let size = u32::from_le_bytes(size.try_into().expect("four bytes")) as usize;
        let body = at + 8;
        match tag {
            b"ANMF" => frames.extend(le24(body + 6).zip(le24(body + 9))),
            b"VP8 " => frames.extend(le14(body + 6).zip(le14(body + 8))),
            b"VP8L" => frames.extend(b.get(body + 1..body + 5).map(|v| {
                let v = u32::from_le_bytes(v.try_into().expect("four bytes"));
                ((v & 0x3fff) + 1, ((v >> 14) & 0x3fff) + 1)
            })),
            _ => {}
        }
        at = body.saturating_add(size).saturating_add(size & 1);
    }
    (canvas.or(frames.first().copied()).unwrap_or((0, 0)), frames)
}

fn format_of(content_type: &str, bytes: &[u8]) -> Option<ImageFormat> {
    let mime = content_type.split(';').next().unwrap_or("").trim();
    let by_mime = match mime {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" | "image/jpg" => Some(ImageFormat::Jpeg),
        "image/webp" => Some(ImageFormat::Webp),
        "image/gif" => Some(ImageFormat::Gif),
        "image/bmp" => Some(ImageFormat::Bmp),
        _ => None,
    };
    if by_mime.is_some() {
        return by_mime;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

impl Images {
    fn new() -> Self {
        let held: Held = Arc::new(Mutex::new(HashMap::new()));
        let unreadable: Arc<Mutex<HashMap<String, usize>>> = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        // Several fetchers, so one slow URL can't hold up every avatar and emoji behind it.
        for _ in 0..4 {
            let (rx, into, count) = (rx.clone(), held.clone(), unreadable.clone());
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime");
                loop {
                    let Ok(url) = rx.lock().expect("images").recv() else { break };
                    let got = match url.strip_prefix(crate::sealed_files::PREFIX) {
                        Some(file_id) => rt.block_on(crate::sealed_files::fetch(file_id)),
                        None if url.starts_with(crate::emoji_pack::PREFIX) => crate::emoji_pack::bytes(&url)
                            .map(|b| gryt_core::http::Response { status: 200, content_type: "image/avif".into(), retry_after: None, location: None, body: b.to_vec() })
                            .ok_or_else(|| gryt_core::http::Error("not in the emoji pack".into())),
                        None if local_allowed(&url) => std::fs::read(&url)
                            .map(|body| gryt_core::http::Response { status: 200, content_type: String::new(), retry_after: None, location: None, body })
                            .map_err(|e| gryt_core::http::Error(e.to_string())),
                        None => rt.block_on(gryt_core::http::get(&url, CAP)),
                    };
                    let image = match got {
                        Ok(r) if r.status == 200 && too_big(&r.content_type, &r.body) => {
                            eprintln!("image    too large to decode for {}", crate::log_capture::host(&url));
                            None
                        }
                        Ok(r) if r.status == 200 && is_avif(&r.content_type, &r.body) => match avif_as_pam(&r.body) {
                            Some(pam) => Some(Arc::new(Image::from_bytes(ImageFormat::Pnm, pam))),
                            None => {
                                *count.lock().expect("images").entry("image/avif".into()).or_insert(0) += 1;
                                None
                            }
                        },
                        Ok(r) if r.status == 200 => {
                            let format = format_of(&r.content_type, &r.body);
                            if format.is_none() {
                                let mime = r
                                    .content_type
                                    .split(';')
                                    .next()
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                *count.lock().expect("images").entry(mime).or_insert(0) += 1;
                            }
                            format.map(|format| Arc::new(Image::from_bytes(format, r.body)))
                        }
                        Ok(r) => {
                            eprintln!("image    {} for {}", r.status, crate::log_capture::host(&url));
                            None
                        }
                        Err(e) => {
                            eprintln!("image    {e} for {}", crate::log_capture::host(&url));
                            None
                        }
                    };
                    into.lock().expect("images").insert(gryt_core::files::cache_key(&url), image);
                    crate::wake();
                }
            });
        }
        Self { held, asked: Mutex::new(HashSet::new()), unreadable, tx }
    }

    pub fn unreadable(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = self
            .unreadable
            .lock()
            .expect("images")
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    pub fn state(&self, url: &str) -> Option<&'static str> {
        let held = self.held.lock().expect("images");
        held.get(&gryt_core::files::cache_key(url)).map(|slot| match slot {
            Some(image) => image.format.mime_type(),
            None => "failed",
        })
    }

    pub fn put(&self, url: &str, image: Arc<Image>) {
        self.held.lock().expect("images").insert(gryt_core::files::cache_key(url), Some(image));
    }

    pub fn loaded(&self) -> usize {
        self.held.lock().expect("images").len()
    }

    pub fn get(&self, url: &str) -> Option<Arc<Image>> {
        let key = gryt_core::files::cache_key(url);
        if let Some(slot) = self.held.lock().expect("images").get(&key) {
            return slot.clone();
        }
        if self.asked.lock().expect("images").insert(key) {
            let _ = self.tx.send(url.to_string());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avif_thumbnail_decodes_to_the_pixels_another_decoder_reads() {
        let bytes = include_bytes!("../testdata/avatar-thumb.avif");
        assert!(is_avif("", bytes));
        let pam = avif_as_pam(bytes).expect("decodes");
        let picture = image::load_from_memory_with_format(&pam, image::ImageFormat::Pnm).expect("PAM reads back").into_rgba8();
        assert_eq!(picture.dimensions(), (128, 128));
        for (x, y, want) in [(0, 0, [18, 19, 24]), (64, 64, [150, 143, 247]), (127, 127, [18, 19, 24]), (10, 100, [18, 19, 24])] {
            let got = picture.get_pixel(x, y).0;
            for c in 0..3 {
                assert!((got[c] as i32 - want[c]).abs() <= 2, "({x},{y}) {got:?} against {want:?}");
            }
            assert_eq!(got[3], 255);
        }
    }

    #[test]
    fn only_paths_the_app_staged_are_read_from_disk() {
        assert!(!local_allowed("/dev/zero"));
        allow_local("/tmp/staged.png");
        assert!(local_allowed("/tmp/staged.png"));
        assert!(!local_allowed("/tmp/other.png"));
    }

    fn gif(canvas: u16, frame: u16, frames: usize) -> Vec<u8> {
        let mut b = b"GIF89a".to_vec();
        b.extend([canvas.to_le_bytes(), canvas.to_le_bytes()].concat());
        b.extend([0x80, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff]);
        for _ in 0..frames {
            b.extend([0x21, 0xf9, 4, 1, 0, 0, 0, 0, 0x2c, 0, 0, 0, 0]);
            b.extend([frame.to_le_bytes(), frame.to_le_bytes()].concat());
            b.extend([0, 2, 2, 0x44, 1, 0]);
        }
        b.push(0x3b);
        b
    }

    fn webp(canvas: u32, frames: usize) -> Vec<u8> {
        let side = (canvas - 1).to_le_bytes();
        let mut b = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0".to_vec();
        b.extend([&side[..3], &side[..3]].concat());
        for _ in 0..frames {
            b.extend(b"ANMF\x10\0\0\0\0\0\0\0\0\0");
            b.extend([&side[..3], &side[..3], &[0, 0, 0, 0]].concat());
        }
        b
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, &x| (0..8).fold(c ^ x as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }));
        let body = [b"IHDR".as_slice(), &w.to_be_bytes(), &h.to_be_bytes(), &[8, 0, 0, 0, 0]].concat();
        [b"\x89PNG\r\n\x1a\n".as_slice(), &13u32.to_be_bytes(), &body, &crc(&body).to_be_bytes(), &[0, 0, 0, 0], b"IDAT", &crc(b"IDAT").to_be_bytes()].concat()
    }

    #[test]
    fn stills_too_large_to_decode_are_refused_from_the_header() {
        assert!(!too_big("image/png", &png(4032, 3024)));
        assert!(too_big("image/png", &png(22600, 22600)));
        assert!(too_big("", &png(40000, 10)));
    }

    #[test]
    fn pictures_too_large_to_decode_are_refused_from_the_header() {
        assert_eq!(gif_frames(&gif(1, 1, 1)), ((1, 1), vec![(1, 1)]));
        assert!(!too_big("image/gif", &gif(480, 480, 300)));
        assert!(too_big("image/gif", &gif(65535, 1, 1)));
        assert!(too_big("image/gif", &gif(1, 65535, 1)));
        assert!(too_big("image/gif", &gif(1, 1, MAX_FRAMES + 1)));
        assert!(too_big("image/gif", &gif(4000, 4000, 10)));

        assert_eq!(webp_frames(&webp(400, 2)), ((400, 400), vec![(400, 400), (400, 400)]));
        assert!(!too_big("image/webp", &webp(1000, 100)));
        assert!(too_big("", &webp(20000, 1)));
        assert!(too_big("image/webp", &webp(1000, 200)));
        let mut small_canvas_last = webp(8192, 0);
        for _ in 0..1000 {
            small_canvas_last.extend(b"ANMF\x10\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        }
        small_canvas_last.extend(b"VP8X\x0a\0\0\0\x02\0\0\0\0\0\0\0\0\0");
        assert_eq!(webp_frames(&small_canvas_last).0, (8192, 8192));
        assert!(too_big("image/webp", &small_canvas_last));

        assert_eq!(avif_frame_sides(include_bytes!("../testdata/avatar-thumb.avif")), vec![(128, 128)]);
        assert!(!too_big("", include_bytes!("../testdata/avatar-thumb.avif")));
        assert!(too_big("image/avif", b"no size here"));
        assert!(!too_big("image/png", &[]));
    }

    #[test]
    fn an_avif_is_measured_by_its_av1_header_not_its_ispe_box() {
        let mut wide = include_bytes!("../testdata/wide-8200.avif").to_vec();
        assert_eq!(avif_frame_sides(&wide), vec![(8200, 16)]);
        let at = wide.windows(4).position(|w| w == b"ispe").expect("an ispe box");
        wide[at + 8..at + 16].copy_from_slice(&[0, 0, 0, 16, 0, 0, 0, 16]);
        assert!(too_big("image/avif", &wide));
        assert!(decode(&wide).is_none());
    }

    #[test]
    fn reads_the_frame_size_from_a_full_av1_sequence_header() {
        let mut bits = String::new();
        bits += "00000";
        bits += "1";
        bits += &format!("{:032b}{:032b}", 1, 30);
        bits += "1";
        bits += "00100";
        bits += "1";
        bits += &format!("{:05b}{:032b}{:05b}{:05b}", 3, 1, 4, 4);
        bits += "1";
        bits += "00001";
        for _ in 0..2 {
            bits += &format!("{:012b}{:05b}1", 1, 8);
            bits += &format!("1{:04b}{:04b}0", 0, 0);
            bits += "1";
            bits += "0011";
        }
        bits += &format!("{:04b}{:04b}{:016b}{:016b}", 15, 15, 9999, 15);
        while bits.len() % 8 != 0 {
            bits.push('0');
        }
        let payload: Vec<u8> = bits.as_bytes().chunks(8).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap()).collect();
        assert_eq!(sequence_max_frame(&payload), Some((10000, 16)));
        let obu = [&[0x0a, payload.len() as u8][..], &payload].concat();
        assert_eq!(av1_max_frame_sides(&obu), vec![(10000, 16)]);
    }

    #[test]
    fn the_content_type_picks_the_format() {
        assert_eq!(format_of("image/png", &[]), Some(ImageFormat::Png));
        assert_eq!(
            format_of("image/jpeg; charset=binary", &[]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(format_of("text/plain", &[]), None);
    }

    #[test]
    fn magic_bytes_cover_a_server_that_does_not_say() {
        assert_eq!(
            format_of("application/octet-stream", b"\x89PNG\r\n\x1a\n rest"),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            format_of("", &[0xff, 0xd8, 0xff, 0xe0]),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(format_of("", b"RIFF1234WEBPVP8 "), Some(ImageFormat::Webp));
        assert_eq!(format_of("", b"not an image"), None);
        assert_eq!(format_of("image/svg+xml", b"<svg/>"), None);
        assert_eq!(format_of("image/heic", b"<svg><image href='/dev/zero'/></svg>"), None);
    }
}
