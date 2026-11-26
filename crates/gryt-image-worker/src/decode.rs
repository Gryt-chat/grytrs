//! Opening a stranger's file with bounds: the format from its first bytes, the pixel count from
//! its header before any pixel is decoded, and the decoders' own allocation cap.

use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};

/// sharp's `limitInputPixels`; for an animation it counts every frame that's read.
pub const MAX_INPUT_PIXELS: u64 = 100_000_000;
pub const PIXEL_LIMIT: &str = "Input image exceeds pixel limit";

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn looks_svg(b: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
    let t = head.trim_start_matches('\u{feff}').trim_start();
    (t.starts_with("<?xml") || t.starts_with("<svg") || t.starts_with("<!--")) && head.contains("<svg")
}

/// The formats sharp would hand on, named the way its errors name them.
pub fn format(b: &[u8]) -> Result<ImageFormat, String> {
    if looks_svg(b) {
        return Err("Unsupported image format: svg".into());
    }
    // libjpeg needs only SOI; guess_format wants a marker straight after it.
    if b.starts_with(&[0xff, 0xd8]) {
        return Ok(ImageFormat::Jpeg);
    }
    match image::guess_format(b) {
        Ok(f @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Avif)) => Ok(f),
        Ok(ImageFormat::Tiff) => Err("Unsupported image format: tiff".into()),
        _ => Err("Input buffer contains unsupported image format".into()),
    }
}

fn check_pixels(w: u32, h: u32, frames: u64) -> Result<(), String> {
    if w == 0 || h == 0 {
        return Err("Input image has no pixels".into());
    }
    if u64::from(w) * u64::from(h) * frames > MAX_INPUT_PIXELS {
        return Err(PIXEL_LIMIT.into());
    }
    Ok(())
}

/// An AVIF with no `ispe`, or one over the cap, is refused before it is opened.
pub fn check_avif(b: &[u8], fmt: ImageFormat) -> Result<(), String> {
    if fmt != ImageFormat::Avif {
        return Ok(());
    }
    let (w, h) = avif_extent(b).ok_or("AVIF without an image size")?;
    check_pixels(w, h, 1)
}

pub struct Still {
    pub img: RgbaImage,
    /// Left for the caller to apply when `still` was asked not to.
    pub orientation: Orientation,
    /// Not yet applied: sharp's `stats()` reads the pixels as stored, its pipeline converts them.
    pub icc: Option<Vec<u8>>,
}

/// libjpeg calls a scan that ends before its EOI marker truncated, and sharp's `failOn` with it;
/// zune-jpeg fills the rest in grey. Past the first SOS, 0xFF is only ever stuffed or a marker.
fn jpeg_complete(b: &[u8]) -> bool {
    let mut i = 2;
    while i + 2 <= b.len() {
        // Stray bytes between segments only make libjpeg warn.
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

/// The children of an ISO-BMFF box body, as (type, body). Stops at the first box that doesn't fit.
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

/// The largest `ispe` in an AVIF's `meta`, read before dav1d sees the file: image's decoder
/// decodes the whole picture as soon as it's opened.
fn avif_extent(b: &[u8]) -> Option<(u32, u32)> {
    let meta = boxes(b).find(|(k, _)| k == b"meta")?.1.get(4..)?;
    let ipco = boxes(boxes(meta).find(|(k, _)| k == b"iprp")?.1).find(|(k, _)| k == b"ipco")?.1;
    boxes(ipco)
        .filter(|(k, _)| k == b"ispe")
        .filter_map(|(_, v)| Some((u32::from_be_bytes(v.get(4..8)?.try_into().ok()?), u32::from_be_bytes(v.get(8..12)?.try_into().ok()?))))
        .max_by_key(|(w, h)| u64::from(*w) * u64::from(*h))
}

/// Frames in a GIF or animated WebP, counted from the container without decoding any, so the
/// pixel cap covers every frame as sharp's `pages: -1` does.
pub fn frame_count(b: &[u8], fmt: ImageFormat) -> u64 {
    match fmt {
        ImageFormat::WebP => b.get(12..).map_or(0, |body| riff(body).filter(|(k, _)| k == b"ANMF").count() as u64),
        ImageFormat::Gif => gif_frames(b),
        _ => 1,
    }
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

fn gif_frames(b: &[u8]) -> u64 {
    let Some(&flags) = b.get(10) else { return 0 };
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
                n += 1;
                let Some(&f) = b.get(i + 9) else { break };
                i += 10 + if f & 0x80 != 0 { 3 << ((f & 7) + 1) } else { 0 } + 1;
                match skip_blocks(i) {
                    Some(next) => i = next,
                    None => break,
                }
            }
            _ => break,
        }
    }
    n
}

