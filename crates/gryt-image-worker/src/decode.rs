use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage};

pub const MAX_INPUT_PIXELS: u64 = 100_000_000;
pub const PIXEL_LIMIT: &str = "Input image exceeds pixel limit";
const GIF_FRAME_OUTSIDE: &str = "GIF frame lies outside the logical screen";

// image holds three RGBA8 canvases of the logical screen per GIF frame and checks them against max_alloc.
pub fn gif_limits(w: u32, h: u32) -> Limits {
    let mut l = Limits::default();
    l.max_alloc = l.max_alloc.map(|m| m.max(u64::from(w) * u64::from(h) * 12));
    l
}

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn looks_svg(b: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
    let t = head.trim_start_matches('\u{feff}').trim_start();
    (t.starts_with("<?xml") || t.starts_with("<svg") || t.starts_with("<!--")) && head.contains("<svg")
}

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

pub fn check_avif(b: &[u8], fmt: ImageFormat) -> Result<(), String> {
    if fmt != ImageFormat::Avif {
        return Ok(());
    }
    let (w, h) = avif_extent(b).ok_or("AVIF without an image size")?;
    check_pixels(w, h, 1)?;
    check_av1_frames(b)
}

// image runs dav1d with no frame size limit and ispe need not match the frames, so every frame is bounded here first.
pub fn check_av1_frames(b: &[u8]) -> Result<(), String> {
    let ctx = mp4parse::read_avif(&mut Cursor::new(b), mp4parse::ParseStrictness::Normal).map_err(err)?;
    let primary = ctx.primary_item_coded_data().filter(|d| !d.is_empty()).ok_or("AVIF without image data")?;
    av1_frames(primary, MAX_INPUT_PIXELS)?;
    match ctx.alpha_item_coded_data().filter(|d| !d.is_empty()) {
        Some(alpha) => av1_frames(alpha, MAX_INPUT_PIXELS),
        None => Ok(()),
    }
}

fn av1_frames(data: &[u8], limit: u64) -> Result<(), String> {
    let mut s = dav1d::Settings::new();
    s.set_frame_size_limit(u32::try_from(limit).map_err(err)?);
    let mut d = dav1d::Decoder::with_settings(&s).map_err(err)?;
    let mut sent = d.send_data(data.to_vec(), None, None, None);
    let (mut pictures, mut idle) = (0u64, false);
    loop {
        match d.get_picture() {
            Ok(p) => {
                if u64::from(p.width()) * u64::from(p.height()) > limit {
                    return Err(PIXEL_LIMIT.into());
                }
                pictures += 1;
                idle = false;
                continue;
            }
            Err(dav1d::Error::Again) => {}
            Err(e) => return Err(err(e)),
        }
        // The first get_picture after the last send_data does not drain frame threads; the second does.
        match sent {
            Err(dav1d::Error::Again) => sent = d.send_pending_data(),
            Ok(()) if !idle => idle = true,
            Ok(()) => break,
            Err(e) => return Err(err(e)),
        }
    }
    if pictures == 0 {
        return Err("AVIF without a frame".into());
    }
    Ok(())
}

pub struct Still {
    pub img: RgbaImage,
    pub orientation: Orientation,
    pub icc: Option<Vec<u8>>,
}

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

fn avif_extent(b: &[u8]) -> Option<(u32, u32)> {
    let meta = boxes(b).find(|(k, _)| k == b"meta")?.1.get(4..)?;
    let ipco = boxes(boxes(meta).find(|(k, _)| k == b"iprp")?.1).find(|(k, _)| k == b"ipco")?.1;
    boxes(ipco)
        .filter(|(k, _)| k == b"ispe")
        .filter_map(|(_, v)| Some((u32::from_be_bytes(v.get(4..8)?.try_into().ok()?), u32::from_be_bytes(v.get(8..12)?.try_into().ok()?))))
        .max_by_key(|(w, h)| u64::from(*w) * u64::from(*h))
}

pub fn frame_count(b: &[u8], fmt: ImageFormat) -> Result<u64, String> {
    match fmt {
        ImageFormat::WebP => Ok(b.get(12..).map_or(0, |body| riff(body).filter(|(k, _)| k == b"ANMF").count() as u64)),
        ImageFormat::Gif => gif_frames(b),
        _ => Ok(1),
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

fn gif_frames(b: &[u8]) -> Result<u64, String> {
    let Some(&flags) = b.get(10) else { return Ok(0) };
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
                n += 1;
                let Some(&f) = b.get(i + 9) else { break };
                if u16_at(i + 1) + u16_at(i + 5) > sw || u16_at(i + 3) + u16_at(i + 7) > sh {
                    return Err(GIF_FRAME_OUTSIDE.into());
                }
                i += 10 + if f & 0x80 != 0 { 3 << ((f & 7) + 1) } else { 0 } + 1;
                match skip_blocks(i) {
                    Some(next) => i = next,
                    None => break,
                }
            }
            _ => break,
        }
    }
    Ok(n)
}

