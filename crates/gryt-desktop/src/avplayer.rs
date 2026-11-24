//! `<video>` and `<audio>` on macOS: AVPlayer through objc2. The sound goes through the
//! system, and frames come out as CoreVideo buffers that GPUI's surface element draws.

use std::cell::RefCell;
use std::ffi::CStr;
use std::ptr::NonNull;

use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;
use objc2_foundation::NSString;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMTimeMakeWithSeconds(seconds: f64, timescale: i32) -> CMTime;
    fn CMTimeGetSeconds(time: CMTime) -> f64;
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: &'static AnyObject;
    static kCVPixelBufferMetalCompatibilityKey: &'static AnyObject;
    static kCVPixelBufferIOSurfacePropertiesKey: &'static AnyObject;
}

/// GPUI's Metal surface draws only this: `kCVPixelFormatType_420YpCbCr8BiPlanarFullRange`.
const FORMAT_420F: u32 = 0x3432_3066;
/// `kCVPixelFormatType_32BGRA`, for frames read back as an image.
const FORMAT_BGRA: u32 = 0x4247_5241;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

unsafe impl Encode for CMTime {
    const ENCODING: Encoding = Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
}

unsafe impl RefEncode for CMTime {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CMTimeRange {
    start: CMTime,
    duration: CMTime,
}

unsafe impl Encode for CMTimeRange {
    const ENCODING: Encoding = Encoding::Struct("?", &[CMTime::ENCODING, CMTime::ENCODING]);
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

const ZERO: CMTime = CMTime { value: 0, timescale: 1, flags: 1, epoch: 0 };

fn class(name: &CStr) -> &'static AnyClass {
    AnyClass::get(name).expect("AVFoundation is linked")
}

fn seconds(t: CMTime) -> f64 {
    // SAFETY: a plain function on a value.
    unsafe { CMTimeGetSeconds(t) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Loading,
    Ready,
    Failed,
}

/// One file's player. Not `Send`: it lives on the UI thread.
pub struct Player {
    player: Retained<AnyObject>,
    item: Retained<AnyObject>,
    output: Option<Retained<AnyObject>>,
    /// The output only hands over a frame once, so the last one is kept to draw again.
    last: RefCell<Option<CFRetained<CVPixelBuffer>>>,
}

impl Player {
    /// A file path or an http(s) address. `video` asks for frames as well as sound.
    pub fn open(source: &str, video: bool) -> Option<Player> {
        Self::open_as(source, video.then_some(FORMAT_420F))
    }

    /// Frames in BGRA for `frame_bgra`, where they're drawn as images rather than a surface.
    pub fn open_bgra(source: &str) -> Option<Player> {
        Self::open_as(source, Some(FORMAT_BGRA))
    }

    fn open_as(source: &str, format: Option<u32>) -> Option<Player> {
        // SAFETY: every message below is sent to the class or object it's documented on, with
        // the argument and return types AVFoundation and Foundation declare for it.
        unsafe {
            let s = NSString::from_str(source);
            let url: Option<Retained<AnyObject>> = if source.starts_with("http://") || source.starts_with("https://") {
                msg_send![class(c"NSURL"), URLWithString: &*s]
            } else {
                msg_send![class(c"NSURL"), fileURLWithPath: &*s]
            };
            let item: Option<Retained<AnyObject>> = msg_send![class(c"AVPlayerItem"), playerItemWithURL: &*url?];
            let item = item?;
            let output = if let Some(format) = format {
                let format: Retained<AnyObject> = msg_send![class(c"NSNumber"), numberWithUnsignedInt: format];
                let yes: Retained<AnyObject> = msg_send![class(c"NSNumber"), numberWithBool: Bool::YES];
                let surface: Retained<AnyObject> = msg_send![class(c"NSDictionary"), dictionary];
                let keys = [kCVPixelBufferPixelFormatTypeKey as *const AnyObject, kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferIOSurfacePropertiesKey];
                let values = [&*format as *const AnyObject, &*yes, &*surface];
                let attributes: Retained<AnyObject> =
                    msg_send![class(c"NSDictionary"), dictionaryWithObjects: values.as_ptr(), forKeys: keys.as_ptr(), count: keys.len()];
                let alloc: Allocated<AnyObject> = msg_send![class(c"AVPlayerItemVideoOutput"), alloc];
                let output: Retained<AnyObject> = msg_send![alloc, initWithPixelBufferAttributes: &*attributes];
                let _: () = msg_send![&*item, addOutput: &*output];
                Some(output)
            } else {
                None
            };
            let player: Option<Retained<AnyObject>> = msg_send![class(c"AVPlayer"), playerWithPlayerItem: &*item];
            Some(Player { player: player?, item, output, last: RefCell::new(None) })
        }
    }

    pub fn status(&self) -> Status {
        // SAFETY: `status` is an NSInteger property of AVPlayerItem.
        match unsafe { msg_send![&*self.item, status] } {
            1isize => Status::Ready,
            2 => Status::Failed,
            _ => Status::Loading,
        }
    }

    pub fn play(&self) {
        // SAFETY: AVPlayer's `play`.
        unsafe { msg_send![&*self.player, play] }
    }

    pub fn pause(&self) {
        // SAFETY: AVPlayer's `pause`.
        unsafe { msg_send![&*self.player, pause] }
    }

    pub fn playing(&self) -> bool {
        // SAFETY: `rate` is a float property of AVPlayer.
        let rate: f32 = unsafe { msg_send![&*self.player, rate] };
        rate > 0.0
    }

    /// To the exact frame, as dragging the bar wants.
    pub fn seek(&self, to: f64) {
        // SAFETY: AVPlayer's `seekToTime:toleranceBefore:toleranceAfter:` takes three CMTimes.
        unsafe {
            let t = CMTimeMakeWithSeconds(to.max(0.0), 600);
            let _: () = msg_send![&*self.player, seekToTime: t, toleranceBefore: ZERO, toleranceAfter: ZERO];
        }
    }

    /// 0 to 1, as `HTMLMediaElement.volume`.
    pub fn set_volume(&self, volume: f32, muted: bool) {
        // SAFETY: AVPlayer's float `volume` and BOOL `muted` properties.
        unsafe {
            let _: () = msg_send![&*self.player, setVolume: volume.clamp(0.0, 1.0)];
            let _: () = msg_send![&*self.player, setMuted: Bool::new(muted)];
        }
    }

    pub fn time(&self) -> f64 {
        // SAFETY: AVPlayer's `currentTime` returns a CMTime.
        let t: CMTime = unsafe { msg_send![&*self.player, currentTime] };
        seconds(t).max(0.0)
    }

    /// Seconds, or 0 until it's known.
    pub fn duration(&self) -> f64 {
        // SAFETY: AVPlayerItem's `duration` returns a CMTime.
        let d: CMTime = unsafe { msg_send![&*self.item, duration] };
        Some(seconds(d)).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(0.0)
    }

    /// The end of the loaded stretch the playhead is in, as `bufferedEnd` reads `buffered`.
    pub fn buffered_end(&self) -> f64 {
        let now = self.time();
        // SAFETY: `loadedTimeRanges` is an NSArray of NSValues holding CMTimeRanges.
        unsafe {
            let ranges: Retained<AnyObject> = msg_send![&*self.item, loadedTimeRanges];
            let count: usize = msg_send![&*ranges, count];
            for i in 0..count {
                let value: Retained<AnyObject> = msg_send![&*ranges, objectAtIndex: i];
                let r: CMTimeRange = msg_send![&*value, CMTimeRangeValue];
                let (start, end) = (seconds(r.start), seconds(r.start) + seconds(r.duration));
                if start <= now + 0.5 && now <= end {
                    return end;
                }
            }
        }
        0.0
    }

    /// The picture's size once it's known.
    pub fn size(&self) -> Option<(f64, f64)> {
        // SAFETY: AVPlayerItem's `presentationSize` returns a CGSize.
        let s: CGSize = unsafe { msg_send![&*self.item, presentationSize] };
        (s.width > 0.0 && s.height > 0.0).then_some((s.width, s.height))
    }

    /// The frame to draw now, or the last one while no new one is due.
    pub fn frame(&self) -> Option<CFRetained<CVPixelBuffer>> {
        self.pull();
        self.last.borrow().clone()
    }

    /// Takes the frame due now, if there's a new one, into `last`. True when there was.
    fn pull(&self) -> bool {
        let Some(output) = self.output.as_ref() else { return false };
        // SAFETY: AVPlayerItemVideoOutput's documented time and copy messages. The copy hands
        // over a +1 buffer, which `CFRetained::from_raw` takes ownership of.
        unsafe {
            let t: CMTime = msg_send![&**output, itemTimeForHostTime: CACurrentMediaTime()];
            let fresh: Bool = msg_send![&**output, hasNewPixelBufferForItemTime: t];
            if fresh.as_bool() {
                let raw: *mut CVPixelBuffer = msg_send![&**output, copyPixelBufferForItemTime: t, itemTimeForDisplay: std::ptr::null_mut::<CMTime>()];
                if let Some(p) = NonNull::new(raw) {
                    *self.last.borrow_mut() = Some(CFRetained::from_raw(p));
                    return true;
                }
            }
        }
        false
    }
}

impl Player {
    /// A new frame since last asked, as tightly packed BGRA, for an output opened with `open_bgra`.
    pub fn frame_bgra(&self) -> Option<(u32, u32, Vec<u8>)> {
        if !self.pull() {
            return None;
        }
        let frame = self.last.borrow().clone()?;
        use objc2_core_video::*;
        let (w, h) = (CVPixelBufferGetWidth(&frame), CVPixelBufferGetHeight(&frame));
        // SAFETY: the buffer is locked read-only while its rows are copied, and unlocked after.
        unsafe {
            if CVPixelBufferLockBaseAddress(&frame, CVPixelBufferLockFlags::ReadOnly) != 0 {
                return None;
            }
            let base = CVPixelBufferGetBaseAddress(&frame) as *const u8;
            let stride = CVPixelBufferGetBytesPerRow(&frame);
            let mut out = Vec::with_capacity(w * h * 4);
            if !base.is_null() {
                for row in 0..h {
                    out.extend_from_slice(std::slice::from_raw_parts(base.add(row * stride), w * 4));
                }
            }
            CVPixelBufferUnlockBaseAddress(&frame, CVPixelBufferLockFlags::ReadOnly);
            (out.len() == w * h * 4).then_some((w as u32, h as u32, out))
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.pause();
    }
}
