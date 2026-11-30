//! What can be shared on macOS: every display, and each titled window on screen. ScreenCaptureKit
//! lists them, and a one-frame capture takes each one's picture. The same names as Windows' module.

use std::time::{Duration, Instant};

use gpui_macos::{CaptureSettings, CaptureTarget};
use objc2_core_video::{CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};

/// A window's size is in points, a display's in pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Monitor { id: u32, width: u32, height: u32 },
    Window { id: u32, title: String, width: u32, height: u32 },
}

impl Source {
    pub fn label(&self, index: usize) -> String {
        match self {
            Source::Monitor { .. } => format!("Screen {}", index + 1),
            Source::Window { title, .. } => title.clone(),
        }
    }

    /// The same window or display, whatever its title or size is now.
    pub fn same(&self, other: &Source) -> bool {
        match (self, other) {
            (Source::Monitor { id: a, .. }, Source::Monitor { id: b, .. }) | (Source::Window { id: a, .. }, Source::Window { id: b, .. }) => a == b,
            _ => false,
        }
    }

    pub(crate) fn target(&self) -> CaptureTarget {
        match self {
            Source::Monitor { id, .. } => CaptureTarget::Display(*id),
            Source::Window { id, .. } => CaptureTarget::Window(*id),
        }
    }

    /// The most pixels worth asking for: a window's points twice over, for a Retina screen.
    pub(crate) fn pixels(&self) -> (u32, u32) {
        match self {
            Source::Monitor { width, height, .. } => (*width, *height),
            Source::Window { width, height, .. } => (width * 2, height * 2),
        }
    }

    /// The tallest a share of this goes, and the most frames a display here refreshes.
    pub(crate) fn limits(&self) -> (u32, u32) {
        (self.pixels().1, display_hz())
    }
}

/// The fastest screen's rate, since a window can sit on any of them.
fn display_hz() -> u32 {
    use objc2::{class, msg_send, runtime::AnyObject};
    // SAFETY: plain NSScreen reads; `screens` is an NSArray, and the objects in it live as long as it does.
    let fastest = unsafe {
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let n: usize = if screens.is_null() { 0 } else { msg_send![screens, count] };
        (0..n)
            .map(|i| {
                let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
                msg_send![screen, maximumFramesPerSecond]
            })
            .max()
    };
    fastest.filter(|f: &isize| *f > 0).map_or(60, |f| f as u32)
}

/// Waits for a ScreenCaptureKit answer, which comes on its own queue. `poll` is a oneshot's
/// `try_recv().ok()`: None once dropped, Some(None) while pending.
pub(crate) fn wait<T>(mut poll: impl FnMut() -> Option<Option<T>>, timeout: Duration) -> Option<T> {
    let until = Instant::now() + timeout;
    while Instant::now() < until {
        match poll()? {
            Some(v) => return Some(v),
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    None
}

/// Displays first, then windows front to back. Empty without the Screen Recording permission.
pub fn list() -> Vec<Source> {
    let mut rx = gpui_macos::shareable();
    let items = match wait(|| rx.try_recv().ok(), Duration::from_secs(3)) {
        Some(Ok(items)) => items,
        Some(Err(e)) => {
            eprintln!("share    {e}");
            return Vec::new();
        }
        None => return Vec::new(),
    };
    items
        .into_iter()
        .map(|s| match s.target {
            CaptureTarget::Display(id) => Source::Monitor { id, width: s.width, height: s.height },
            CaptureTarget::Window(id) => Source::Window { id, title: s.title, width: s.width, height: s.height },
        })
        .collect()
}

/// The picker's pictures.
pub struct Thumbnailer;

impl Thumbnailer {
    pub fn new() -> Option<Thumbnailer> {
        Some(Thumbnailer)
    }

    /// One frame of `source`, scaled to fit `max` wide, as BGRA.
    pub fn of(&self, source: &Source, max: u32) -> Option<(u32, u32, Vec<u8>)> {
        let (sw, sh) = source.pixels();
        let width = max.min(sw).max(2) & !1;
        let height = ((width as u64 * sh as u64 / sw.max(1) as u64) as u32).max(2) & !1;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let settings = CaptureSettings { width, height, fps: 30, pixel_format: u32::from_be_bytes(*b"BGRA"), shows_cursor: false };
        let mut ready = gpui_macos::capture(source.target(), settings, Box::new(move |frame| _ = tx.try_send(read_bgra(&frame.0))));
        let _stream = wait(|| ready.try_recv().ok(), Duration::from_secs(2))?.ok()?;
        rx.recv_timeout(Duration::from_millis(600)).ok().flatten()
    }
}

fn read_bgra(image: &objc2_core_video::CVImageBuffer) -> Option<(u32, u32, Vec<u8>)> {
    // SAFETY: a CVImageBuffer from ScreenCaptureKit is a CVPixelBuffer; it is locked while read.
    unsafe {
        let pixels = &*(image as *const _ as *const CVPixelBuffer);
        if CVPixelBufferLockBaseAddress(pixels, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
        let (w, h, stride) = (CVPixelBufferGetWidth(pixels), CVPixelBufferGetHeight(pixels), CVPixelBufferGetBytesPerRow(pixels));
        let base = CVPixelBufferGetBaseAddress(pixels) as *const u8;
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            out.extend_from_slice(std::slice::from_raw_parts(base.add(y * stride), w * 4));
        }
        CVPixelBufferUnlockBaseAddress(pixels, CVPixelBufferLockFlags::ReadOnly);
        Some((w as u32, h as u32, out))
    }
}
