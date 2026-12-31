use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use image::{metadata::Orientation, ImageDecoder};
use gpui::{prelude::*, AnyElement, Image, ImageFormat, RenderImage};
use gryt_core::links::PalettePoint;
use gryt_core::palette_mesh;

const CAP: usize = crate::picture_worker::MAX_INPUT;
const BUDGET: u64 = 512 * 1024 * 1024;
const IDLE_MS: i64 = 15_000;

type Held = Arc<Mutex<HashMap<String, Option<Arc<Image>>>>>;

pub struct Images {
    held: Held,
    asked: Mutex<HashSet<String>>,
    unreadable: Arc<Mutex<HashMap<String, usize>>>,
    trouble: Arc<Mutex<HashMap<String, Trouble>>>,
    tx: Sender<String>,
    used: Arc<Mutex<HashMap<String, Use>>>,
}

#[derive(Clone, Copy)]
struct Use {
    bytes: u64,
    at: i64,
}

// A fetch that failed: the address it used, and whether another try is already on its way.
#[derive(Default)]
struct Trouble {
    tries: u32,
    waiting: bool,
    url: Option<String>,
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

pub(crate) fn is_avif(content_type: &str, bytes: &[u8]) -> bool {
    content_type.split(';').next().unwrap_or("").trim() == "image/avif"
        || (bytes.len() > 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"avif" | b"avis"))
}

fn avif_as_pam(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Avif)
        .map_err(|e| eprintln!("image    avif: {e}"))
        .ok()?
        .into_rgba8();
    Some(pam(picture.width(), picture.height(), picture.as_raw()))
}

fn pam(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut pam = format!("P7\nWIDTH {width}\nHEIGHT {height}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
    pam.extend_from_slice(rgba);
    pam
}

// Pictures from a server decode in a child process, so a file that crashes or hangs the decoder costs only itself.
fn from_worker(body: Vec<u8>) -> Option<Arc<Image>> {
    let picture = crate::picture_worker::decode(&body)?;
    match format_of("", &body) {
        // Kept as bytes so they still animate; the child has decoded the first frame by now.
        Some(f @ (ImageFormat::Gif | ImageFormat::Webp)) => Some(Arc::new(Image::from_bytes(f, body))),
        _ => Some(Arc::new(Image::from_bytes(ImageFormat::Pnm, pam(picture.width, picture.height, &picture.pixels)))),
    }
}

// A file picked on this machine, for a preview before it is sent. One it can't show is a clear pixel.
pub(crate) fn local(bytes: &[u8]) -> Arc<Image> {
    from_worker(bytes.to_vec()).unwrap_or_else(|| Arc::new(Image::from_bytes(ImageFormat::Pnm, pam(1, 1, &[0, 0, 0, 0]))))
}

fn decoder(bytes: &[u8]) -> Option<(impl ImageDecoder + '_, Orientation)> {
    // guess_format only knows the avif brand, so an avis file would fail without this.
    let avif = is_avif("", bytes);
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes));
    let reader = if avif { image::ImageReader::with_format(reader.into_inner(), image::ImageFormat::Avif) } else { reader.with_guessed_format().ok()? };
    let mut decoder = reader.into_decoder().ok()?;
    let turn = if avif { avif_turn(bytes) } else { decoder.orientation().ok() };
    Some((decoder, turn.unwrap_or(Orientation::NoTransforms)))
}

// Phones store photos lying down with a note of which way is up, so every decode has to turn them.
pub fn upright(bytes: &[u8]) -> Option<image::DynamicImage> {
    let (decoder, turn) = decoder(bytes)?;
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turn);
    Some(picture)
}

pub fn upright_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let (decoder, turn) = decoder(bytes)?;
    let (w, h) = decoder.dimensions();
    let lying = matches!(turn, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH);
    Some(if lying { (h, w) } else { (w, h) })
}

