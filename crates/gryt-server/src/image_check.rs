use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

pub(crate) const MAX_INPUT_PIXELS: u64 = 100_000_000;
pub(crate) const UNREADABLE: &str = "Image appears to be corrupt or unreadable.";
const HEIC: &str = "HEIC photos aren't supported yet. Send it as a JPEG or PNG.";
const SVG: &str = "SVG images are not accepted. Please upload a PNG, JPEG, GIF, WebP or AVIF.";
const NO_JAIL: &str = "This server can't take pictures right now. Its image jail isn't running.";

static IN_PROCESS: AtomicBool = AtomicBool::new(false);

pub(crate) fn allow_in_process() {
    IN_PROCESS.store(true, Ordering::Relaxed);
}

// Pictures from members are decoded in the worker's jail. Doing it here needs GRYT_ALLOW_UNJAILED_IMAGES=1 or a NODE_ENV that isn't production.
pub(crate) fn in_process() -> Result<(), &'static str> {
    let env = |k: &str| std::env::var(k).ok();
    if cfg!(test) || IN_PROCESS.load(Ordering::Relaxed) || gryt_image_worker::jail::unjailed_allowed(env("GRYT_ALLOW_UNJAILED_IMAGES").as_deref(), env("NODE_ENV").as_deref()) {
        return Ok(());
    }
    Err(NO_JAIL)
}

pub(crate) struct Checked {
    pub width: u64,
    pub height: u64,
    pub pages: Option<u64>,
}

fn looks_svg(b: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
    let t = head.trim_start_matches('\u{feff}').trim_start();
    (t.starts_with("<?xml") || t.starts_with("<svg") || t.starts_with("<!--")) && head.contains("<svg")
}

fn boxes(mut b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
        let kind: [u8; 4] = b.get(4..8)?.try_into().ok()?;
        let (head, size) = if size == 1 { (16, usize::try_from(u64::from_be_bytes(b.get(8..16)?.try_into().ok()?)).ok()?) } else { (8, if size == 0 { b.len() } else { size }) };
        let body = b.get(head..size)?;
        b = &b[size..];
        Some((kind, body))
    })
}

fn ipco(b: &[u8]) -> Option<&[u8]> {
    boxes(b).find(|(k, _)| k == b"ftyp")?;
    let meta = boxes(b).find(|(k, _)| k == b"meta")?.1.get(4..)?;
    Some(boxes(boxes(meta).find(|(k, _)| k == b"iprp")?.1).find(|(k, _)| k == b"ipco")?.1)
}

fn is_heic(b: &[u8]) -> bool {
    ipco(b).is_some_and(|p| boxes(p).any(|(k, _)| k == *b"hvcC"))
}

fn avif_extent(b: &[u8]) -> Option<(u32, u32)> {
    boxes(ipco(b)?)
        .filter(|(k, _)| k == b"ispe")
        .filter_map(|(_, v)| Some((u32::from_be_bytes(v.get(4..8)?.try_into().ok()?), u32::from_be_bytes(v.get(8..12)?.try_into().ok()?))))
        .max_by_key(|(w, h)| u64::from(*w) * u64::from(*h))
}

fn jpeg_complete(b: &[u8]) -> bool {
    let mut i = 2;
    while i + 2 <= b.len() {
        if b[i] != 0xff || b[i + 1] == 0xff {
            i += 1;
            continue;
        }
        let marker = b[i + 1];
        if marker == 0x01 || (0xd0..=0xd8).contains(&marker) {
            i += 2;
            continue;
        }
        let Some(len) = b.get(i + 2..i + 4).map(|l| usize::from(u16::from_be_bytes([l[0], l[1]]))) else { return false };
        if marker == 0xda {
            return b.get(i + 2 + len..).is_some_and(|scan| scan.windows(2).any(|w| w == [0xff, 0xd9]));
        }
        i += 2 + len;
    }
    false
}

fn riff(mut b: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let kind: [u8; 4] = b.get(..4)?.try_into().ok()?;
        let len = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize;
        let body = b.get(8..8 + len).unwrap_or(&b[8..]);
        b = b.get(8 + len + (len & 1)..).unwrap_or(&[]);
        Some((kind, body))
    })
}