/// An embedded RGB profile converted to sRGB, as sharp does before writing anything out.
pub fn to_srgb(img: &mut RgbaImage, icc: Option<&[u8]>) {
    let Some(icc) = icc else { return };
    use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
    let Ok(src) = ColorProfile::new_from_slice(icc) else { return };
    if src.color_space != DataColorSpace::Rgb {
        return;
    }
    let Ok(t) = src.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgba, TransformOptions::default()) else { return };
    let row = img.width() as usize * 4;
    let mut out = vec![0u8; row * 64];
    for chunk in img.chunks_mut(row * 64) {
        let out = &mut out[..chunk.len()];
        if t.transform(chunk, out).is_err() {
            return;
        }
        chunk.copy_from_slice(out);
    }
}

/// The first picture in full, turned upright when `orient`.
pub fn still(b: &[u8], fmt: ImageFormat, orient: bool) -> Result<Still, String> {
    if fmt == ImageFormat::Jpeg && !jpeg_complete(b) {
        return Err("premature end of JPEG image".into());
    }
    check_avif(b, fmt)?;
    let mut reader = ImageReader::with_format(Cursor::new(b), fmt);
    reader.limits(Limits::default());
    let mut dec = reader.into_decoder().map_err(err)?;
    let (w, h) = dec.dimensions();
    check_pixels(w, h, 1)?;
    let mut orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
    let icc = dec.icc_profile().ok().flatten();
    let mut img = DynamicImage::from_decoder(dec).map_err(err)?;
    if orient {
        img.apply_orientation(orientation);
        orientation = Orientation::NoTransforms;
    }
    Ok(Still { img: img.into_rgba8(), orientation, icc })
}

pub struct Frame {
    pub img: RgbaImage,
    pub delay_ms: u32,
}

/// Composited frames of a GIF or animated WebP, or None for any other file. Each frame is
/// checked against the pixel cap before the next is decoded.
pub fn frames<'a>(b: &'a [u8], fmt: ImageFormat) -> Result<Option<Box<dyn Iterator<Item = Result<Frame, String>> + 'a>>, String> {
    let (w, h, frames) = match fmt {
        ImageFormat::Gif => {
            let mut d = GifDecoder::new(Cursor::new(b)).map_err(err)?;
            d.set_limits(Limits::default()).map_err(err)?;
            let (w, h) = d.dimensions();
            (w, h, d.into_frames())
        }
        ImageFormat::WebP => {
            let mut d = WebPDecoder::new(Cursor::new(b)).map_err(err)?;
            if !d.has_animation() {
                return Ok(None);
            }
            d.set_limits(Limits::default()).map_err(err)?;
            let (w, h) = d.dimensions();
            (w, h, d.into_frames())
        }
        _ => return Ok(None),
    };
    check_pixels(w, h, frame_count(b, fmt).max(1))?;
    let (mut frames, mut read, mut done, gif) = (frames, 0u64, false, fmt == ImageFormat::Gif);
    Ok(Some(Box::new(std::iter::from_fn(move || {
        if done {
            return None;
        }
        let f = frames.next()?;
        read += 1;
        let f = match (f, check_pixels(w, h, read)) {
            (_, Err(e)) => Err(e),
            (Ok(f), Ok(())) => Ok(f),
            // libvips keeps the frames of a cut-off GIF that decoded; a broken first frame is still an error.
            (Err(_), _) if gif && read > 1 => return None,
            (Err(e), _) => Err(err(e)),
        };
        done = f.is_err();
        Some(f.map(|f| {
            let (num, den) = f.delay().numer_denom_ms();
            Frame { delay_ms: if den == 0 { 0 } else { num / den }, img: f.into_buffer() }
        }))
    }))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sizes_from_containers() {
        let avif = crate::reencode::avif(&RgbaImage::new(40, 24), 50, 9).unwrap();
        assert_eq!(avif_extent(&avif), Some((40, 24)));
        let mut gif = Vec::new();
        let frames = (0..3).map(|_| image::Frame::new(RgbaImage::new(5, 5)));
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frames(frames).unwrap();
        assert_eq!(frame_count(&gif, ImageFormat::Gif), 3);
    }

    #[test]
    fn jpeg_walk() {
        let mut j = Vec::new();
        image::RgbImage::new(8, 8).write_to(&mut Cursor::new(&mut j), ImageFormat::Jpeg).unwrap();
        assert!(jpeg_complete(&j));
        let mut stray = j[..2].to_vec();
        stray.extend_from_slice(&[0x00, 0x13]);
        stray.extend_from_slice(&j[2..]);
        assert!(jpeg_complete(&stray));
        assert!(!jpeg_complete(&j[..j.len() - 2]));
    }
}
