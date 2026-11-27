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
use objc2::runtime::Bool;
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

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CGSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

// SAFETY: these match Core Graphics' structs field for field, by the names objc2 checks against.
unsafe impl objc2::encode::Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl objc2::encode::Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl objc2::encode::Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CGPoint::ENCODING, CGSize::ENCODING]);
}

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
    /// What the window places: the picture itself, or for a camera a clipping box around it.
    layer: Retained<AnyObject>,
    /// The AVSampleBufferDisplayLayer frames go to.
    video: Retained<AnyObject>,
    /// The picture's size, once a frame has come, and where its crop sits, as `object-position`.
    size: (f64, f64),
    framing: (f64, f64),
    /// When the last frame was set to show, in host-clock nanoseconds.
    last: i64,
}
// SAFETY: AVSampleBufferDisplayLayer takes frames from any thread. Only video_tile, on the main
// thread, makes one, and only the window moves it.
unsafe impl Send for Stream {}

static STREAMS: Mutex<Option<HashMap<u64, Stream>>> = Mutex::new(None);

/// Set on an underlay id for a stream's second view, so one stream can show in two places.
const SECOND: u64 = 1 << 48;

/// Set for the view a popped-out window shows, which fits the picture as `object-fit: contain` does.
const POPOUT: u64 = 1 << 49;

/// The id of `id`'s second view: its own layer, fed the same frames.
pub fn second_view(id: u64) -> Option<u64> {
    Some(id | SECOND)
}

/// The view a popout window draws `id` from.
pub fn popout_view(id: u64) -> u64 {
    id | POPOUT
}

/// The stream `id` and its other views, where they've been drawn.
fn views(streams: &mut HashMap<u64, Stream>, id: u64) -> impl Iterator<Item = &mut Stream> {
    streams.iter_mut().filter(move |(k, _)| **k & !(SECOND | POPOUT) == id).map(|(_, s)| s)
}

/// Where a stream's picture goes: a hole in GPUI's frame with this stream's layer under it.
pub fn video_tile(id: u64, radius: f32) -> impl IntoElement {
    let mut streams = STREAMS.lock().unwrap();
    let streams = streams.get_or_insert_with(Default::default);
    if !streams.contains_key(&id) {
        if let Some(video) = new_layer() {
            // Track 0 is a camera, which fills its tile as `object-cover` does; a share fits.
            let layer = if id & 0xff == 0 && id & POPOUT == 0 { camera_box(&video) } else { video.clone() };
            gpui_macos::register_underlay(id, layer.clone());
            let framing = streams.get(&(id & !(SECOND | POPOUT))).map_or((0.5, 0.5), |s| s.framing);
            streams.insert(id, Stream { layer, video, size: (0.0, 0.0), framing, last: 0 });
        }
    }
    if let Some(stream) = streams.get(&id) {
        fit(stream);
    }
    div().size_full().child(gpui::surface(gpui::SurfaceSource::Underlay(id)).size_full().rounded(gpui::px(radius)))
}

/// `scaleX(-1)` on a stream's picture, for a camera seen as in a mirror.
pub fn set_mirrored(id: u64, on: bool) {
    let mut streams = STREAMS.lock().unwrap();
    let Some(streams) = streams.as_mut() else { return };
    // The popout's `<video>` isn't mirrored.
    for stream in views(streams, id).filter(|s| !std::ptr::eq(&*s.layer, &*s.video)) {
        // SAFETY: NSNumber and CALayer's key-value setter, on the layer this module made.
        unsafe {
            let scale: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble: if on { -1.0f64 } else { 1.0f64 }];
            let path = objc2_foundation::NSString::from_str("transform.scale.x");
            let _: () = msg_send![&*stream.layer, setValue: &*scale, forKeyPath: &*path];
        }
    }
}

/// Where a camera's face sits in its tile, as `toObjectPosition` puts it; 0.5, 0.5 is the middle.
pub fn set_framing(id: u64, x: f64, y: f64) {
    let mut streams = STREAMS.lock().unwrap();
    let Some(streams) = streams.as_mut() else { return };
    for stream in views(streams, id) {
        if stream.framing != (x, y) {
            stream.framing = (x, y);
            fit(stream);
        }
    }
}

/// A clipping box with the camera's picture inside, so the picture can sit off-centre.
fn camera_box(video: &AnyObject) -> Retained<AnyObject> {
    // SAFETY: CALayer and AVSampleBufferDisplayLayer setters, on layers made here, on the main thread.
    unsafe {
        let _: () = msg_send![video, setVideoGravity: AVLayerVideoGravityResizeAspectFill];
        // kCALayerWidthSizable | kCALayerHeightSizable, so it keeps up until the next `fit`.
        let _: () = msg_send![video, setAutoresizingMask: 2u32 | 16u32];
        let layer: Retained<AnyObject> = msg_send![class!(CALayer), new];
        let _: () = msg_send![&*layer, setMasksToBounds: Bool::YES];
        let black = CGColorCreateSRGB(0.0, 0.0, 0.0, 1.0);
        let _: () = msg_send![&*layer, setBackgroundColor: black as *const CGColor];
        CFRelease(black);
        let _: () = msg_send![&*layer, addSublayer: video];
        layer
    }
}