// AVIF turns with irot (counter-clockwise), then imir; browsers ignore EXIF in it.
fn avif_turn(bytes: &[u8]) -> Option<Orientation> {
    use mp4parse::{ImageMirror, ImageRotation};
    let avif = mp4parse::read_avif(&mut std::io::Cursor::new(bytes), mp4parse::ParseStrictness::Normal).ok()?;
    let clockwise = match avif.image_rotation().ok()? {
        ImageRotation::D0 => 0,
        ImageRotation::D90 => 3,
        ImageRotation::D180 => 2,
        ImageRotation::D270 => 1,
    };
    // SAFETY: null or a pointer into `avif`, which outlives this read.
    let mirror = unsafe { avif.image_mirror_ptr().ok()?.as_ref() };
    let flipped = [Orientation::FlipHorizontal, Orientation::Rotate90FlipH, Orientation::FlipVertical, Orientation::Rotate270FlipH];
    Some(match mirror {
        None => [Orientation::NoTransforms, Orientation::Rotate90, Orientation::Rotate180, Orientation::Rotate270][clockwise],
        Some(ImageMirror::LeftRight) => flipped[clockwise],
        Some(ImageMirror::TopBottom) => flipped[(clockwise + 2) % 4],
    })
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
    let p = crate::picture_worker::decode(bytes)?;
    image::RgbaImage::from_raw(p.width, p.height, p.pixels).map(image::DynamicImage::ImageRgba8)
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
        let used: Arc<Mutex<HashMap<String, Use>>> = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        let trouble: Arc<Mutex<HashMap<String, Trouble>>> = Default::default();
        // Several fetchers, so one slow URL can't hold up every avatar and emoji behind it.
        for _ in 0..8 {
            let (rx, into, count, used, again, trouble) = (rx.clone(), held.clone(), unreadable.clone(), used.clone(), tx.clone(), trouble.clone());
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime");
                loop {
                    let Ok(url) = rx.lock().expect("images").recv() else { break };
                    let painted = url.starts_with(crate::theme_art::PREFIX);
                    let bundled = painted || url.starts_with(crate::emoji_pack::PREFIX) || local_allowed(&url);
                    let mut wait = None;
                    let mut refused = false;
                    let got = match url.strip_prefix(crate::sealed_files::PREFIX) {
                        Some(file_id) => rt.block_on(crate::sealed_files::fetch(file_id)),
                        None if url.starts_with(crate::emoji_pack::PREFIX) => crate::emoji_pack::bytes(&url)
                            .map(|b| gryt_core::http::Response { status: 200, content_type: "image/avif".into(), retry_after: None, location: None, body: b.to_vec() })
                            .ok_or_else(|| gryt_core::http::Error("not in the emoji pack".into())),
                        None if painted => rt.block_on(crate::theme_art::fetch(&url)),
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
                        Ok(r) if r.status == 200 && is_avif(&r.content_type, &r.body) => {
                            let image = if bundled { avif_as_pam(&r.body).map(|pam| Arc::new(Image::from_bytes(ImageFormat::Pnm, pam))) } else { from_worker(r.body) };
                            if image.is_none() {
                                *count.lock().expect("images").entry("image/avif".into()).or_insert(0) += 1;
                            }
                            image
                        }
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
                            match format {
                                Some(format) if bundled => Some(Arc::new(Image::from_bytes(format, r.body))),
                                Some(_) => from_worker(r.body),
                                None => None,
                            }
                        }
                        Ok(r) => {
                            eprintln!("image    {} for {}", r.status, crate::log_capture::host(&url));
                            wait = matches!(r.status, 202 | 503).then(|| r.retry_after.as_deref().and_then(|s| s.trim().parse::<u64>().ok()));
                            refused = true;
                            None
                        }
                        Err(e) => {
                            eprintln!("image    {e} for {}", crate::log_capture::host(&url));
                            refused = !e.0.contains("larger than");
                            wait = (refused && (painted || url.starts_with("http"))).then_some(None);
                            None
                        }
                    };
                    let key = gryt_core::files::cache_key(&url);
                    // A fresh upload is held back while the server's worker checks it, so ask again for a couple of minutes.
                    if image.is_some() {
                        trouble.lock().expect("images").remove(&key);
                    } else {
                        let mut trouble = trouble.lock().expect("images");
                        let t = trouble.entry(key.clone()).or_default();
                        let n = t.tries;
                        t.waiting = wait.is_some() && (painted || n < 7);
                        t.url = refused.then(|| url.clone());
                        if let Some(after) = wait.filter(|_| t.waiting) {
                            t.tries += 1;
                            let (again, url) = (again.clone(), url.clone());
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_secs(after.unwrap_or(1 << n.min(9)).clamp(1, if painted { 600 } else { 30 })));
                                let _ = again.send(url);
                            });
                        }
                    }
                    if let Some(image) = &image {
                        used.lock().expect("images").insert(key.clone(), Use { bytes: decoded_bytes(image), at: crate::now_ms() });
                    }
                    into.lock().expect("images").insert(key, image);
                    crate::wake();
                }
            });
        }
        Self { held, asked: Mutex::new(HashSet::new()), unreadable, trouble, tx, used }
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

    // No picture, and no try left on its way.
    pub fn gave_up(&self, url: &str) -> bool {
        let key = gryt_core::files::cache_key(url);
        self.held.lock().expect("images").get(&key).is_some_and(Option::is_none) && !self.trouble.lock().expect("images").get(&key).is_some_and(|t| t.waiting)
    }

    pub fn retry(&self, url: &str) {
        let key = gryt_core::files::cache_key(url);
        self.trouble.lock().expect("images").remove(&key);
        self.held.lock().expect("images").remove(&key);
        let _ = self.tx.send(url.to_string());
    }

    pub fn put(&self, url: &str, image: Arc<Image>) {
        let key = gryt_core::files::cache_key(url);
        self.used.lock().expect("images").insert(key.clone(), Use { bytes: decoded_bytes(&image), at: crate::now_ms() });
        self.held.lock().expect("images").insert(key, Some(image));
    }

    pub fn loaded(&self) -> usize {
        self.held.lock().expect("images").len()
    }

    pub fn get(&self, url: &str) -> Option<Arc<Image>> {
        if let Some(image) = crate::theme_art::preview(url) {
            return Some(image);
        }
        let key = gryt_core::files::cache_key(url);
        if let Some(slot) = self.held.lock().expect("images").get(&key) {
            if let Some(used) = self.used.lock().expect("images").get_mut(&key) {
                used.at = crate::now_ms();
            }
            // A signed address runs out, so a refused one is asked again once it has a new signature.
            if let Some(t) = self.trouble.lock().expect("images").get_mut(&key).filter(|t| slot.is_none() && !t.waiting && t.url.as_ref().is_some_and(|old| old != url)) {
                t.url = None;
                let _ = self.tx.send(url.to_string());
            }
            return slot.clone();
        }
        if self.asked.lock().expect("images").insert(key) {
            let (tx, url, after) = (self.tx.clone(), url.to_string(), crate::theme_art::hold_back(url));
            if after.is_zero() {
                let _ = tx.send(url);
            } else {
                std::thread::spawn(move || {
                    std::thread::sleep(after);
                    let _ = tx.send(url);
                });
            }
        }
        None
    }
}

