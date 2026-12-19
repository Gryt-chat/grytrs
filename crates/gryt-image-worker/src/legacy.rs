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

fn format(b: &[u8]) -> Result<ImageFormat, String> {
    match decode::format(b) {
        Err(_) if image::guess_format(b).ok() == Some(ImageFormat::Tiff) => match crate::tiff_ycbcr::compression_allowed(b) {
            true => Ok(ImageFormat::Tiff),
            false => Err("Unsupported TIFF compression".into()),
        },
        f => f,
    }
}

fn check_header(b: &[u8], animated: bool) -> Result<ImageFormat, String> {
    let fmt = format(b)?;
    decode::check_avif(b, fmt)?;
    let (w, h) = match fmt {
        ImageFormat::Tiff => tiff::decoder::Decoder::new(Cursor::new(b)).and_then(|mut d| d.dimensions()).map_err(err)?,
        _ => ImageReader::with_format(Cursor::new(b), fmt).into_dimensions().map_err(err)?,
    };
    let frames = if animated { decode::frame_count(b, fmt)?.max(1) } else { 1 };
    if u64::from(w) * u64::from(h) * frames > MAX_INPUT_PIXELS {
        return Err(PIXEL_LIMIT.into());
    }
    Ok(fmt)
}

pub fn colour_of(b: &[u8]) -> Option<String> {
    let fmt = format(b).ok()?;
    std::panic::catch_unwind(|| decode::still(b, fmt, true).ok().and_then(|s| colour::dominant(&s.img))).ok().flatten()
}

pub fn thumbnail_cover(b: &[u8], px: u32) -> Result<Vec<u8>, String> {
    let fmt = format(b)?;
    let mut s = decode::still(b, fmt, true)?;
    decode::to_srgb(&mut s.img, s.icc.as_deref());
    avif(&pixels::fit(s.img, px, Some(px), true, false), 75, 4)
}

pub fn process(store: &Store, file_id: &str, raw_key: &str, content_type: &str, raw_bytes: i64, max_bytes: i64) -> Result<Processed, String> {
    let cap = crate::reencode::MAX_QUARANTINE_BYTES.max(usize::try_from(max_bytes).unwrap_or(0).saturating_add(16 * 1024 * 1024));
    let raw = store.get(raw_key, cap)?;
    let mime = content_type.to_ascii_lowercase();
    let (is_gif, is_webp, is_avif) = (mime == "image/gif", mime == "image/webp", mime == "image/avif");
    let fmt = check_header(&raw, is_gif || is_webp)?;
    let animated = is_webp && fmt == ImageFormat::WebP && decode::frames(&raw, fmt)?.is_some();
    let keep = is_gif || is_avif || (is_webp && animated);
    let still = decode::still(&raw, fmt, false);

    let mut out = Processed::default();
    if !keep && max_bytes > 0 && raw_bytes > max_bytes {
        let s = still.as_ref().map_err(Clone::clone)?;
        let mut img = s.img.clone();
        decode::to_srgb(&mut img, s.icc.as_deref());
        let mut img = image::DynamicImage::ImageRgba8(img);
        img.apply_orientation(s.orientation);
        let body = avif(&img.into_rgba8(), 75, 4)?;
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
        if let Ok(thumb) = avif(&thumb.into_rgba8(), 75, 4) {
            let key = format!("thumbnails/{file_id}.avif");
            store.put(&key, &thumb, "image/avif")?;
            out.thumb_key = Some(key);
        }
        out.colour = colour::dominant(&s.img);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tiff_where_sharp_does() {
        let mut rgb = Vec::new();
        let px: Vec<u8> = (0..40 * 30).flat_map(|_| [200, 30, 30]).collect();
        tiff::encoder::TiffEncoder::new(Cursor::new(&mut rgb)).unwrap().write_image::<tiff::encoder::colortype::RGB8>(40, 30, &px).unwrap();
        let ycbcr_cases: serde_json::Value = serde_json::from_str(include_str!("testdata/ycbcr_corpus.json")).unwrap();
        let ycbcr_cases = ycbcr_cases.as_array().unwrap();
        let ycbcr = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, ycbcr_cases[0]["input"].as_str().unwrap()).unwrap();
        let dir = std::env::temp_dir().join(format!("gryt-legacy-tiff-{}", std::process::id()));
        let store = Store::new(dir.clone());
        for (name, b) in [("rgb", &rgb), ("ycbcr", &ycbcr)] {
            let key = format!("uploads/{name}.tiff");
            store.put(&key, b, "image/tiff").unwrap();
            let out = process(&store, name, &key, "image/tiff", b.len() as i64, b.len() as i64 - 1).unwrap();
            assert_eq!((out.new_mime, out.thumb_key.is_some(), out.colour.is_some()), (Some("image/avif"), true, true), "{name}");
        }
        assert_eq!(colour_of(&rgb).as_deref(), Some("#c81818"));
        let jpeg = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, ycbcr_cases.iter().find(|c| c["name"] == "tc-jpeg.tiff").unwrap()["input"].as_str().unwrap()).unwrap();
        store.put("uploads/jpeg.tiff", &jpeg, "image/tiff").unwrap();
        assert_eq!(process(&store, "jpeg", "uploads/jpeg.tiff", "image/tiff", 1, 0).unwrap_err(), "Unsupported TIFF compression");
        assert_eq!(colour_of(&jpeg), None);
        assert!(crate::reencode::reencode(&rgb, crate::reencode::Use::Upload).unwrap_err().contains("tiff"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
