use std::sync::Arc;

use gryt_image_worker::{decode, pixels, reencode, webp_anim};
use image::{ImageFormat, RgbaImage};
use rusqlite::Connection;

use crate::http::State;

fn format(bytes: &[u8]) -> Result<ImageFormat, String> {
    crate::image_check::in_process()?;
    decode::format(bytes).or_else(|e| if image::guess_format(bytes).ok() == Some(ImageFormat::Tiff) { Ok(ImageFormat::Tiff) } else { Err(e) })
}

fn colour_of(bytes: &[u8]) -> Option<String> {
    let fmt = format(bytes).ok()?;
    std::panic::catch_unwind(|| decode::still(bytes, fmt, true).ok().and_then(|s| gryt_image_worker::colour::dominant(&s.img))).ok().flatten()
}

pub(crate) fn server_icon(bytes: &[u8], animated: bool) -> Result<Vec<u8>, String> {
    let fmt = format(bytes)?;
    let cut = |img| pixels::fit(img, 256, Some(256), true, false);
    let mut frames = Vec::new();
    if animated && let Some(it) = decode::frames(bytes, fmt)? {
        for f in it {
            let f = f?;
            frames.push((cut(f.img), f.delay_ms));
        }
    }
    if frames.is_empty() {
        let mut s = decode::still(bytes, fmt, false)?;
        decode::to_srgb(&mut s.img, s.icc.as_deref());
        frames.push((cut(s.img), 0));
    }
    if animated { webp_anim::encode(&frames) } else { reencode::avif(&frames[0].0, 75, 4) }
}


#[derive(Clone, Copy)]
pub(crate) struct PictureBox {
    width: u32,
    height: u32,
    thumb_width: u32,
    thumb_height: u32,
    cover: bool,
}

pub(crate) const AVATAR_BOX: PictureBox = PictureBox { width: 256, height: 256, thumb_width: 128, thumb_height: 128, cover: true };
pub(crate) const BANNER_BOX: PictureBox = PictureBox { width: 960, height: 1260, thumb_width: 480, thumb_height: 630, cover: false };
const AVATAR_QUALITY: u8 = 90;

impl PictureBox {
    fn fit(self, img: RgbaImage) -> RgbaImage {
        pixels::fit(img, self.width, Some(self.height), self.cover, !self.cover)
    }

    fn thumb(self, img: RgbaImage) -> Result<Vec<u8>, String> {
        reencode::avif(&pixels::fit(img, self.thumb_width, Some(self.thumb_height), self.cover, !self.cover), AVATAR_QUALITY, 4)
    }
}

fn first_page(bytes: &[u8]) -> Result<RgbaImage, String> {
    let mut s = decode::still(bytes, format(bytes)?, false)?;
    decode::to_srgb(&mut s.img, s.icc.as_deref());
    Ok(s.img)
}

pub(crate) struct Cut {
    pub id: String,
    pub key: String,
    pub body: Vec<u8>,
    pub mime: String,
    pub width: u64,
    pub height: u64,
    pub thumb: Option<Vec<u8>>,
    pub colour: Option<String>,
    pub processing: Option<&'static str>,
}

pub(crate) fn cut_avatar(bytes: &[u8], mime: &str, bx: PictureBox, prefix: &str, max_bytes: i64) -> Result<Cut, String> {
    let id = crate::db::members::random_uuid();
    let mime = mime.to_lowercase();
    let animated = mime == "image/gif" || mime == "image/webp";
    let checked = crate::image_check::validate(bytes, animated)?;
    let within = bytes.len() as i64 <= max_bytes && checked.width <= bx.width.into() && checked.height <= bx.height.into();
    let colour = colour_of(bytes);
    if animated && within {
        let thumb = first_page(bytes).and_then(|img| bx.thumb(img)).ok();
        let ext = if mime == "image/gif" { "gif" } else { "webp" };
        return Ok(Cut { key: format!("{prefix}/{id}.{ext}"), id, body: bytes.to_vec(), mime, width: checked.width, height: checked.height, thumb, colour, processing: None });
    }
    let refused = if animated { "Could not process image." } else { "Could not process image. Please upload a valid image under the size limit." };
    let img = first_page(bytes).map(|img| bx.fit(img)).map_err(|_| refused.to_string())?;
    let (width, height) = img.dimensions();
    let thumb = if animated { None } else { first_page(bytes).and_then(|img| bx.thumb(img)).ok() };
    let body = reencode::avif(&img, AVATAR_QUALITY, 4).map_err(|_| refused.to_string())?;
    Ok(Cut { key: format!("{prefix}/{id}.avif"), id, body, mime: "image/avif".into(), width: width.into(), height: height.into(), thumb, colour, processing: animated.then_some(if mime == "image/gif" { "gif" } else { "webp" }) })
}