// What GPUI holds once it decodes the picture: every frame at the full canvas, four bytes a pixel.
fn decoded_bytes(image: &Image) -> u64 {
    let b = &image.bytes;
    let (canvas, frames) = match image.format {
        ImageFormat::Pnm => return b.len() as u64,
        ImageFormat::Gif => gif_frames(b),
        ImageFormat::Webp => webp_frames(b),
        _ => (image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok()).unwrap_or_default(), Vec::new()),
    };
    canvas.0 as u64 * canvas.1 as u64 * 4 * frames.len().max(1) as u64
}

// Least recently shown first, down to three quarters of the budget, and never a picture shown in the last IDLE_MS.
fn to_evict(used: &HashMap<String, Use>, now: i64, budget: u64) -> Vec<String> {
    let mut total: u64 = used.values().map(|u| u.bytes).sum();
    if total <= budget {
        return Vec::new();
    }
    let mut idle: Vec<_> = used.iter().filter(|(_, u)| now - u.at > IDLE_MS).collect();
    idle.sort_by_key(|(_, u)| u.at);
    let mut out = Vec::new();
    for (key, u) in idle {
        if total <= budget / 4 * 3 {
            break;
        }
        total -= u.bytes;
        out.push(key.clone());
    }
    out
}

static RETIRED: Mutex<Vec<Arc<Image>>> = Mutex::new(Vec::new());

// A generated picture nothing draws any more. GPUI keeps its pixels until the next sweep frees them.
pub fn retire(image: Arc<Image>) {
    RETIRED.lock().expect("retired").push(image);
}

fn free(image: Arc<Image>, window: &mut gpui::Window, cx: &mut gpui::App) {
    if image.is_asset_cached(cx) {
        if let Some(render) = image.clone().get_render_image(window, cx) {
            cx.drop_image(render, Some(window));
        }
        image.remove_asset(cx);
    }
}

