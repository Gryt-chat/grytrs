mod browser;
mod fd;
#[macro_use]
#[allow(dead_code)]
#[path = "../../../gryt-desktop/src/h264_linux.rs"]
mod h264;
mod gpu;
mod server;
mod share;

use std::path::PathBuf;
use std::sync::Arc;

pub use browser::open;
pub use share::Share;

use gryt_core::video_wire::Header;

use crate::control::Control;

pub struct Screen {
    socket: String,
    page: String,
    size: (u32, u32),
    fps: u32,
    node: Option<PathBuf>,
    shared: Arc<server::Shared>,
    process: browser::Process,
}

impl Screen {
    // The browser itself, rather than one of its pages.
    pub fn browser_socket(&self) -> &str {
        &self.socket
    }

    pub fn page_socket(&self) -> &str {
        &self.page
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    // The page follows once the browser has drawn it at its new size.
    pub fn resize(&self, size: (u32, u32)) {
        *self.shared.resized.lock().unwrap() = Some(size);
        self.shared.wake.ring();
    }

    pub fn fps(&self) -> u32 {
        self.fps
    }

    pub fn gpu(&self) -> Option<&PathBuf> {
        self.node.as_ref()
    }

    pub fn ended(&self) -> bool {
        self.process.ended()
    }

    pub fn start(&self, track: u8, kbps: u32, control: Arc<Control>, clock: impl Fn() -> u32 + Send + 'static, out: impl FnMut(Header, Vec<u8>) + Send + 'static) -> Share {
        Share::start(share::Job { track, kbps, size: self.size, fps: self.fps, node: self.node.clone(), control, shared: self.shared.clone() }, clock, out)
    }
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../gryt-desktop/src/camera_synth.rs"]
pub(crate) mod camera_synth;
