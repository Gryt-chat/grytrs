#[cfg(target_os = "macos")]
use std::ffi::c_void;
#[cfg(target_os = "macos")]
use std::ptr::NonNull;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(target_os = "macos")]
use objc2_core_foundation::CFRetained;
#[cfg(target_os = "macos")]
use objc2_core_video::{CVImageBuffer, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};

pub const NAME: &str = "Synthetic camera";
pub const ID: &str = "synthetic";
const DEFAULT_SIZE: (u32, u32) = (1280, 720);

#[cfg(target_os = "macos")]
static GENERATION: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "macos")]
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    fn CVPixelBufferCreate(alloc: *const c_void, w: usize, h: usize, format: u32, attrs: *const c_void, out: *mut *mut c_void) -> i32;
}

pub fn enabled() -> bool {
    std::env::var_os("GRYT_RS_SYNTH_CAMERA").is_some()
}

pub fn ceiling() -> (f64, f64, f64) {
    (f64::from(DEFAULT_SIZE.0), f64::from(DEFAULT_SIZE.1), 30.0)
}

pub fn size(quality: &str) -> (u32, u32) {
    gryt_core::stream_quality::quality_box(quality).map_or(DEFAULT_SIZE, |(w, h)| (w.min(DEFAULT_SIZE.0), h.min(DEFAULT_SIZE.1)))
}

pub fn draw(w: usize, h: usize, n: u32, flipped: bool, luma: &mut [u8], luma_stride: usize, chroma: &mut [u8], chroma_stride: usize) {
    let bar = (n as usize * 8) % w;
    for y in 0..h {
        let row = &mut luma[y * luma_stride..y * luma_stride + w];
        for (x, px) in row.iter_mut().enumerate() {
            let sx = if flipped { w - 1 - x } else { x };
            let corner = sx < w / 8 && y < h / 6;
            let swept = sx.abs_diff(bar) < w / 40;
            *px = if corner || swept { 235 } else { (32 + sx * 120 / w + y * 60 / h) as u8 };
        }
    }
    for y in 0..h / 2 {
        let row = &mut chroma[y * chroma_stride..y * chroma_stride + w];
        for x in 0..w / 2 {
            let sx = if flipped { w / 2 - 1 - x } else { x };
            row[x * 2] = (64 + y * 128 / (h / 2)) as u8;
            row[x * 2 + 1] = (64 + sx * 128 / (w / 2)) as u8;
        }
    }
}

#[cfg(target_os = "macos")]
pub fn stop() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

#[cfg(target_os = "macos")]
pub fn spawn(quality: &str, fps: u32, flipped: bool, deliver: impl Fn(CFRetained<CVImageBuffer>) -> bool + Send + 'static) {
    let (w, h) = size(quality);
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::Builder::new()
        .name("camera-synth".into())
        .spawn(move || {
            let every = std::time::Duration::from_secs_f64(1.0 / f64::from(fps.clamp(1, 60)));
            let mut n = 0u32;
            while GENERATION.load(Ordering::Relaxed) == generation {
                if let Some(image) = frame(w as usize, h as usize, n, flipped) {
                    if !deliver(image) {
                        return;
                    }
                }
                n = n.wrapping_add(1);
                std::thread::sleep(every);
            }
        })
        .ok();
}

#[cfg(target_os = "macos")]
fn frame(w: usize, h: usize, n: u32, flipped: bool) -> Option<CFRetained<CVImageBuffer>> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: a fresh pixel buffer, owned by the CFRetained below; planes are written inside the lock with their own strides.
    unsafe {
        if CVPixelBufferCreate(std::ptr::null(), w, h, u32::from_be_bytes(*b"420v"), std::ptr::null(), &mut raw) != 0 {
            return None;
        }
        let buffer: CFRetained<CVPixelBuffer> = CFRetained::from_raw(NonNull::new(raw.cast())?);
        if CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags(0)) != 0 {
            return None;
        }
        let (luma_stride, chroma_stride) = (CVPixelBufferGetBytesPerRowOfPlane(&buffer, 0), CVPixelBufferGetBytesPerRowOfPlane(&buffer, 1));
        let luma = std::slice::from_raw_parts_mut(CVPixelBufferGetBaseAddressOfPlane(&buffer, 0).cast::<u8>(), luma_stride * h);
        let chroma = std::slice::from_raw_parts_mut(CVPixelBufferGetBaseAddressOfPlane(&buffer, 1).cast::<u8>(), chroma_stride * (h / 2));
        draw(w, h, n, flipped, luma, luma_stride, chroma, chroma_stride);
        CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        Some(CFRetained::from_raw(NonNull::new(CFRetained::into_raw(buffer).as_ptr().cast())?))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bar_moves_and_the_corner_stays() {
        let (w, h) = (64, 36);
        let frame = |n| {
            let (mut luma, mut chroma) = (vec![0u8; w * h], vec![0u8; w * h / 2]);
            super::draw(w, h, n, false, &mut luma, w, &mut chroma, w);
            luma
        };
        let (a, b) = (frame(0), frame(3));
        assert_ne!(a, b);
        assert_eq!(a[0], 235);
        assert_eq!(b[0], 235);
        assert_eq!(super::size("1080p"), (1280, 720));
        assert_eq!(super::size("360p"), (640, 360));
    }
}
