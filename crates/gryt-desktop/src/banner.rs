//! Banner pictures: fetched once by file id, then cut to the card's size with the fade in the
//! pixels, since GPUI draws no masks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::RenderImage;

enum Held {
    Asked,
    Got(Arc<image::RgbaImage>),
    Failed,
}

static HELD: Mutex<Option<HashMap<String, Held>>> = Mutex::new(None);
static DRAWN: Mutex<Option<HashMap<String, Arc<RenderImage>>>> = Mutex::new(None);

/// The picture, once it has come. The first ask fetches it with `url` on its own thread.
pub fn picture(file_id: &str, url: impl FnOnce() -> Option<(String, String)>) -> Option<Arc<image::RgbaImage>> {
    let mut held = HELD.lock().expect("banners");
    let held = held.get_or_insert_with(Default::default);
    match held.get(file_id) {
        Some(Held::Got(p)) => return Some(p.clone()),
        Some(_) => return None,
        None => {}
    }
    let (url, token) = url()?;
    held.insert(file_id.to_string(), Held::Asked);
    let id = file_id.to_string();
    std::thread::spawn(move || {
        let got = fetch(&url, &token);
        if let Err(why) = &got {
            eprintln!("banner   {id}: {why}");
        }
        let mut held = HELD.lock().expect("banners");
        held.get_or_insert_with(Default::default).insert(id, got.map_or(Held::Failed, |p| Held::Got(Arc::new(p))));
        crate::wake();
    });
    None
}

fn fetch(url: &str, token: &str) -> Result<image::RgbaImage, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let r = rt.block_on(gryt_core::http::send("GET", url, 16 * 1024 * 1024, (!token.is_empty()).then_some(token), None)).map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        return Err(format!("the server answered {}", r.status));
    }
    image::load_from_memory(&r.body).map(|p| p.into_rgba8()).map_err(|e| e.to_string())
}

pub fn held(key: &str) -> Option<Arc<image::RgbaImage>> {
    match HELD.lock().expect("banners").as_ref()?.get(key)? {
        Held::Got(p) => Some(p.clone()),
        _ => None,
    }
}

/// A picture that hasn't gone up yet, held under `key` so the preview can draw it.
pub fn put(key: &str, picture: image::RgbaImage) {
    let mut held = HELD.lock().expect("banners");
    held.get_or_insert_with(Default::default).insert(key.to_string(), Held::Got(Arc::new(picture)));
}

/// `background-size: cover` at `w` by `h` device pixels, centred, with `fade`'s mask in the alpha.
pub fn drawn(file_id: &str, picture: &image::RgbaImage, w: u32, h: u32, fade: Option<&str>) -> Arc<RenderImage> {
    let key = format!("{file_id}|{w}x{h}|{fade:?}");
    let mut cache = DRAWN.lock().expect("banners drawn");
    let cache = cache.get_or_insert_with(Default::default);
    if let Some(done) = cache.get(&key) {
        return done.clone();
    }
    let (iw, ih) = (picture.width().max(1) as f64, picture.height().max(1) as f64);
    let s = (w as f64 / iw).max(h as f64 / ih);
    let (cw, ch) = ((w as f64 / s).round().clamp(1.0, iw) as u32, (h as f64 / s).round().clamp(1.0, ih) as u32);
    let view = image::imageops::crop_imm(picture, (iw as u32 - cw) / 2, (ih as u32 - ch) / 2, cw, ch).to_image();
    let mut out = image::imageops::resize(&view, w.max(1), h.max(1), image::imageops::FilterType::Triangle);
    for (y, row) in out.chunks_exact_mut(w.max(1) as usize * 4).enumerate() {
        let a = gryt_core::card_pattern::fade_alpha(fade, (y as f64 + 0.5) / h.max(1) as f64);
        for p in row.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = (p[3] as f64 * a).round() as u8;
        }
    }
    let done = Arc::new(RenderImage::new(vec![image::Frame::new(out)]));
    if cache.len() > 16 {
        cache.clear();
    }
    cache.insert(key, done.clone());
    done
}

/// `readBannerColours`: the picture drawn 64 wide and read.
pub fn colours(picture: &image::RgbaImage) -> gryt_core::banner_colours::BannerColours {
    let height = ((picture.height() as f64 / picture.width().max(1) as f64) * 64.0).round().max(8.0) as u32;
    let small = image::imageops::resize(picture, 64, height, image::imageops::FilterType::Triangle);
    gryt_core::banner_colours::analyse_banner(small.as_raw(), 64, height as usize)
}
