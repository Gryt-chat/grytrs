use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::RenderImage;

enum Held {
    Asked,
    Got(Arc<image::RgbaImage>, u64),
    Failed,
}

const KEEP: usize = 48;

static HELD: Mutex<Option<HashMap<String, Held>>> = Mutex::new(None);
static DRAWN: Mutex<Option<HashMap<String, Arc<RenderImage>>>> = Mutex::new(None);
static RETIRED: Mutex<Vec<Arc<RenderImage>>> = Mutex::new(Vec::new());
static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn tick() -> u64 {
    TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn keep_recent(held: &mut HashMap<String, Held>) {
    let mut got: Vec<(u64, String)> = held.iter().filter_map(|(k, h)| if let Held::Got(_, at) = h { Some((*at, k.clone())) } else { None }).collect();
    if got.len() <= KEEP {
        return;
    }
    got.sort();
    for (_, key) in &got[..got.len() - KEEP] {
        held.remove(key);
    }
}

// Dropping a RenderImage's Arc leaves its texture on the GPU, so retired ones are dropped here with a window.
pub fn sweep(window: &mut gpui::Window, cx: &mut gpui::App) {
    for image in std::mem::take(&mut *RETIRED.lock().expect("banners drawn")) {
        cx.drop_image(image, Some(window));
    }
}

pub fn picture(file_id: &str, url: impl FnOnce() -> Option<(String, String)>) -> Option<Arc<image::RgbaImage>> {
    let mut held = HELD.lock().expect("banners");
    let held = held.get_or_insert_with(Default::default);
    match held.get_mut(file_id) {
        Some(Held::Got(p, at)) => {
            *at = tick();
            return Some(p.clone());
        }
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
        let held = held.get_or_insert_with(Default::default);
        held.insert(id, got.map_or(Held::Failed, |p| Held::Got(Arc::new(p), tick())));
        keep_recent(held);
        crate::wake();
    });
    None
}

fn fetch(url: &str, token: &str) -> Result<image::RgbaImage, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let r = rt.block_on(gryt_core::http::send("GET", url, 16 * 1024 * 1024, (!token.is_empty()).then_some(token), None)).map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        return Err(trf!("the server answered {status}", status = r.status));
    }
    crate::images::decode(&r.body).map(|p| p.into_rgba8()).ok_or_else(|| tr("not a picture this app reads").to_string())
}

pub fn held(key: &str) -> Option<Arc<image::RgbaImage>> {
    match HELD.lock().expect("banners").as_mut()?.get_mut(key)? {
        Held::Got(p, at) => {
            *at = tick();
            Some(p.clone())
        }
        _ => None,
    }
}

pub fn put(key: &str, picture: image::RgbaImage) {
    let mut held = HELD.lock().expect("banners");
    let held = held.get_or_insert_with(Default::default);
    held.insert(key.to_string(), Held::Got(Arc::new(picture), tick()));
    keep_recent(held);
}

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
        RETIRED.lock().expect("banners drawn").extend(cache.drain().map(|(_, image)| image));
    }
    cache.insert(key, done.clone());
    done
}

pub fn colours(picture: &image::RgbaImage) -> gryt_core::banner_colours::BannerColours {
    let height = ((picture.height() as f64 / picture.width().max(1) as f64) * 64.0).round().max(8.0) as u32;
    let small = image::imageops::resize(picture, 64, height, image::imageops::FilterType::Triangle);
    gryt_core::banner_colours::analyse_banner(small.as_raw(), 64, height as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_most_recently_used_banners_stay() {
        let picture = Arc::new(image::RgbaImage::new(1, 1));
        let mut held: HashMap<String, Held> = (0..KEEP as u64 + 3).map(|at| (format!("b{at}"), Held::Got(picture.clone(), at))).collect();
        held.insert("asked".into(), Held::Asked);
        keep_recent(&mut held);
        assert_eq!(held.len(), KEEP + 1);
        assert!(!held.contains_key("b0") && !held.contains_key("b2"));
        assert!(held.contains_key("b3") && held.contains_key("asked"));
    }
}