/// The picture's frame inside a `w`×`h` box, in layer coordinates (y up), or None before a frame.
fn cover((w, h): (f64, f64), (vw, vh): (f64, f64), (fx, fy): (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    if vw <= 0.0 || vh <= 0.0 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let scale = (w / vw).max(h / vh);
    let (fw, fh) = (vw * scale, vh * scale);
    // A face at the top (y 0) wants the picture's top edge at the box's top, which is y up here.
    Some(((w - fw) * fx, (h - fh) * (1.0 - fy), fw, fh))
}

/// `object-fit: cover` with `object-position`: the picture scaled to cover its box, then moved.
fn fit(stream: &Stream) {
    if std::ptr::eq(&*stream.layer, &*stream.video) {
        return;
    }
    // SAFETY: CALayer geometry on layers this module made, on the main thread, with animation off.
    unsafe {
        let bounds: CGRect = msg_send![&*stream.layer, bounds];
        let (w, h) = (bounds.size.width, bounds.size.height);
        let frame = match cover((w, h), stream.size, stream.framing) {
            Some((x, y, fw, fh)) => CGRect { origin: CGPoint { x, y }, size: CGSize { width: fw, height: fh } },
            None => bounds,
        };
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction), setDisableActions: Bool::YES];
        let _: () = msg_send![&*stream.video, setFrame: frame];
        let _: () = msg_send![class!(CATransaction), commit];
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
        let Some(streams) = streams.as_mut() else { return Ok(()) };
        let mut views: Vec<&mut Stream> = views(streams, self.id).collect();
        let Some(last) = views.iter().map(|v| v.last).max() else { return Ok(()) };
        let period = PERIOD_NS.load(Ordering::Relaxed) as i64;
        // SAFETY: Core Media calls on a live pixel buffer; the sample buffer and format are released here.
        unsafe {
            let now = CMClockGetTime(CMClockGetHostTimeClock());
            let now_ns = (now.value as i128 * 1_000_000_000 / now.timescale.max(1) as i128) as i64;
            // A bunched frame waits a refresh; each frame after takes a quarter back, so the wait doesn't stick.
            let at = now_ns.max((last + period - period / 4).min(now_ns + period));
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
            let size = (objc2_core_video::CVPixelBufferGetWidth(picture) as f64, objc2_core_video::CVPixelBufferGetHeight(picture) as f64);
            for stream in views.iter_mut() {
                stream.last = at;
                stream.size = size;
                let status: isize = msg_send![&*stream.video, status];
                if status == 2 {
                    let _: () = msg_send![&*stream.video, flush];
                }
                let _: () = msg_send![&*stream.video, enqueueSampleBuffer: sample as *const CMSampleBuffer];
            }
            CFRelease(sample);
        }
        Ok(())
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        let mut streams = STREAMS.lock().unwrap();
        let Some(streams) = streams.as_mut() else { return };
        for id in [self.id, self.id | SECOND, self.id | POPOUT] {
            if let Some(stream) = streams.remove(&id) {
                // SAFETY: flushing a layer this stream owned before letting the window drop it.
                let _: () = unsafe { msg_send![&*stream.video, flushAndRemoveImage] };
                gpui_macos::unregister_underlay(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cover;

    #[test]
    fn a_second_view_never_lands_on_another_stream() {
        let top = crate::video_receive::underlay_of(u32::MAX, u8::MAX);
        assert_eq!(top & super::SECOND, 0);
        assert_eq!(super::second_view(top).unwrap() & !super::SECOND, top);
        assert_eq!(super::popout_view(top) & !super::POPOUT, top);
    }

    #[test]
    fn a_wide_picture_in_a_square_box_slides_sideways() {
        // 16:9 into 100×100 is 177.8 wide, so 77.8 hangs over and x picks how much of it is left.
        let (x, y, w, h) = cover((100.0, 100.0), (1920.0, 1080.0), (0.5, 0.5)).unwrap();
        assert!((w - 177.777).abs() < 0.01 && h == 100.0 && y == 0.0 && (x + 38.888).abs() < 0.01);
        assert_eq!(cover((100.0, 100.0), (1920.0, 1080.0), (0.0, 0.5)).unwrap().0, 0.0);
        assert!((cover((100.0, 100.0), (1920.0, 1080.0), (1.0, 0.5)).unwrap().0 + 77.777).abs() < 0.01);
    }

    #[test]
    fn a_face_at_the_top_keeps_the_top_edge() {
        // A portrait picture in a wide box overhangs top and bottom, and y 0 shows its top.
        let (_, y, _, h) = cover((300.0, 100.0), (1080.0, 1920.0), (0.5, 0.0)).unwrap();
        assert!(y < -400.0 && (y + h - 100.0).abs() < 1e-9);
        assert_eq!(cover((300.0, 100.0), (1080.0, 1920.0), (0.5, 1.0)).unwrap().1, 0.0);
        assert!(cover((100.0, 100.0), (0.0, 0.0), (0.5, 0.5)).is_none());
    }
}
