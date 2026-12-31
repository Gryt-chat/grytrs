use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{Bounds, Corners, IntoElement, ObjectFit, RenderImage, WindowId, canvas, div, img, point, prelude::*, px, size};

use crate::h264::{Nv12, Result};

struct Shown {
    image: Arc<RenderImage>,
    painted_in: Vec<WindowId>,
}

static SHOWN: Mutex<Option<HashMap<u64, Shown>>> = Mutex::new(None);
static RETIRED: Mutex<Vec<(WindowId, Arc<RenderImage>)>> = Mutex::new(Vec::new());
static MIRRORED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static FRAMING: Mutex<Option<HashMap<u64, (f64, f64)>>> = Mutex::new(None);

pub fn set_framing(id: u64, x: f64, y: f64) {
    FRAMING.lock().unwrap().get_or_insert_with(Default::default).insert(id, (x, y));
}

// The picture scaled to cover the tile, shifted so the framing point is as near the middle as it can be.
fn cover(tile: (f32, f32), picture: (f32, f32), (fx, fy): (f64, f64)) -> (f32, f32, f32, f32) {
    let k = (tile.0 / picture.0.max(1.0)).max(tile.1 / picture.1.max(1.0));
    let (w, h) = (picture.0 * k, picture.1 * k);
    let x = gryt_core::face_framing::crop_start(fx, f64::from(tile.0 / w)) as f32 * w;
    let y = gryt_core::face_framing::crop_start(fy, f64::from(tile.1 / h)) as f32 * h;
    (-x, -y, w, h)
}

pub fn set_mirrored(id: u64, on: bool) {
    let mut m = MIRRORED.lock().unwrap();
    m.retain(|i| *i != id);
    if on {
        m.push(id);
    }
}

pub fn second_view(_: u64) -> Option<u64> {
    None
}

pub fn popout_view(id: u64) -> u64 {
    id
}

pub fn preview_view(id: u64) -> u64 {
    id
}

pub fn video_tile(id: u64, radius: f32) -> impl IntoElement {
    video_tile_in(id, radius, radius)
}

pub fn video_tile_in(id: u64, top: f32, radius: f32) -> impl IntoElement {
    let image = SHOWN.lock().unwrap().as_ref().and_then(|s| s.get(&id)).map(|s| s.image.clone());
    let camera = id & 0xff == 0;
    let framing = FRAMING.lock().unwrap().as_ref().and_then(|m| m.get(&id).copied()).unwrap_or((0.5, 0.5));
    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .rounded_t(gpui::px(top))
        .rounded_b(gpui::px(radius))
        .children(image.clone().filter(|_| !camera).map(|i| img(i).object_fit(ObjectFit::Contain).size_full().rounded_t(gpui::px(top)).rounded_b(gpui::px(radius))))
        .children(image.filter(|_| camera).map(|i| {
            canvas(|_, _, _| {}, move |b, _, window, _| {
                let p = i.size(0);
                let (x, y, w, h) = cover((f32::from(b.size.width), f32::from(b.size.height)), (p.width.0 as f32, p.height.0 as f32), framing);
                let at = Bounds::new(point(b.origin.x + px(x), b.origin.y + px(y)), size(px(w), px(h)));
                let _ = window.paint_image(b, at, Corners::all(px(radius)), i.clone(), 0, false);
            })
            .absolute()
            .size_full()
        }))
        .child(canvas(move |_, window, _| sweep(id, window), |_, _, _, _| {}).absolute().size_full())
}

// Part of a stream: the picture lies where `picture` is, and only `hole` of it is seen.
pub fn video_part(id: u64, hole: Bounds<gpui::Pixels>, _tile: Bounds<gpui::Pixels>, picture: Bounds<gpui::Pixels>, window: &mut gpui::Window) {
    if let Some(image) = SHOWN.lock().unwrap().as_ref().and_then(|s| s.get(&id)).map(|s| s.image.clone()) {
        let _ = window.paint_image(hole, picture, Corners::default(), image, 0, false);
    }
}

fn sweep(id: u64, window: &mut gpui::Window) {
    let here = window.window_handle().window_id();
    let mine: Vec<_> = {
        let mut retired = RETIRED.lock().unwrap();
        let (mine, rest) = std::mem::take(&mut *retired).into_iter().partition(|(w, _)| *w == here);
        *retired = rest;
        mine
    };
    for (_, image) in mine {
        let _ = window.drop_image(image);
    }
    if let Some(s) = SHOWN.lock().unwrap().as_mut().and_then(|s| s.get_mut(&id)).filter(|s| !s.painted_in.contains(&here)) {
        s.painted_in.push(here);
    }
}

fn show(id: u64, image: Option<Arc<RenderImage>>) {
    let mut shown = SHOWN.lock().unwrap();
    let shown = shown.get_or_insert_with(Default::default);
    let old = match image {
        Some(image) => shown.insert(id, Shown { image, painted_in: Vec::new() }),
        None => shown.remove(&id),
    };
    if let Some(old) = old {
        RETIRED.lock().unwrap().extend(old.painted_in.into_iter().map(|w| (w, old.image.clone())));
    }
    crate::wake();
}

pub struct Presenter {
    id: u64,
}

impl Presenter {
    pub fn new(id: u64) -> Result<Presenter> {
        Ok(Presenter { id })
    }

    pub fn present(&mut self, frame: &Nv12) -> Result<()> {
        let (w, h) = (frame.width, frame.height);
        let mut bgra = gryt_core::video_pixels::nv12_to_bgra(w as usize, h as usize, &frame.data);
        if MIRRORED.lock().unwrap().contains(&self.id) {
            for row in bgra.chunks_exact_mut(w as usize * 4) {
                row.reverse();
                row.chunks_exact_mut(4).for_each(<[u8]>::reverse);
            }
        }
        let picture = image::RgbaImage::from_raw(w, h, bgra).ok_or("picture size doesn't match its bytes")?;
        show(self.id, Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)]))));
        Ok(())
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        show(self.id, None);
    }
}

#[cfg(test)]
mod tests {
    use super::cover;

    #[test]
    fn a_camera_covers_its_tile_where_framing_points() {
        let (x, y, w, h) = cover((100.0, 100.0), (1920.0, 1080.0), (0.5, 0.5));
        assert!((w - 177.78).abs() < 0.01 && h == 100.0 && y == 0.0 && (x + (w - 100.0) / 2.0).abs() < 0.01);
        assert_eq!(cover((100.0, 100.0), (1920.0, 1080.0), (0.0, 0.5)).0, 0.0);
        let (x, _, w, _) = cover((100.0, 100.0), (1920.0, 1080.0), (1.0, 0.5));
        assert!((x + w - 100.0).abs() < 0.01);
        let (_, y, _, h) = cover((300.0, 100.0), (1080.0, 1920.0), (0.5, 1.0));
        assert!((y + h - 100.0).abs() < 0.01);
    }
}
