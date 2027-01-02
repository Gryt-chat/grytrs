pub mod carry;
pub mod compositor;
pub mod console;
pub mod control;
pub mod devtools;
pub mod drive;
pub mod films;
pub mod gate;
#[cfg(target_os = "linux")]
pub mod host;
pub mod fonts;
pub mod groups;
pub mod hover;
mod looks;
pub mod hub;
pub mod launch;
pub mod nv12;
pub mod page;
pub mod page_attrs;
pub mod page_feed;
mod page_moves;
pub mod page_names;
mod page_send;
pub mod pages;
pub mod shelf;
pub mod sound;
pub mod translate;
pub mod vault;
pub mod wire;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Screen, Share, open};
#[cfg(all(test, target_os = "linux"))]
use linux::camera_synth;

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gpu {
    Auto,
    Off,
    Node(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Opening {
    pub exe: String,
    pub profile: PathBuf,
    pub url: String,
    pub size: (u32, u32),
    pub fps: u32,
    pub gpu: Gpu,
    pub mute: bool,
    pub extra: Vec<String>,
    // Without a GPU, keep to what a processor manages.
    pub capped: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub drawn: u64,
    pub skipped: u64,
    pub sent: u64,
    pub bytes: u64,
    pub encode_us: u64,
    pub drawn_to_sent_us: u64,
}