pub(crate) fn animate(bytes: &[u8], gif: bool, bx: PictureBox) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let fmt = decode::format(bytes)?;
    let mut frames = Vec::new();
    for f in decode::frames(bytes, fmt)?.into_iter().flatten() {
        let f = f?;
        frames.push((bx.fit(f.img), f.delay_ms));
    }
    if frames.is_empty() {
        frames.push((bx.fit(first_page(bytes)?), 0));
    }
    let thumb = bx.thumb(frames[0].0.clone()).ok();
    let body = if gif {
        let mut out = Vec::new();
        let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
        enc.set_repeat(image::codecs::gif::Repeat::Infinite).map_err(decode::err)?;
        let delay = |ms: u32| image::Delay::from_numer_denom_ms(ms, 1);
        enc.encode_frames(frames.into_iter().map(|(img, ms)| image::Frame::from_parts(img, 0, 0, delay(ms)))).map_err(decode::err)?;
        drop(enc);
        out
    } else {
        webp_anim::encode(&frames)?
    };
    Ok((body, thumb))
}

pub(crate) fn cut_emoji(bytes: &[u8], mime: &str) -> Result<(Vec<u8>, String, String), String> {
    let animated = matches!(mime, "image/gif" | "image/webp" | "image/avif");
    crate::image_check::validate(bytes, animated)?;
    let fit = |img: RgbaImage| {
        let (h, w) = pixels::fit_dims(img.height(), img.width(), 128, None, false, true);
        pixels::resize(img, w, h)
    };
    if !animated {
        return Ok((reencode::avif(&fit(first_page(bytes)?), 75, 4)?, "image/avif".into(), "avif".into()));
    }
    let mut frames = Vec::new();
    // frames() only reads GIF and WebP, so a guess that fails can be anything else.
    for f in decode::frames(bytes, image::guess_format(bytes).unwrap_or(image::ImageFormat::Png))?.into_iter().flatten() {
        let f = f?;
        frames.push((fit(f.img), f.delay_ms));
    }
    if frames.is_empty() {
        frames.push((fit(first_page(bytes)?), 0));
    }
    Ok((webp_anim::encode(&frames)?, "image/webp".into(), "webp".into()))
}

fn storage_error(raw: &str, what: &str) -> String {
    let lower = raw.to_lowercase();
    if ["invalidbucketname", "nosuchbucket", "bucket"].iter().any(|w| lower.contains(w)) {
        return "File storage is misconfigured on this server. Please contact the server administrator.".into();
    }
    if lower.contains("accessdenied") || lower.contains("forbidden") {
        return "File storage access denied. Please contact the server administrator.".into();
    }
    if raw.trim().is_empty() { format!("{what} upload failed due to a storage error.") } else { format!("{what} upload failed: {raw}") }
}

pub(crate) fn save_avatar(state: &State, db: &Connection, cut: Cut, bx: PictureBox, prefix: &str, name: Option<&str>, by: &str, what: &str, original: &[u8]) -> Result<String, String> {
    let dir = &state.cfg.data_dir;
    let thumb_key = cut.thumb.as_ref().map(|_| format!("{prefix}/thumb_{}.avif", cut.id)).filter(|k| {
        let put = crate::upload_post::put_bytes(dir, k, cut.thumb.as_deref().unwrap_or_default(), "image/avif");
        put.as_ref().inspect_err(|e| eprintln!("avatar_thumb_s3_error {k} {e}")).is_ok()
    });
    if let Err(e) = crate::upload_post::put_bytes(dir, &cut.key, &cut.body, &cut.mime) {
        eprintln!("avatar_upload_s3_error {} {e}", cut.key);
        return Err(storage_error(&e.to_string(), what));
    }
    db.execute(
        "INSERT INTO files (file_id, s3_key, mime, size, width, height, thumbnail_key, thumbnail_px, original_name, dominant_color, uploaded_by_server_user_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        rusqlite::params![cut.id, cut.key, cut.mime, cut.body.len() as i64, cut.width as i64, cut.height as i64, thumb_key, thumb_key.as_ref().map(|_| bx.thumb_width), name, cut.colour, by, crate::time::iso_now()],
    )
    .map_err(|e| e.to_string())?;
    if let Some(ext) = cut.processing
        && let Some(me) = state.this.get().and_then(std::sync::Weak::upgrade)
    {
        tokio::spawn(finish(me, original.to_vec(), ext == "gif", bx, cut.id.clone(), cut.key, prefix.to_string()));
    }
    Ok(cut.id)
}