fn riff_whole(mut b: &[u8]) -> bool {
    while !b.is_empty() {
        let Some(len) = b.get(4..8).map(|l| u32::from_le_bytes(l.try_into().unwrap()) as usize) else { return false };
        let Some(end) = len.checked_add(8 + (len & 1)) else { return false };
        b = match b.get(end..) {
            Some(rest) => rest,
            None if len + 8 == b.len() => &[],
            None => return false,
        };
    }
    true
}

fn webp_animation_whole(b: &[u8]) -> bool {
    let size = b.get(4..8).map_or(0, |l| u32::from_le_bytes(l.try_into().unwrap()) as usize);
    size + 8 == b.len() && riff_whole(&b[12..]) && riff(&b[12..]).filter(|(k, _)| k == b"ANMF").all(|(_, f)| f.get(16..).is_some_and(riff_whole))
}

fn gif_frames(b: &[u8]) -> Option<u64> {
    let Some(&flags) = b.get(10) else { return Some(0) };
    let u16_at = |i: usize| b.get(i..i + 2).map_or(0, |v| u32::from(u16::from_le_bytes([v[0], v[1]])));
    let (sw, sh) = (u16_at(6), u16_at(8));
    let mut i = 13 + if flags & 0x80 != 0 { 3 << ((flags & 7) + 1) } else { 0 };
    let skip_blocks = |mut i: usize| {
        while let Some(&n) = b.get(i) {
            i += 1 + usize::from(n);
            if n == 0 {
                return Some(i);
            }
        }
        None
    };
    let mut n = 0;
    while let Some(&tag) = b.get(i) {
        match tag {
            0x21 => match skip_blocks(i + 2) {
                Some(next) => i = next,
                None => break,
            },
            0x2c => {
                let Some(&f) = b.get(i + 9) else { break };
                if u16_at(i + 1) + u16_at(i + 5) > sw || u16_at(i + 3) + u16_at(i + 7) > sh {
                    return None;
                }
                i += 10 + if f & 0x80 != 0 { 3 << ((f & 7) + 1) } else { 0 } + 1;
                match skip_blocks(i) {
                    Some(next) => i = next,
                    None => break,
                }
                n += 1;
            }
            _ => break,
        }
    }
    Some(n)
}

fn decode_first(b: &[u8], fmt: ImageFormat) -> image::ImageResult<()> {
    match fmt {
        ImageFormat::Gif => {
            let mut d = GifDecoder::new(Cursor::new(b))?;
            let (w, h) = d.dimensions();
            d.set_limits(gryt_image_worker::decode::gif_limits(w, h))?;
            d.into_frames().next().transpose()?;
        }
        ImageFormat::WebP => {
            let mut d = WebPDecoder::new(Cursor::new(b))?;
            d.set_limits(Limits::default())?;
            DynamicImage::from_decoder(d)?;
        }
        _ => {
            let mut r = ImageReader::with_format(Cursor::new(b), fmt);
            r.limits(Limits::default());
            DynamicImage::from_decoder(r.into_decoder()?)?;
        }
    }
    Ok(())
}

fn dimensions(b: &[u8], fmt: ImageFormat) -> image::ImageResult<(u32, u32)> {
    let mut r = ImageReader::with_format(Cursor::new(b), fmt);
    r.limits(Limits::default());
    Ok(r.into_decoder()?.dimensions())
}

