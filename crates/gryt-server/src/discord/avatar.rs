//! `GET /api/discord/avatar/:user/:file/:sig.png` from `avatarLink.ts`: a member's picture as a
//! 128x128 PNG, for the webhook pictures Discord fetches itself.
//! shortcut: the PNG bytes come from the `image` crate, so only size, type and headers match sharp.

use std::io::Cursor;
use std::sync::Arc;

use bytes::Bytes;
use hyper::{Response, StatusCode};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, imageops::FilterType};

use crate::http::{Res, State, full, json};
use serde_json::json;

const MAX_INPUT_PIXELS: u64 = 100_000_000;

fn not_found() -> Res {
    let mut r = Response::new(full(Bytes::new()));
    *r.status_mut() = StatusCode::NOT_FOUND;
    r
}

fn png(raw: &[u8]) -> Result<Vec<u8>, image::ImageError> {
    let decoder = ImageReader::new(Cursor::new(raw)).with_guessed_format()?.into_decoder()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_INPUT_PIXELS {
        return Err(image::ImageError::Limits(image::error::LimitError::from_kind(image::error::LimitErrorKind::DimensionError)));
    }
    let small = DynamicImage::from_decoder(decoder)?.resize_to_fill(128, 128, FilterType::Lanczos3);
    let mut out = Cursor::new(Vec::new());
    small.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// `rest` is what follows the mount: `/:user/:file/:sig.png`.
pub(crate) async fn route(state: &Arc<State>, rest: &str, head: bool) -> Res {
    let parts: Vec<&str> = rest.trim_start_matches('/').split('/').collect();
    let [user, file, sig] = parts[..] else { return not_found() };
    let (user, file, sig) = (crate::http::percent_decode(user), crate::http::percent_decode(file), crate::http::percent_decode(sig));
    let Some(sig) = sig.strip_suffix(".png").filter(|s| !s.is_empty()) else { return not_found() };
    let Some(db) = &state.db else { return not_found() };
    let key = {
        let db = db.lock().unwrap();
        let Some(token) = super::db::get(&db).ok().flatten().map(|b| b.bot_token) else { return not_found() };
        let want = super::outbound::sign(&token, &user, &file);
        let same = want.len() == sig.len() && want.bytes().zip(sig.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
        if !same || super::db::excluded(&db, "gryt", &user) {
            return not_found();
        }
        // Never a file the image worker hasn't passed yet.
        let row = db.query_row("SELECT s3_key, thumbnail_key FROM files WHERE file_id = ?", [&file], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)));
        match row {
            Ok((s3, thumb)) if !s3.starts_with("quarantine/") => thumb.filter(|t| !t.is_empty()).unwrap_or(s3),
            _ => return not_found(),
        }
    };
    let path = crate::storage::path(&state.cfg.data_dir, &key);
    let Ok(raw) = tokio::fs::read(&path).await else { return crate::uploads::missing(&key) };
    let png = match tokio::task::spawn_blocking(move || png(&raw)).await {
        Ok(Ok(p)) => p,
        Ok(Err(image::ImageError::Unsupported(_))) => return json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_file", "message": "Input buffer contains unsupported image format" })),
        Ok(Err(e)) => return json(StatusCode::BAD_REQUEST, &json!({ "error": "invalid_file", "message": e.to_string() })),
        Err(e) => return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "error": "internal_error", "message": e.to_string() })),
    };
    let len = png.len();
    let mut r = Response::new(full(if head { Bytes::new() } else { Bytes::from(png) }));
    let h = r.headers_mut();
    h.insert("content-type", "image/png".parse().expect("static"));
    h.insert("cache-control", "public, max-age=86400".parse().expect("static"));
    h.insert("x-content-type-options", "nosniff".parse().expect("static"));
    h.insert("content-length", len.to_string().parse().expect("digits"));
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn any_picture_becomes_128px_png() {
        let mut src = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(300, 200).write_to(&mut src, image::ImageFormat::Jpeg).unwrap();
        let out = super::png(src.get_ref()).unwrap();
        let img = image::load_from_memory_with_format(&out, image::ImageFormat::Png).unwrap();
        assert_eq!((img.width(), img.height()), (128, 128));
        assert!(super::png(b"not an image").is_err());
    }
}
