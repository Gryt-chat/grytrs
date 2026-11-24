//! Puts decoded frames on screen on macOS without waiting for GPUI: each stream has an
//! AVSampleBufferDisplayLayer under the window, shown through the hole its `video_tile` cuts,
//! and the decode thread hands it each frame. The system compositor shows it on its next refresh.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{IntoElement, div, prelude::*};
use objc2::encode::{Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use crate::h264::{Picture, Result};

#[repr(C)]
#[derive(Clone, Copy)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

const INVALID: CMTime = CMTime { value: 0, timescale: 0, flags: 0, epoch: 0 };

#[repr(C)]
struct CMSampleTimingInfo {
    duration: CMTime,
    presentation: CMTime,
    decode: CMTime,
}

type CFRef = *const c_void;

/// Core Media and Core Graphics types, by the names their methods expect, so objc2's checks pass.
macro_rules! opaque {
    ($name:ident, $objc:literal) => {
        #[repr(C)]
        struct $name([u8; 0]);
        // SAFETY: the pointee is the C struct of that name, only ever passed by pointer.
        unsafe impl RefEncode for $name {
            const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct($objc, &[]));
        }
    };
}
opaque!(CGColor, "CGColor");
opaque!(CMTimebase, "OpaqueCMTimebase");
opaque!(CMSampleBuffer, "opaqueCMSampleBuffer");

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVLayerVideoGravityResizeAspect: *const AnyObject;
    static AVLayerVideoGravityResizeAspectFill: *const AnyObject;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMClockGetHostTimeClock() -> CFRef;
    fn CMClockGetTime(clock: CFRef) -> CMTime;
    fn CMTimebaseCreateWithSourceClock(alloc: CFRef, clock: CFRef, out: *mut CFRef) -> i32;
    fn CMTimebaseSetTime(timebase: CFRef, time: CMTime) -> i32;
    fn CMTimebaseSetRate(timebase: CFRef, rate: f64) -> i32;
    fn CMVideoFormatDescriptionCreateForImageBuffer(alloc: CFRef, image: CFRef, out: *mut CFRef) -> i32;
    fn CMSampleBufferCreateReadyWithImageBuffer(alloc: CFRef, image: CFRef, format: CFRef, timing: *const CMSampleTimingInfo, out: *mut CFRef) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorCreateSRGB(r: f64, g: f64, b: f64, a: f64) -> CFRef;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFRef);
}

/// The display's refresh period in nanoseconds, read on the main thread when a tile first draws.
static PERIOD_NS: AtomicU64 = AtomicU64::new(1_000_000_000 / 60);

struct Stream {
    layer: Retained<AnyObject>,
    /// When the last frame was set to show, in host-clock nanoseconds.
    last: i64,
}
// SAFETY: AVSampleBufferDisplayLayer takes frames from any thread. Only video_tile, on the main
// thread, makes one, and only the window moves it.
unsafe impl Send for Stream {}

static STREAMS: Mutex<Option<HashMap<u64, Stream>>> = Mutex::new(None);

/// Where a stream's picture goes: a hole in GPUI's frame with this stream's layer under it.
pub fn video_tile(id: u64, radius: f32) -> impl IntoElement {
    let mut streams = STREAMS.lock().unwrap();
    let streams = streams.get_or_insert_with(Default::default);
    if !streams.contains_key(&id) {
        if let Some(layer) = new_layer() {
            // Track 0 is a camera, which fills its tile as `object-cover` does; a share fits.
            if id & 0xff == 0 {
                // SAFETY: AVSampleBufferDisplayLayer's documented gravity setter, on a layer made here.
                let _: () = unsafe { msg_send![&*layer, setVideoGravity: AVLayerVideoGravityResizeAspectFill] };
            }
            gpui_macos::register_underlay(id, layer.clone());
            streams.insert(id, Stream { layer, last: 0 });
        }
    }
    div().size_full().child(gpui::surface(gpui::SurfaceSource::Underlay(id)).size_full().rounded(gpui::px(radius)))
}

/// `scaleX(-1)` on a stream's picture, for a camera seen as in a mirror.
pub fn set_mirrored(id: u64, on: bool) {
    let streams = STREAMS.lock().unwrap();
    let Some(stream) = streams.as_ref().and_then(|s| s.get(&id)) else { return };
    // SAFETY: NSNumber and CALayer's key-value setter, on the layer this module made.
    unsafe {
        let scale: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble: if on { -1.0f64 } else { 1.0f64 }];
        let path = objc2_foundation::NSString::from_str("transform.scale.x");
        let _: () = msg_send![&*stream.layer, setValue: &*scale, forKeyPath: &*path];
    }
}