pub fn sweep(window: &mut gpui::Window, cx: &mut gpui::App) {
    static LAST: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let now = crate::now_ms();
    if now - LAST.load(std::sync::atomic::Ordering::Relaxed) < 1000 {
        return;
    }
    LAST.store(now, std::sync::atomic::Ordering::Relaxed);
    for image in std::mem::take(&mut *RETIRED.lock().expect("retired")) {
        free(image, window, cx);
    }
    let images = cache();
    let gone = to_evict(&images.used.lock().expect("images"), now, BUDGET);
    for key in gone {
        images.used.lock().expect("images").remove(&key);
        images.asked.lock().expect("images").remove(&key);
        let Some(Some(image)) = images.held.lock().expect("images").remove(&key) else { continue };
        // The texture stays on the GPU until it's dropped by hand; removing the asset only frees the decoded copy.
        free(image.clone(), window, cx);
        if cx.has_asset::<Decoded>(&image) {
            if let Some(Ok(render)) = window.get_asset::<Decoded>(&image, cx) {
                cx.drop_image(render, Some(window));
            }
            cx.remove_asset::<Decoded>(&image);
        }
    }
}

const REVEAL_MS: i64 = 200;

enum Decoded {}

impl gpui::Asset for Decoded {
    type Source = Arc<Image>;
    type Output = Result<Arc<RenderImage>, gpui::ImageCacheError>;

    fn load(source: Arc<Image>, cx: &mut gpui::App) -> impl std::future::Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move { source.to_image_data(renderer).map_err(|e| gpui::ImageCacheError::Other(Arc::new(e))) }
    }
}

thread_local! {
    static SHOWN: RefCell<HashSet<String>> = Default::default();
    static REVEALING: RefCell<HashMap<String, i64>> = Default::default();
    static MESHES: RefCell<HashMap<String, Arc<RenderImage>>> = Default::default();
}

pub fn revealed(key: &str) -> f32 {
    if SHOWN.with_borrow(|s| s.contains(key)) {
        return 1.0;
    }
    let Some(since) = REVEALING.with_borrow(|r| r.get(key).copied()) else { return 0.0 };
    let now = crate::now_ms();
    if now - since >= REVEAL_MS {
        REVEALING.with_borrow_mut(|r| r.remove(key));
        SHOWN.with_borrow_mut(|s| s.insert(key.to_string()));
        return 1.0;
    }
    crate::call_motion::tween(since, REVEAL_MS as f32, now, |p| crate::theme::cubic_bezier(0.0, 0.0, 0.58, 1.0, p))
}

fn loading_pulse() -> f32 {
    if gryt_core::spring::reduced() { 1.0 } else { crate::skeletons::pulse(crate::now_ms()) }
}

fn decoded(key: &str) {
    if SHOWN.with_borrow(|s| s.contains(key)) || REVEALING.with_borrow(|r| r.contains_key(key)) {
        return;
    }
    let now = crate::now_ms();
    if gryt_core::spring::reduced() {
        SHOWN.with_borrow_mut(|s| s.insert(key.to_string()));
    } else {
        REVEALING.with_borrow_mut(|r| r.insert(key.to_string(), now));
    }
    crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
}

// The gradient from the card's palette sits under the picture until the picture has faded in over it, once a session.
pub fn revealing(src: Option<&str>, picture: Option<Arc<Image>>, palette: &[PalettePoint], sized: Option<(u32, u32)>, shape: impl Fn(gpui::Img) -> gpui::Img) -> Vec<AnyElement> {
    let Some(key) = src.map(gryt_core::files::cache_key) else { return Vec::new() };
    let shown = revealed(&key);
    let wash = [PalettePoint { x: 0.5, y: 0.5, colour: 0xffffff }];
    // Every picture without a palette shares the wash, so it's kept per shape.
    let wash_key = |(w, h): (u32, u32)| format!("wash:{:?}", gryt_core::palette_mesh::size(w, h));
    let (points, mesh_key, strength) = if palette.is_empty() { (&wash[..], sized.map_or_else(|| "wash".into(), wash_key), 0x17 as f32 / 255.0) } else { (palette, key.clone(), 1.0) };
    let under = sized
        .filter(|_| shown < 1.0)
        .and_then(|(w, h)| mesh_image(&mesh_key, points, w, h))
        .map(|mesh| shape(gpui::img(mesh)).object_fit(gpui::ObjectFit::Fill).absolute().top_0().left_0().opacity(strength * loading_pulse()).into_any_element());
    let over = picture.map(|image| {
        let id = gpui::ElementId::Name(format!("picture:{key}").into());
        let source = gpui::ImageSource::Custom(Arc::new(move |window: &mut gpui::Window, cx: &mut gpui::App| {
            let got = window.use_asset::<Decoded>(&image, cx);
            if matches!(got, Some(Ok(_))) {
                decoded(&key);
            }
            got
        }));
        // An img without an id keeps no frame index, so an animated picture would never move.
        shape(gpui::img(source)).id(id).opacity(shown).into_any_element()
    });
    under.into_iter().chain(over).collect()
}

