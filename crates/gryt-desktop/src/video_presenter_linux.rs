use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{IntoElement, ObjectFit, RenderImage, WindowId, canvas, div, img, prelude::*};

use crate::h264::{Nv12, Result};

struct Shown {
    image: Arc<RenderImage>,
    painted_in: Vec<WindowId>,
}

static SHOWN: Mutex<Option<HashMap<u64, Shown>>> = Mutex::new(None);
static RETIRED: Mutex<Vec<(WindowId, Arc<RenderImage>)>> = Mutex::new(Vec::new());

pub fn second_view(_: u64) -> Option<u64> {
    None
}

pub fn popout_view(id: u64) -> u64 {
    id
}

pub fn video_tile(id: u64, radius: f32) -> impl IntoElement {
    let image = SHOWN.lock().unwrap().as_ref().and_then(|s| s.get(&id)).map(|s| s.image.clone());
    div()
        .size_full()
        .relative()
        .children(image.map(|i| img(i).object_fit(ObjectFit::Contain).size_full().rounded(gpui::px(radius))))
        .child(canvas(move |_, window, _| sweep(id, window), |_, _, _, _| {}).absolute().size_full())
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
        let bgra = gryt_core::video_pixels::nv12_to_bgra(w as usize, h as usize, &frame.data);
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