pub(crate) fn validate(b: &[u8], animated: bool) -> Result<Checked, &'static str> {
    in_process()?;
    if looks_svg(b) {
        return Err(SVG);
    }
    if is_heic(b) {
        return Err(HEIC);
    }
    let fmt = match image::guess_format(b) {
        _ if b.starts_with(&[0xff, 0xd8]) => ImageFormat::Jpeg,
        Ok(f @ (ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Avif | ImageFormat::Tiff)) => f,
        _ => return Err(UNREADABLE),
    };
    if fmt == ImageFormat::Tiff && !gryt_image_worker::tiff_ycbcr::compression_allowed(b) {
        return Err(UNREADABLE);
    }
    let ycbcr = (fmt == ImageFormat::Tiff).then(|| gryt_image_worker::tiff_ycbcr::read(b)).flatten();
    let (w, h) = match (&ycbcr, fmt) {
        (Some(read), _) => read.as_ref().map_err(|_| UNREADABLE)?.dimensions(),
        (None, ImageFormat::Avif) => avif_extent(b).ok_or(UNREADABLE)?,
        (None, _) => dimensions(b, fmt).map_err(|_| UNREADABLE)?,
    };
    let pages = match fmt {
        ImageFormat::Gif => Some(gif_frames(b).ok_or(UNREADABLE)?),
        ImageFormat::WebP => Some(riff(b.get(12..).unwrap_or(&[])).filter(|(k, _)| k == b"ANMF").count() as u64).filter(|n| *n > 0),
        ImageFormat::Avif | ImageFormat::Tiff => Some(1),
        _ => None,
    };
    let stacked = if animated { pages.unwrap_or(1).max(1) } else { 1 };
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) * stacked > MAX_INPUT_PIXELS {
        return Err(UNREADABLE);
    }
    if (fmt == ImageFormat::Jpeg && !jpeg_complete(b)) || (fmt == ImageFormat::WebP && pages.is_some() && !webp_animation_whole(b)) {
        return Err(UNREADABLE);
    }
    if fmt == ImageFormat::Avif {
        gryt_image_worker::decode::check_av1_frames(b).map_err(|_| UNREADABLE)?;
    }
    if ycbcr.is_none() {
        decode_first(b, fmt).map_err(|_| UNREADABLE)?;
    }
    Ok(Checked { width: w.into(), height: u64::from(h) * stacked, pages })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use serde_json::{Value, json};

    #[test]
    fn matches_sharp_on_the_corpus() {
        let d: Value = serde_json::from_str(include_str!("image_corpus.json")).unwrap();
        let mut diffs = Vec::new();
        for case in d.as_array().unwrap() {
            let input = base64::engine::general_purpose::STANDARD.decode(case["input"].as_str().unwrap()).unwrap();
            let got = match validate(&input, case["animated"] == true) {
                Ok(c) => json!({ "valid": true, "width": c.width, "height": c.height, "pages": c.pages }),
                Err(reason) => json!({ "valid": false, "reason": reason }),
            };
            let want = &case["out"];
            let same = want["valid"] == got["valid"] && want["reason"] == got["reason"] && want["width"] == got["width"] && want["height"] == got["height"] && want.get("pages").unwrap_or(&Value::Null) == &got["pages"];
            if !same && case.get("rust") != Some(&got) {
                diffs.push(format!("{} animated={}: want {want} got {got}", case["name"], case["animated"]));
            }
        }
        assert!(diffs.is_empty(), "{} diffs:\n{}", diffs.len(), diffs.join("\n"));
    }

    #[test]
    fn refuses_a_gif_frame_outside_the_screen() {
        let mut gif = b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x2c\x00\x00\x00\x00\x20\x4e\x20\x4e".to_vec();
        gif.extend([0, 2, 2, 0x44, 0x01, 0, 0x3b]);
        assert_eq!(validate(&gif, true).err(), Some(UNREADABLE));
    }

    #[test]
    fn reads_a_subsampled_ycbcr_tiff() {
        let d: Value = serde_json::from_str(include_str!("../../gryt-image-worker/src/testdata/ycbcr_corpus.json")).unwrap();
        for case in d.as_array().unwrap() {
            let c = validate(&base64::engine::general_purpose::STANDARD.decode(case["input"].as_str().unwrap()).unwrap(), false);
            if case["name"].as_str().unwrap().starts_with("tc-jpeg") {
                assert_eq!(c.err(), Some(UNREADABLE), "{}", case["name"]);
                continue;
            }
            let c = c.unwrap();
            assert_eq!((json!(c.width), json!(c.height), c.pages), (case["width"].clone(), case["height"].clone(), Some(1)), "{}", case["name"]);
        }
    }
}
