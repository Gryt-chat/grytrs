use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVImageBuffer, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};

pub const NAME: &str = "Synthetic camera";
pub const ID: &str = "synthetic";
const DEFAULT_SIZE: (u32, u32) = (1280, 720);

static GENERATION: AtomicU64 = AtomicU64::new(0);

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

pub fn stop() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub fn spawn(quality: &str, fps: u32, flipped: bool, deliver: impl Fn(CFRetained<CVImageBuffer>) -> bool + Send + 'static) {
    let (w, h) = gryt_core::stream_quality::quality_box(quality).map_or(DEFAULT_SIZE, |(w, h)| (w.min(DEFAULT_SIZE.0), h.min(DEFAULT_SIZE.1)));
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
        let bar = (n as usize * 8) % w;
        let (luma, luma_stride) = (CVPixelBufferGetBaseAddressOfPlane(&buffer, 0).cast::<u8>(), CVPixelBufferGetBytesPerRowOfPlane(&buffer, 0));
        for y in 0..h {
            let row = std::slice::from_raw_parts_mut(luma.add(y * luma_stride), w);
            for (x, px) in row.iter_mut().enumerate() {
                let sx = if flipped { w - 1 - x } else { x };
                let corner = sx < w / 8 && y < h / 6;
                let swept = sx.abs_diff(bar) < w / 40;
                *px = if corner || swept { 235 } else { (32 + sx * 120 / w + y * 60 / h) as u8 };
            }
        }
        let (chroma, chroma_stride) = (CVPixelBufferGetBaseAddressOfPlane(&buffer, 1).cast::<u8>(), CVPixelBufferGetBytesPerRowOfPlane(&buffer, 1));
        for y in 0..h / 2 {
            let row = std::slice::from_raw_parts_mut(chroma.add(y * chroma_stride), w);
            for x in 0..w / 2 {
                let sx = if flipped { w / 2 - 1 - x } else { x };
                row[x * 2] = (64 + y * 128 / (h / 2)) as u8;
                row[x * 2 + 1] = (64 + sx * 128 / (w / 2)) as u8;
            }
        }
        CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags(0));
        Some(CFRetained::from_raw(NonNull::new(CFRetained::into_raw(buffer).as_ptr().cast())?))
    }
}
