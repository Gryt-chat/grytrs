//! `processImage.ts`: a picture stored outside quarantine. It stays where it is, gets a
//! thumbnail and a colour, and is swapped for an AVIF only when it's over the upload limit.

use std::io::Cursor;

use image::{ImageFormat, ImageReader};

use crate::decode::{self, MAX_INPUT_PIXELS, PIXEL_LIMIT, err};
use crate::reencode::avif;
use crate::storage::Store;
use crate::{colour, pixels};

#[derive(Default, Debug)]
pub struct Processed {
    pub new_key: Option<String>,
    pub new_mime: Option<&'static str>,
    pub new_size: Option<usize>,
    pub thumb_key: Option<String>,
    pub colour: Option<String>,
}

/// sharp's `metadata()`. With `animated` the pixel cap counts every frame, so they're counted here.
fn check_header(b: &[u8], animated: bool) -> Result<ImageFormat, String> {
    let fmt = decode::format(b)?;
    decode::check_avif(b, fmt)?;
    let (w, h) = ImageReader::with_format(Cursor::new(b), fmt).into_dimensions().map_err(err)?;
    let frames = if animated { decode::frame_count(b, fmt).max(1) } else { 1 };
    if u64::from(w) * u64::from(h) * frames > MAX_INPUT_PIXELS {
        return Err(PIXEL_LIMIT.into());
    }
    Ok(fmt)
}

/// `findDominantColor` on stored bytes. Never fails: a colour is a nicety.
pub fn colour_of(b: &[u8]) -> Option<String> {
    let fmt = decode::format(b).ok()?;
    std::panic::catch_unwind(|| decode::still(b, fmt, true).ok().and_then(|s| colour::dominant(&s.img))).ok().flatten()
}

pub fn thumbnail_cover(b: &[u8], px: u32) -> Result<Vec<u8>, String> {
    let fmt = decode::format(b)?;
    let mut s = decode::still(b, fmt, true)?;
    decode::to_srgb(&mut s.img, s.icc.as_deref());
    avif(&pixels::fit(s.img, px, Some(px), true, false), 50, 4)
}

pub fn process(store: &Store, file_id: &str, raw_key: &str, content_type: &str, raw_bytes: i64, max_bytes: i64) -> Result<Processed, String> {
    let cap = crate::reencode::MAX_QUARANTINE_BYTES.max(usize::try_from(max_bytes).unwrap_or(0).saturating_add(16 * 1024 * 1024));
    let raw = store.get(raw_key, cap)?;
    let mime = content_type.to_ascii_lowercase();
    let (is_gif, is_webp, is_avif) = (mime == "image/gif", mime == "image/webp", mime == "image/avif");
    let fmt = check_header(&raw, is_gif || is_webp)?;
    let animated = is_webp && fmt == ImageFormat::WebP && decode::frames(&raw, fmt)?.is_some();
    let keep = is_gif || is_avif || (is_webp && animated);
    // Turned upright only after the resize, so a thumbnail is 320 across the stored pixels.
    let still = decode::still(&raw, fmt, false);

    let mut out = Processed::default();
    if !keep && max_bytes > 0 && raw_bytes > max_bytes {
        let s = still.as_ref().map_err(Clone::clone)?;
        let mut img = s.img.clone();
        decode::to_srgb(&mut img, s.icc.as_deref());
        let mut img = image::DynamicImage::ImageRgba8(img);
        img.apply_orientation(s.orientation);
        // ravif's 40 lands near sharp's default 50 at effort 4 in size, which decides if it fits.
        let body = avif(&img.into_rgba8(), 40, 4)?;
        if body.len() as i64 <= max_bytes {
            let key = format!("uploads/{file_id}.avif");
            store.put(&key, &body, "image/avif")?;
            if key != raw_key {
                let _ = store.delete(raw_key);
            }
            (out.new_key, out.new_mime, out.new_size) = (Some(key), Some("image/avif"), Some(body.len()));
        }
    }
    if let Ok(s) = &still {
        let mut thumb = pixels::fit(s.img.clone(), 320, None, true, true);
        decode::to_srgb(&mut thumb, s.icc.as_deref());
        let mut thumb = image::DynamicImage::ImageRgba8(thumb);
        thumb.apply_orientation(s.orientation);
        if let Ok(thumb) = avif(&thumb.into_rgba8(), 50, 4) {
            let key = format!("thumbnails/{file_id}.avif");
            store.put(&key, &thumb, "image/avif")?;
            out.thumb_key = Some(key);
        }
        out.colour = colour::dominant(&s.img);
    }
    Ok(out)
}
