//! Puts decoded frames on screen on macOS: each stream's newest CVPixelBuffer, drawn by
//! `gpui::surface` on the window's next frame. A call already redraws at the display's rate.

use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{IntoElement, div, prelude::*};

use crate::h264::{Picture, Result};

struct Latest(Picture);
// SAFETY: CVPixelBuffer is a CoreFoundation object, safe to retain and release from any thread.
unsafe impl Send for Latest {}

static LATEST: Mutex<Option<HashMap<u64, Latest>>> = Mutex::new(None);

pub fn video_tile(id: u64) -> impl IntoElement {
    let picture = LATEST.lock().unwrap().as_ref().and_then(|m| m.get(&id)).map(|l| l.0.clone());
    div().size_full().children(picture.map(|p| gpui::surface(p).size_full()))
}

pub struct Presenter {
    id: u64,
}

impl Presenter {
    pub fn new(id: u64) -> Result<Presenter> {
        Ok(Presenter { id })
    }

    pub fn present(&mut self, picture: &Picture) -> Result<()> {
        LATEST.lock().unwrap().get_or_insert_with(Default::default).insert(self.id, Latest(picture.clone()));
        Ok(())
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        if let Some(m) = LATEST.lock().unwrap().as_mut() {
            m.remove(&self.id);
        }
    }
}
