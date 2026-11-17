//! Puts decoded frames on screen on macOS: each stream's CVPixelBuffers, drawn by `gpui::surface`
//! one per window frame. A call already redraws at the display's rate.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use gpui::{IntoElement, div, prelude::*};

use crate::h264::{Picture, Result};

/// Frames waiting behind the one shown. Two that decode inside one refresh would otherwise
/// replace each other; past one, the oldest goes, so this adds at most one refresh of delay.
const MAX_QUEUED: usize = 1;

struct Stream {
    shown: Picture,
    queued: VecDeque<Picture>,
}
// SAFETY: CVPixelBuffer is a CoreFoundation object, safe to retain and release from any thread.
unsafe impl Send for Stream {}

static STREAMS: Mutex<Option<HashMap<u64, Stream>>> = Mutex::new(None);

pub fn video_tile(id: u64) -> impl IntoElement {
    let picture = STREAMS.lock().unwrap().as_mut().and_then(|m| m.get_mut(&id)).map(|s| {
        if let Some(next) = s.queued.pop_front() {
            s.shown = next;
        }
        s.shown.clone()
    });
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
        let mut streams = STREAMS.lock().unwrap();
        let streams = streams.get_or_insert_with(Default::default);
        match streams.get_mut(&self.id) {
            Some(s) => {
                s.queued.push_back(picture.clone());
                if s.queued.len() > MAX_QUEUED {
                    s.queued.pop_front();
                }
            }
            None => {
                streams.insert(self.id, Stream { shown: picture.clone(), queued: VecDeque::new() });
            }
        }
        Ok(())
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        if let Some(m) = STREAMS.lock().unwrap().as_mut() {
            m.remove(&self.id);
        }
    }
}