type Srgb = std::sync::Arc<moxcms::Transform8BitExecutor>;

fn srgb_transform(icc: Option<&[u8]>) -> Option<Srgb> {
    use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
    let src = ColorProfile::new_from_slice(icc?).ok()?;
    if src.color_space != DataColorSpace::Rgb {
        return None;
    }
    src.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgba, TransformOptions::default()).ok()
}

pub fn to_srgb(img: &mut RgbaImage, icc: Option<&[u8]>) {
    if let Some(t) = srgb_transform(icc) {
        apply_srgb(img, &t);
    }
}

fn apply_srgb(img: &mut RgbaImage, t: &Srgb) {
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

static CMYK_ICC: &[u8] = include_bytes!("../data/cmyk.icm");

fn adobe_app14(b: &[u8]) -> bool {
    let mut i = 2;
    while let (Some(&0xff), Some(&m)) = (b.get(i), b.get(i + 1)) {
        if m == 0xff {
            i += 1;
            continue;
        }
        let Some(l) = b.get(i + 2..i + 4) else { break };
        if m == 0xda {
            break;
        }
        if m == 0xee && b.get(i + 4..i + 9) == Some(b"Adobe") {
            return true;
        }
        i += 2 + usize::from(u16::from_be_bytes([l[0], l[1]]));
    }
    false
}

fn black_point_lut(src: &moxcms::ColorProfile, t: &dyn moxcms::TransformExecutor<u16>) -> Result<Vec<u8>, String> {
    use moxcms::ProfileVersion::*;
    let lin = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let k = if matches!(src.version(), V4_0 | V4_1 | V4_2 | V4_3 | V4_4) {
        0.003_473_1
    } else {
        let mut black = [0u16; 3];
        t.transform(&[u16::MAX; 4], &mut black).map_err(err)?;
        let [r, g, b] = black.map(|c| lin(f64::from(c) / 65535.0));
        (0.2126 * r + 0.7152 * g + 0.0722 * b).min(0.184)
    };
    Ok((0..=u16::MAX)
        .map(|v| {
            let o = ((lin(f64::from(v) / 65535.0) - k) / (1.0 - k)).clamp(0.0, 1.0);
            let e = if o <= 0.003_130_8 { o * 12.92 } else { 1.055 * o.powf(1.0 / 2.4) - 0.055 };
            (e * 255.0).round() as u8
        })
        .collect())
}

fn cmyk_jpeg(b: &[u8], icc: Option<&[u8]>) -> Result<Option<RgbaImage>, String> {
    use moxcms::{ColorProfile, DataColorSpace, Layout, RenderingIntent, TransformOptions};
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let opts = DecoderOptions::default().set_strict_mode(false).set_max_width(usize::MAX).set_max_height(usize::MAX);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(b), opts);
    d.decode_headers().map_err(err)?;
    let space = d.input_colorspace().ok_or("JPEG without a colour space")?;
    if !matches!(space, ColorSpace::CMYK | ColorSpace::YCCK) {
        return Ok(None);
    }
    d.set_options(opts.jpeg_set_out_colorspace(space));
    let (w, h) = d.dimensions().ok_or("JPEG without a size")?;
    let mut px = d.decode().map_err(err)?;
    let invert = adobe_app14(b);
    for p in px.chunks_exact_mut(4) {
        if space == ColorSpace::YCCK {
            let (y, cb, cr) = (f32::from(p[0]), f32::from(p[1]) - 128.0, f32::from(p[2]) - 128.0);
            let rgb = [y + 1.402 * cr, y - 0.344_136 * cb - 0.714_136 * cr, y + 1.772 * cb];
            for (c, v) in p.iter_mut().zip(rgb) {
                *c = 255 - v.round().clamp(0.0, 255.0) as u8;
            }
        }
        if invert {
            p.iter_mut().for_each(|c| *c = 255 - *c);
        }
    }
    let src = icc.and_then(|i| ColorProfile::new_from_slice(i).ok()).filter(|p| p.color_space == DataColorSpace::Cmyk);
    let src = match src {
        Some(p) => p,
        None => ColorProfile::new_from_slice(CMYK_ICC).map_err(err)?,
    };
    let opts = TransformOptions { rendering_intent: RenderingIntent::Perceptual, ..TransformOptions::default() };
    let t = src.create_transform_16bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgb, opts).map_err(err)?;
    let lut = black_point_lut(&src, &*t)?;
    let row = w * 4;
    let (mut cmyk, mut rgb) = (vec![0u16; row * 64], vec![0u16; w * 3 * 64]);
    for chunk in px.chunks_mut(row * 64) {
        let (cmyk, rgb) = (&mut cmyk[..chunk.len()], &mut rgb[..chunk.len() / 4 * 3]);
        cmyk.iter_mut().zip(chunk.iter()).for_each(|(o, &i)| *o = u16::from(i) * 257);
        t.transform(cmyk, rgb).map_err(err)?;
        for (o, i) in chunk.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
            o.copy_from_slice(&[lut[usize::from(i[0])], lut[usize::from(i[1])], lut[usize::from(i[2])], 255]);
        }
    }
    let (w, h) = (u32::try_from(w).map_err(err)?, u32::try_from(h).map_err(err)?);
    RgbaImage::from_raw(w, h, px).map(Some).ok_or_else(|| "CMYK JPEG of the wrong size".into())
}