fn new_layer() -> Option<Retained<AnyObject>> {
    // SAFETY: AVFoundation, Core Media and Core Graphics calls on objects made here, on the main thread.
    unsafe {
        let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
        if !screen.is_null() {
            let fps: isize = msg_send![screen, maximumFramesPerSecond];
            if fps > 0 {
                PERIOD_NS.store(1_000_000_000 / fps as u64, Ordering::Relaxed);
            }
        }
        let layer: Retained<AnyObject> = msg_send![class!(AVSampleBufferDisplayLayer), new];
        let _: () = msg_send![&*layer, setVideoGravity: AVLayerVideoGravityResizeAspect];
        let black = CGColorCreateSRGB(0.0, 0.0, 0.0, 1.0);
        let _: () = msg_send![&*layer, setBackgroundColor: black as *const CGColor];
        CFRelease(black);
        let clock = CMClockGetHostTimeClock();
        let mut timebase = std::ptr::null();
        if CMTimebaseCreateWithSourceClock(std::ptr::null(), clock, &mut timebase) != 0 {
            return None;
        }
        CMTimebaseSetTime(timebase, CMClockGetTime(clock));
        CMTimebaseSetRate(timebase, 1.0);
        let _: () = msg_send![&*layer, setControlTimebase: timebase as *const CMTimebase];
        CFRelease(timebase);
        Some(layer)
    }
}

pub struct Presenter {
    id: u64,
    ahead_us: i64,
}

impl Presenter {
    pub fn new(id: u64) -> Result<Presenter> {
        Ok(Presenter { id, ahead_us: 0 })
    }

    /// How long after it was handed over the last frame was set to show.
    pub fn ahead_us(&self) -> i64 {
        self.ahead_us
    }

    /// Shows `picture` on the next refresh, or the one after if the last frame already has the next.
    /// Never more than a refresh ahead, so a burst can't build up delay.
    pub fn present(&mut self, picture: &Picture) -> Result<()> {
        let mut streams = STREAMS.lock().unwrap();
        let Some(stream) = streams.as_mut().and_then(|m| m.get_mut(&self.id)) else { return Ok(()) };
        let period = PERIOD_NS.load(Ordering::Relaxed) as i64;
        // SAFETY: Core Media calls on a live pixel buffer; the sample buffer and format are released here.
        unsafe {
            let now = CMClockGetTime(CMClockGetHostTimeClock());
            let now_ns = (now.value as i128 * 1_000_000_000 / now.timescale.max(1) as i128) as i64;
            // A bunched frame waits a refresh; each frame after takes a quarter back, so the wait doesn't stick.
            let at = now_ns.max((stream.last + period - period / 4).min(now_ns + period));
            stream.last = at;
            self.ahead_us = (at - now_ns) / 1000;
            let image = objc2_core_foundation::CFRetained::as_ptr(picture).as_ptr() as CFRef;
            let mut format = std::ptr::null();
            if CMVideoFormatDescriptionCreateForImageBuffer(std::ptr::null(), image, &mut format) != 0 {
                return Err("format for a decoded frame".into());
            }
            let timing = CMSampleTimingInfo {
                duration: INVALID,
                presentation: CMTime { value: at, timescale: 1_000_000_000, flags: 1, epoch: 0 },
                decode: INVALID,
            };
            let mut sample = std::ptr::null();
            let made = CMSampleBufferCreateReadyWithImageBuffer(std::ptr::null(), image, format, &timing, &mut sample);
            CFRelease(format);
            if made != 0 {
                return Err(format!("sample buffer: OSStatus {made}"));
            }
            let status: isize = msg_send![&*stream.layer, status];
            if status == 2 {
                let _: () = msg_send![&*stream.layer, flush];
            }
            let _: () = msg_send![&*stream.layer, enqueueSampleBuffer: sample as *const CMSampleBuffer];
            CFRelease(sample);
        }
        Ok(())
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        if let Some(stream) = STREAMS.lock().unwrap().as_mut().and_then(|m| m.remove(&self.id)) {
            // SAFETY: flushing a layer this stream owned before letting the window drop it.
            let _: () = unsafe { msg_send![&*stream.layer, flushAndRemoveImage] };
            gpui_macos::unregister_underlay(self.id);
        }
    }
}