async fn finish(state: Arc<State>, bytes: Vec<u8>, gif: bool, bx: PictureBox, id: String, old: String, prefix: String) {
    let Ok(Ok((body, thumb))) = tokio::task::spawn_blocking(move || animate(&bytes, gif, bx)).await else {
        eprintln!("Background avatar processing failed for {id}");
        return;
    };
    let dir = &state.cfg.data_dir;
    let (ext, mime) = if gif { ("gif", "image/gif") } else { ("webp", "image/webp") };
    let key = format!("{prefix}/{id}.{ext}");
    if let Err(e) = crate::upload_post::put_bytes(dir, &key, &body, mime) {
        eprintln!("Background avatar processing failed for {id} {e}");
        return;
    }
    let thumb_key = thumb.filter(|t| crate::upload_post::put_bytes(dir, &format!("{prefix}/thumb_{id}.avif"), t, "image/avif").is_ok()).map(|_| format!("{prefix}/thumb_{id}.avif"));
    let Some(db) = &state.db else { return };
    let updated = db.lock().unwrap().execute(
        "UPDATE files SET s3_key = ?, mime = ?, size = ?, thumbnail_key = ?, thumbnail_px = ? WHERE file_id = ?",
        rusqlite::params![key, mime, body.len() as i64, thumb_key, thumb_key.as_ref().map(|_| bx.thumb_width), id],
    );
    if let Err(e) = updated {
        eprintln!("Background avatar processing failed for {id} {e}");
        return;
    }
    drop(crate::storage::remove(dir, &old));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_a_256_square() {
        let mut png = Vec::new();
        image::RgbImage::new(300, 100).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let out = image::load_from_memory(&server_icon(&png, false).unwrap()).unwrap();
        assert_eq!((out.width(), out.height()), (256, 256));
        let mut gif = Vec::new();
        let frames = (0..3).map(|_| image::Frame::new(image::RgbaImage::new(40, 20)));
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frames(frames).unwrap();
        let webp = server_icon(&gif, true).unwrap();
        assert_eq!(image::guess_format(&webp).unwrap(), image::ImageFormat::WebP);
        assert!(server_icon(b"nope", false).is_err());
    }

    #[test]
    fn avatar_keeps_a_small_animation_and_cuts_the_rest() {
        let mut gif = Vec::new();
        let frames = (0..2).map(|i| image::Frame::new(image::RgbaImage::from_pixel(40, 20, image::Rgba([i * 200, 0, 0, 255]))));
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frames(frames).unwrap();
        let kept = cut_avatar(&gif, "image/gif", AVATAR_BOX, "avatars", 1 << 20).unwrap();
        assert_eq!((kept.body == gif, kept.width, kept.height, kept.processing), (true, 40, 20, None));
        // Twenty frames are taller than the box together, and each of them fits.
        let mut long = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut long).encode_frames((0..20).map(|i| image::Frame::new(image::RgbaImage::from_pixel(40, 20, image::Rgba([i * 10, 0, 0, 255]))))).unwrap();
        let kept = cut_avatar(&long, "image/gif", AVATAR_BOX, "avatars", 1 << 20).unwrap();
        assert_eq!((kept.body == long, kept.height, kept.processing), (true, 20, None));
        let big = cut_avatar(&gif, "image/gif", AVATAR_BOX, "avatars", 10).unwrap();
        assert_eq!((big.mime.as_str(), big.width, big.processing), ("image/avif", 256, Some("gif")));
        let (body, thumb) = animate(&gif, true, AVATAR_BOX).unwrap();
        assert_eq!((image::guess_format(&body).unwrap(), thumb.is_some()), (image::ImageFormat::Gif, true));
    }

    #[test]
    fn emoji_is_cut_to_128_high_by_its_claimed_type() {
        let mut png = Vec::new();
        image::RgbImage::new(1000, 200).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let (body, mime, ext) = cut_emoji(&png, "image/png").unwrap();
        let out = image::load_from_memory(&body).unwrap();
        assert_eq!((mime.as_str(), ext.as_str(), out.width(), out.height()), ("image/avif", "avif", 640, 128));
        let (body, mime, _) = cut_emoji(&png, "image/gif").unwrap();
        assert_eq!((mime.as_str(), image::guess_format(&body).unwrap()), ("image/webp", image::ImageFormat::WebP));
        let mut gif = Vec::new();
        let frames = (0..3).map(|i| image::Frame::new(image::RgbaImage::from_pixel(40, 20, image::Rgba([i * 80, 0, 0, 255]))));
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frames(frames).unwrap();
        let (body, _, _) = cut_emoji(&gif, "image/gif").unwrap();
        let d = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&body)).unwrap();
        assert_eq!((image::ImageDecoder::dimensions(&d), image::AnimationDecoder::into_frames(d).count()), ((40, 20), 3));
        assert_eq!(cut_emoji(b"nope", "image/png").unwrap_err(), crate::image_check::UNREADABLE);
    }
}