pub fn still(b: &[u8], fmt: ImageFormat, orient: bool) -> Result<Still, String> {
    if fmt == ImageFormat::Tiff
        && let Some(img) = crate::tiff_ycbcr::read(b)
    {
        return Ok(Still { img: img?, orientation: Orientation::NoTransforms, icc: None });
    }
    if fmt == ImageFormat::Jpeg && !jpeg_complete(b) {
        return Err("premature end of JPEG image".into());
    }
    check_avif(b, fmt)?;
    frame_count(b, fmt)?;
    let mut reader = ImageReader::with_format(Cursor::new(b), fmt);
    reader.limits(Limits::default());
    let mut dec = reader.into_decoder().map_err(err)?;
    let (w, h) = dec.dimensions();
    check_pixels(w, h, 1)?;
    let mut orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
    let mut icc = dec.icc_profile().ok().flatten();
    let cmyk = if fmt == ImageFormat::Jpeg { cmyk_jpeg(b, icc.as_deref())? } else { None };
    let mut img = match cmyk {
        Some(rgba) => {
            icc = None;
            DynamicImage::ImageRgba8(rgba)
        }
        None => DynamicImage::from_decoder(dec).map_err(err)?,
    };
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

fn bad_lzw(e: &image::ImageError) -> bool {
    std::iter::successors(Some(e as &dyn std::error::Error), |e| e.source()).any(|e| e.is::<weezl::LzwError>())
}

pub fn frames<'a>(b: &'a [u8], fmt: ImageFormat) -> Result<Option<Box<dyn Iterator<Item = Result<Frame, String>> + 'a>>, String> {
    let (w, h, srgb, frames) = match fmt {
        ImageFormat::Gif => {
            let mut d = GifDecoder::new(Cursor::new(b)).map_err(err)?;
            let (w, h) = d.dimensions();
            d.set_limits(gif_limits(w, h)).map_err(err)?;
            (w, h, None, d.into_frames())
        }
        ImageFormat::WebP => {
            let mut d = WebPDecoder::new(Cursor::new(b)).map_err(err)?;
            if !d.has_animation() {
                return Ok(None);
            }
            d.set_limits(Limits::default()).map_err(err)?;
            let (w, h) = d.dimensions();
            let srgb = srgb_transform(d.icc_profile().ok().flatten().as_deref());
            (w, h, srgb, d.into_frames())
        }
        _ => return Ok(None),
    };
    check_pixels(w, h, frame_count(b, fmt)?.max(1))?;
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
            // libvips ends a GIF at a broken later block, but fails it on bad LZW codes in any frame.
            (Err(e), _) if gif && read > 1 && !bad_lzw(&e) => return None,
            (Err(e), _) => Err(err(e)),
        };
        done = f.is_err();
        Some(f.map(|f| {
            let (num, den) = f.delay().numer_denom_ms();
            let mut img = f.into_buffer();
            if let Some(t) = &srgb {
                apply_srgb(&mut img, t);
            }
            Frame { delay_ms: if den == 0 { 0 } else { num / den }, img }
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
        assert_eq!(frame_count(&gif, ImageFormat::Gif), Ok(3));
    }

    #[test]
    fn gif_limits_cover_three_canvases() {
        let default = Limits::default().max_alloc;
        assert_eq!(gif_limits(100, 100).max_alloc, default);
        assert_eq!(gif_limits(6700, 6700).max_alloc, Some(6700 * 6700 * 12));
        assert!(default < Some(6700 * 6700 * 12));
    }

    #[test]
    fn refuses_a_gif_frame_outside_the_screen() {
        let gif = |left: u16, w: u16, h: u16| {
            let mut g = b"GIF89a\x04\x00\x04\x00\x00\x00\x00\x2c".to_vec();
            g.extend([left, 0, w, h].into_iter().flat_map(u16::to_le_bytes));
            g.extend([0, 2, 2, 0x44, 0x01, 0, 0x3b]);
            g
        };
        assert_eq!(frame_count(&gif(0, 4, 4), ImageFormat::Gif), Ok(1));
        for bad in [gif(0, 20000, 20000), gif(1, 4, 4), gif(0, 4, 5)] {
            assert_eq!(frame_count(&bad, ImageFormat::Gif).unwrap_err(), GIF_FRAME_OUTSIDE);
            assert_eq!(frames(&bad, ImageFormat::Gif).err().unwrap(), GIF_FRAME_OUTSIDE);
            assert_eq!(still(&bad, ImageFormat::Gif, false).err().unwrap(), GIF_FRAME_OUTSIDE);
        }
    }

    #[test]
    fn av1_frames_are_bounded() {
        let avif = crate::reencode::avif(&RgbaImage::new(64, 48), 50, 9).unwrap();
        assert_eq!(check_av1_frames(&avif), Ok(()));
        let ctx = mp4parse::read_avif(&mut Cursor::new(&avif), mp4parse::ParseStrictness::Normal).unwrap();
        let item = ctx.primary_item_coded_data().unwrap();
        assert_eq!(av1_frames(item, 64 * 48), Ok(()));
        let refused = av1_frames(item, 64 * 48 - 1).unwrap_err();
        assert_ne!(refused, PIXEL_LIMIT, "dav1d should refuse the frame before it allocates it");
        assert_eq!(av1_frames(&[0x12, 0x00], 64 * 48).unwrap_err(), "AVIF without a frame");
    }

    #[test]
    fn cmyk_like_libvips() {
        for (b, want) in [(&include_bytes!("testdata/cmyk.jpg")[..], [200, 49, 21]), (include_bytes!("testdata/ycck.jpg"), [191, 81, 44])] {
            let px = still(b, ImageFormat::Jpeg, true).unwrap().img.get_pixel(8, 8).0;
            assert!(px.iter().zip(want).all(|(&a, b)| a.abs_diff(b) <= 3), "{px:?} against {want:?}");
        }
    }

    fn gif_of(frames: &[&[u8]], tail: &[u8]) -> Vec<u8> {
        let mut g = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff".to_vec();
        for data in frames {
            g.extend_from_slice(b"\x21\xf9\x04\x00\x0a\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02");
            g.extend_from_slice(data);
        }
        g.extend_from_slice(tail);
        g
    }

    #[test]
    fn a_broken_later_gif_frame_like_libvips() {
        let (good, bad_code): (&[u8], &[u8]) = (b"\x02\x44\x01\x00", b"\x01\x3c\x00");
        let read = |b: &[u8]| frames(b, ImageFormat::Gif).unwrap().unwrap().take(8).map(|f| f.is_ok()).collect::<Vec<_>>();
        assert_eq!(read(&gif_of(&[good, good, good], b";")), [true, true, true]);
        assert_eq!(read(&gif_of(&[good, good, bad_code], b";")), [true, true, false]);
        assert_eq!(read(&gif_of(&[good, good], b"\x99")), [true, true]);
    }

    fn with_chunks(webp: &[u8], chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut out = webp.to_vec();
        for (tag, data) in chunks {
            out.extend_from_slice(*tag);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
            if data.len() % 2 == 1 {
                out.push(0);
            }
        }
        let size = (out.len() - 8) as u32;
        out[4..8].copy_from_slice(&size.to_le_bytes());
        out
    }

    #[test]
    fn animated_webp_frames_get_icc_but_keep_their_orientation() {
        let mut second = RgbaImage::from_pixel(8, 4, image::Rgba([40, 200, 60, 255]));
        let first = second.clone();
        second.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        let anim = crate::webp_anim::encode(&[(first, 100), (second, 100)]).unwrap();
        let exif = b"II*\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
        let icc = moxcms::ColorProfile::new_adobe_rgb().encode().unwrap();
        let tagged = with_chunks(&anim, &[(b"EXIF", exif), (b"ICCP", &icc)]);
        let all = |b: &[u8]| frames(b, ImageFormat::WebP).unwrap().unwrap().take(4).map(|f| f.unwrap().img).collect::<Vec<_>>();
        let plain = all(&anim);
        let tinted = all(&tagged);
        assert_eq!(tinted.iter().map(|f| f.dimensions()).collect::<Vec<_>>(), [(8, 4), (8, 4)]);
        for f in &tinted {
            let (p, t) = (plain[0].get_pixel(4, 2).0, f.get_pixel(4, 2).0);
            assert!(t[0] + 20 < p[0] && t[1].abs_diff(p[1]) < 12, "{t:?} against {p:?}");
        }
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