pub(crate) fn mesh_image(key: &str, points: &[PalettePoint], w: u32, h: u32) -> Option<Arc<RenderImage>> {
    if points.is_empty() {
        return None;
    }
    if let Some(done) = MESHES.with_borrow(|m| m.get(key).cloned()) {
        return Some(done);
    }
    let (mw, mh) = palette_mesh::size(w, h);
    let pixels = image::RgbaImage::from_raw(mw, mh, mesh(points, mw, mh))?;
    let done = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
    MESHES.with_borrow_mut(|m| m.insert(key.to_string(), done.clone()));
    Some(done)
}

// BGRA, as RenderImage takes it.
fn mesh(points: &[PalettePoint], w: u32, h: u32) -> Vec<u8> {
    let mut pixels = palette_mesh::mesh(points, w, h);
    pixels.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    pixels
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn eviction_takes_the_longest_unseen_first_and_spares_recent_ones() {
        let at = |bytes, at| Use { bytes, at };
        let used: HashMap<String, Use> = [("old".to_string(), at(40, 0)), ("older".to_string(), at(40, -5)), ("recent".to_string(), at(40, 99_000))].into();
        assert!(to_evict(&used, 100_000, 200).is_empty(), "under budget nothing goes");
        assert_eq!(to_evict(&used, 100_000, 100), vec!["older".to_string(), "old".to_string()]);
        assert_eq!(to_evict(&used, 100_000, 110), vec!["older".to_string()], "stops at three quarters of the budget");
        let all_recent: HashMap<String, Use> = [("a".to_string(), at(400, 99_000))].into();
        assert!(to_evict(&all_recent, 100_000, 100).is_empty(), "a picture on screen stays even over budget");
    }

    #[test]
    fn decoded_size_is_the_canvas_at_four_bytes_a_pixel() {
        let mut png = Vec::new();
        image::RgbaImage::new(30, 20).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(decoded_bytes(&Image::from_bytes(ImageFormat::Png, png)), 30 * 20 * 4);
        assert_eq!(decoded_bytes(&Image::from_bytes(ImageFormat::Pnm, vec![0; 77])), 77);
    }


    fn pixel(m: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * w + x) * 4) as usize;
        [m[at + 2], m[at + 1], m[at], m[at + 3]]
    }

    #[test]
    fn one_palette_point_paints_one_flat_colour() {
        let m = mesh(&[PalettePoint { x: 0.3, y: 0.7, colour: 0x4080c0 }], 32, 18);
        assert_eq!(m.len(), 32 * 18 * 4);
        assert!(m.chunks_exact(4).all(|p| p == [0xc0, 0x80, 0x40, 255]));
    }

    #[test]
    fn two_palette_points_hold_their_colours_at_each_end() {
        let points = [PalettePoint { x: 0.0, y: 0.5, colour: 0xff0000 }, PalettePoint { x: 1.0, y: 0.5, colour: 0x0000ff }];
        let (w, h) = palette_mesh::size(1600, 900);
        assert_eq!((w, h), (32, 18));
        let m = mesh(&points, w, h);
        let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= 8);
        assert!(near(pixel(&m, w, 0, h / 2), [255, 0, 0, 255]), "{:?}", pixel(&m, w, 0, h / 2));
        assert!(near(pixel(&m, w, w - 1, h / 2), [0, 0, 255, 255]), "{:?}", pixel(&m, w, w - 1, h / 2));
        let mid = pixel(&m, w, w / 2, h / 2);
        assert!(mid[0] > 90 && mid[2] > 90, "the middle blends both: {mid:?}");
        assert_eq!(palette_mesh::size(900, 1600), (18, 32));
        assert_eq!(palette_mesh::size(10_000, 1), (32, 1));
    }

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

    fn photo(w: u32, h: u32, orientation: u16) -> Vec<u8> {
        let mut jpeg = Vec::new();
        let picture = image::RgbImage::from_fn(w, h, |x, y| image::Rgb(match (x < w / 2, y < h / 2) {
            (true, true) => [220, 0, 0],
            (false, true) => [0, 220, 0],
            (true, false) => [0, 0, 220],
            (false, false) => [220, 220, 220],
        }));
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode_image(&picture).unwrap();
        let mut exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([orientation as u8, 0, 0, 0, 0, 0, 0, 0]);
        jpeg.splice(2..2, exif);
        jpeg
    }

    #[test]
    fn a_phone_photo_stands_up_in_all_eight_orientations() {
        const R: char = 'r';
        let corners = |p: &image::RgbaImage| {
            let (w, h) = p.dimensions();
            [(4, 4), (w - 5, 4), (4, h - 5), (w - 5, h - 5)].map(|(x, y)| match p.get_pixel(x, y).0 {
                [r, g, b, _] if r > 150 && g > 150 && b > 150 => 'w',
                [r, ..] if r > 150 => R,
                [_, g, ..] if g > 150 => 'g',
                _ => 'b',
            })
        };
        let want = [[R, 'g', 'b', 'w'], ['g', R, 'w', 'b'], ['w', 'b', 'g', R], ['b', 'w', R, 'g'], [R, 'b', 'g', 'w'], ['b', R, 'w', 'g'], ['w', 'g', 'b', R], ['g', 'w', R, 'b']];
        for (i, want) in want.into_iter().enumerate() {
            let bytes = photo(64, 32, i as u16 + 1);
            let size = if i < 4 { (64, 32) } else { (32, 64) };
            assert_eq!(upright_size(&bytes), Some(size), "orientation {}", i + 1);
            let image = from_worker(bytes).unwrap();
            assert_eq!(upright_size(image.bytes()), Some(size), "what the chat draws is upright and isn't turned twice");
            let drawn = upright(image.bytes()).unwrap().into_rgba8();
            assert_eq!((drawn.dimensions(), corners(&drawn)), (size, want), "orientation {}", i + 1);
        }
        let avif = include_bytes!("../../gryt-image-worker/src/testdata/irot.avif");
        let lying = image::load_from_memory(avif).unwrap();
        assert_eq!(upright_size(avif), Some((lying.height(), lying.width())), "AVIF turns by its own box");
    }

    // Answers each request with what `answer` makes of its path.
    pub(crate) fn serve(answer: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static) -> String {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut lines = std::io::BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                lines.take_while(|l| !l.is_empty()).count();
                let (status, body) = answer(first.split(' ').nth(1).unwrap_or(""));
                let _ = s.write_all(format!("HTTP/1.1 {status} x\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes()).and_then(|_| s.write_all(&body));
            }
        });
        base
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..400 {
            if done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("{what}");
    }

    #[test]
    fn a_photo_over_four_megabytes_loads() {
        let mut big = photo(64, 32, 6);
        big.resize(5 * 1024 * 1024, 0);
        let url = format!("{}/api/uploads/files/f1", serve(move |_| (200, big.clone())));
        let images = Images::new();
        until("the big photo never loaded", || images.get(&url).is_some());
    }

    #[test]
    fn a_refused_picture_is_asked_again_with_a_new_signature_or_by_hand() {
        let tries = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let seen = tries.clone();
        let base = serve(move |path| {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if path.contains("e=1") { (401, Vec::new()) } else { (200, photo(64, 32, 1)) }
        });
        let url = |id: &str, e: u32| format!("{base}/api/uploads/files/{id}?u=u1&e={e}");
        let images = Images::new();
        assert!(images.get(&url("f1", 1)).is_none() && !images.gave_up(&url("f1", 1)), "still loading");
        until("a refused picture says so", || images.gave_up(&url("f1", 1)));
        for _ in 0..5 {
            images.get(&url("f1", 1));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(tries.load(std::sync::atomic::Ordering::SeqCst), 1, "the same address isn't asked over and over");
        until("a new signature loads it", || images.get(&url("f1", 2)).is_some());

        images.get(&url("f2", 1));
        until("refused", || images.gave_up(&url("f2", 1)));
        images.retry(&url("f2", 2));
        until("a retry loads it", || images.held.lock().unwrap().get(&gryt_core::files::cache_key(&url("f2", 2))).is_some_and(Option::is_some));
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
