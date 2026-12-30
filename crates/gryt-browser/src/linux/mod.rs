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
pub(crate) mod camera_synth {
    pub fn draw(w: usize, h: usize, n: u64, _: bool, luma: &mut [u8], ls: usize, chroma: &mut [u8], cs: usize) {
        for y in 0..h {
            for x in 0..w {
                luma[y * ls + x] = (16 + (x + y + n as usize * 2) % 200) as u8;
            }
        }
        for y in 0..h / 2 {
            chroma[y * cs..][..w].fill(128);
        }
    }
}
