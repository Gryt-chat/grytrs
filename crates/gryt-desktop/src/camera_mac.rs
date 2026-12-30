use gryt_core::lang::tr;
use std::ffi::{c_char, c_void};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use block2::RcBlock;
use gryt_core::video_wire::{Codec, Header};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{define_class, msg_send, ClassType};
use objc2_core_foundation::CFRetained;
use objc2_core_video::{CVImageBuffer, CVPixelBuffer};

use crate::h264::Encoder;
use crate::video_send::{UNWATCHED, viewer_report};
use gryt_core::video_rate::{MIN_BITRATE, RateControl, STATS_EVERY};

pub const CAMERA_TRACK: u8 = 0;

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeVideo: &'static AnyObject;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMSampleBufferGetImageBuffer(buffer: *mut c_void) -> *mut CVImageBuffer;
    fn CMVideoFormatDescriptionGetDimensions(description: *const FormatDescription) -> Dimensions;
}

#[repr(C)]
struct FormatDescription([u8; 0]);
// SAFETY: the pointee is the C struct of that name, only ever passed by pointer.
unsafe impl objc2::encode::RefEncode for FormatDescription {
    const ENCODING_REF: objc2::encode::Encoding = objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("opaqueCMFormatDescription", &[]));
}

#[repr(C)]
struct Dimensions {
    width: i32,
    height: i32,
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: &'static AnyObject;
    static kCVPixelBufferWidthKey: &'static AnyObject;
    static kCVPixelBufferHeightKey: &'static AnyObject;
}

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut AnyObject;
}

static KEYFRAME: AtomicBool = AtomicBool::new(false);
static SENDING: AtomicBool = AtomicBool::new(false);
static LATEST: Mutex<Option<Captured>> = Mutex::new(None);

pub fn latest() -> Option<CFRetained<CVImageBuffer>> {
    LATEST.lock().unwrap().as_ref().map(|c| c.0.clone())
}

static FLIPPED: AtomicBool = AtomicBool::new(false);
static FRAME_NO: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static PAUSED: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static TARGET_KBPS: AtomicU64 = AtomicU64::new(0);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static SIZE: Mutex<(u32, u32)> = Mutex::new((0, 0));

struct Captured(CFRetained<CVImageBuffer>, u32);
// SAFETY: a CVImageBuffer is a CoreFoundation object, safe to retain, release and read from any thread.
unsafe impl Send for Captured {}

static FRAMES: Mutex<Option<std::sync::mpsc::SyncSender<Captured>>> = Mutex::new(None);

struct Running {
    session: Option<Retained<AnyObject>>,
    _delegate: Option<Retained<Delegate>>,
}
// SAFETY: the session is only told to stop and dropped, which AVFoundation allows from any thread.
unsafe impl Send for Running {}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "GrytCameraDelegate"]
    struct Delegate;

    impl Delegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(&self, _output: *mut AnyObject, sample: *mut c_void, _connection: *mut AnyObject) {
            // SAFETY: AVFoundation hands a valid CMSampleBuffer for the length of this call; the image is retained.
            let Some(image) = NonNull::new(unsafe { CMSampleBufferGetImageBuffer(sample) }) else { return };
            let image = unsafe { CFRetained::retain(image) };
            if let Some(tx) = FRAMES.lock().unwrap().as_ref() {
                let _ = tx.try_send(Captured(image, crate::video_receive::server_now_us()));
            }
        }
    }
);

fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn authorization() -> isize {
    let Some(device) = class(c"AVCaptureDevice") else { return 1 };
    // SAFETY: a class method taking the media type constant.
    unsafe { msg_send![device, authorizationStatusForMediaType: AVMediaTypeVideo] }
}

pub fn devices() -> Vec<(String, String)> {
    if crate::camera_synth::enabled() {
        return vec![(crate::camera_synth::ID.into(), crate::camera_synth::NAME.into())];
    }
    let Some(device_class) = class(c"AVCaptureDevice") else { return Vec::new() };
    // SAFETY: AVCaptureDevice's documented class method, and NSArray and AVCaptureDevice getters.
    unsafe {
        let all: Option<Retained<AnyObject>> = msg_send![device_class, devicesWithMediaType: AVMediaTypeVideo];
        let Some(all) = all else { return Vec::new() };
        let count: usize = msg_send![&*all, count];
        (0..count)
            .filter_map(|i| {
                let d: Retained<AnyObject> = msg_send![&*all, objectAtIndex: i];
                let id: Option<Retained<objc2_foundation::NSString>> = msg_send![&*d, uniqueID];
                let name: Option<Retained<objc2_foundation::NSString>> = msg_send![&*d, localizedName];
                Some((id?.to_string(), name?.to_string()))
            })
            .collect()
    }
}

fn device_for(id: &str) -> Option<Retained<AnyObject>> {
    let device_class = class(c"AVCaptureDevice")?;
    // SAFETY: AVCaptureDevice's documented class methods.
    unsafe {
        let chosen: Option<Retained<AnyObject>> = if id.is_empty() { None } else { msg_send![device_class, deviceWithUniqueID: &*objc2_foundation::NSString::from_str(id)] };
        chosen.or_else(|| msg_send![device_class, defaultDeviceWithMediaType: AVMediaTypeVideo])
    }
}

fn modes(device: &AnyObject) -> Vec<(Retained<AnyObject>, u32, u32, f64)> {
    // SAFETY: AVCaptureDevice format getters and Core Media dimensions, as declared.
    unsafe {
        let formats: Retained<AnyObject> = msg_send![device, formats];
        let count: usize = msg_send![&*formats, count];
        (0..count)
            .map(|i| {
                let format: Retained<AnyObject> = msg_send![&*formats, objectAtIndex: i];
                let description: *const FormatDescription = msg_send![&*format, formatDescription];
                let size = CMVideoFormatDescriptionGetDimensions(description);
                let fastest = ranges(&format).iter().map(|(_, max, _)| *max).fold(0.0, f64::max);
                (format, size.width.max(0) as u32, size.height.max(0) as u32, fastest)
            })
            .collect()
    }
}

fn ranges(format: &AnyObject) -> Vec<(f64, f64, Retained<AnyObject>)> {
    // SAFETY: AVFrameRateRange getters on the format's own ranges.
    unsafe {
        let ranges: Retained<AnyObject> = msg_send![format, videoSupportedFrameRateRanges];
        let n: usize = msg_send![&*ranges, count];
        (0..n)
            .map(|j| {
                let r: Retained<AnyObject> = msg_send![&*ranges, objectAtIndex: j];
                let (min, max): (f64, f64) = (msg_send![&*r, minFrameRate], msg_send![&*r, maxFrameRate]);
                (min, max, r)
            })
            .collect()
    }
}

fn choose_mode(device: &AnyObject, quality: &str, fps: u32) -> bool {
    use crate::avplayer::CMTime;
    let modes = modes(device);
    let sizes: Vec<(u32, u32, f64)> = modes.iter().map(|(_, w, h, f)| (*w, *h, *f)).collect();
    let Some(i) = gryt_core::stream_quality::best_mode(&sizes, gryt_core::stream_quality::quality_box(quality), fps) else { return false };
    let format = &modes[i].0;
    let want = f64::from(fps).min(modes[i].3);
    let ranges = ranges(format);
    let Some((min, max, range)) = ranges.iter().filter(|(_, max, _)| max + 0.5 >= want).min_by(|a, b| a.1.total_cmp(&b.1)) else { return false };
    // SAFETY: AVCaptureDevice configuration under its lock, with a duration inside the chosen range.
    unsafe {
        let locked: bool = msg_send![device, lockForConfiguration: std::ptr::null_mut::<*mut AnyObject>()];
        if !locked {
            return false;
        }
        let _: () = msg_send![device, setActiveFormat: &**format];
        let duration: CMTime = if want + 0.5 >= *max {
            msg_send![&**range, minFrameDuration]
        } else if want >= *min {
            CMTime { value: 1000, timescale: (want * 1000.0).round() as i32, flags: 1, epoch: 0 }
        } else {
            msg_send![&**range, maxFrameDuration]
        };
        let _: () = msg_send![device, setActiveVideoMinFrameDuration: duration];
    }
    true
}

pub fn capabilities(id: &str) -> gryt_core::stream_quality::Capabilities {
    use gryt_core::stream_quality::{Capabilities, Mode};
    let mut ceiling: Option<Mode> = None;
    if crate::camera_synth::enabled() {
        let (width, height, fps) = crate::camera_synth::ceiling();
        ceiling = Some(Mode { width, height, fps });
    } else if let Some(device) = device_for(id) {
        for (_, w, h, fps) in modes(&device) {
            let m = ceiling.get_or_insert(Mode { width: 0.0, height: 0.0, fps: 0.0 });
            m.width = m.width.max(f64::from(w));
            m.height = m.height.max(f64::from(h));
            m.fps = m.fps.max(fps);
        }
    }
    let (w, h) = *SIZE.lock().unwrap();
    let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
    let live = (RUNNING.lock().unwrap().is_some() && w > 0).then(|| Mode { width: f64::from(w), height: f64::from(h), fps: SENT.load(Ordering::Relaxed) as f64 / secs });
    Capabilities { ceiling, live }
}

pub fn start(device: &str, quality: &str, fps: u32, kbps: u32, send: bool) -> Result<(), &'static str> {
    stop();
    SENDING.store(send, Ordering::Relaxed);
    FLIPPED.store(false, Ordering::Relaxed);
    let synthetic = crate::camera_synth::enabled();
    match if synthetic { 3 } else { authorization() } {
        3 => {}
        0 => {
            let Some(device_class) = class(c"AVCaptureDevice") else { return Err(tr("No camera detected. Make sure one is connected.")) };
            let (chosen, quality) = (device.to_string(), quality.to_string());
            let block = RcBlock::new(move |granted: Bool| {
                if granted.as_bool() {
                    if let Err(e) = start(&chosen, &quality, fps, kbps, send) {
                        eprintln!("camera   {e}");
                    }
                }
            });
            // SAFETY: AVCaptureDevice's documented access request; the block is copied by the callee.
            let _: () = unsafe { msg_send![device_class, requestAccessForMediaType: AVMediaTypeVideo, completionHandler: &*block] };
            return Ok(());
        }
        1 | 2 => return Err(tr("Camera access was denied. Check your permissions.")),
        _ => return Err(tr("Failed to start camera. Please try again.")),
    }
    let (frames_in, frames) = std::sync::mpsc::sync_channel::<Captured>(1);
    let flipped_pref = crate::user_store_file::read().get("cameraFlipped", serde_json::json!(false)).as_bool().unwrap_or(false);
    let session = if synthetic {
        FLIPPED.store(flipped_pref, Ordering::Relaxed);
        *FRAMES.lock().unwrap() = Some(frames_in.clone());
        crate::camera_synth::spawn(quality, fps, flipped_pref, move |image| {
            !matches!(frames_in.try_send(Captured(image, crate::video_receive::server_now_us())), Err(std::sync::mpsc::TrySendError::Disconnected(_)))
        });
        Running { session: None, _delegate: None }
    } else {
    // SAFETY: each message goes to the class or object AVFoundation documents it on, with its declared types.
    unsafe {
        let device: Retained<AnyObject> = device_for(device).ok_or(tr("No camera detected. Make sure one is connected."))?;
        let input_class = class(c"AVCaptureDeviceInput").ok_or(tr("Failed to start camera. Please try again."))?;
        let input: Option<Retained<AnyObject>> = msg_send![input_class, deviceInputWithDevice: &*device, error: std::ptr::null_mut::<*mut AnyObject>()];
        let input = input.ok_or(tr("Failed to start camera — is it in use by another application?"))?;
        let session: Retained<AnyObject> = msg_send![class(c"AVCaptureSession").ok_or(tr("Failed to start camera. Please try again."))?, new];
        let _: () = msg_send![&*session, addInput: &*input];
        let output: Retained<AnyObject> = msg_send![class(c"AVCaptureVideoDataOutput").ok_or(tr("Failed to start camera. Please try again."))?, new];
        let format: Retained<AnyObject> = msg_send![class(c"NSNumber").ok_or(tr("Failed to start camera. Please try again."))?, numberWithUnsignedInt: u32::from_be_bytes(*b"420v")];
        let settings: Retained<AnyObject> = msg_send![class(c"NSMutableDictionary").ok_or(tr("Failed to start camera. Please try again."))?, new];
        let _: () = msg_send![&*settings, setObject: &*format, forKey: kCVPixelBufferPixelFormatTypeKey];
        if let Some((w, h)) = gryt_core::stream_quality::quality_box(quality) {
            let number = class(c"NSNumber").ok_or(tr("Failed to start camera. Please try again."))?;
            let (w, h): (Retained<AnyObject>, Retained<AnyObject>) = (msg_send![number, numberWithUnsignedInt: w], msg_send![number, numberWithUnsignedInt: h]);
            let _: () = msg_send![&*settings, setObject: &*w, forKey: kCVPixelBufferWidthKey];
            let _: () = msg_send![&*settings, setObject: &*h, forKey: kCVPixelBufferHeightKey];
        }
        let _: () = msg_send![&*output, setVideoSettings: &*settings];
        let _: () = msg_send![&*output, setAlwaysDiscardsLateVideoFrames: Bool::YES];
        let delegate: Retained<Delegate> = msg_send![Delegate::class(), new];
        let queue = dispatch_queue_create(c"chat.gryt.camera".as_ptr(), std::ptr::null());
        let _: () = msg_send![&*output, setSampleBufferDelegate: &*delegate, queue: queue];
        let _: () = msg_send![&*session, addOutput: &*output];
        let flipped = crate::user_store_file::read().get("cameraFlipped", serde_json::json!(false)).as_bool().unwrap_or(false);
        let connection: Option<Retained<AnyObject>> = msg_send![&*output, connectionWithMediaType: AVMediaTypeVideo];
        if let Some(c) = connection.filter(|c| msg_send![&**c, isVideoMirroringSupported]) {
            let _: () = msg_send![&*c, setAutomaticallyAdjustsVideoMirroring: Bool::NO];
            let _: () = msg_send![&*c, setVideoMirrored: Bool::new(flipped)];
            let on: bool = msg_send![&*c, isVideoMirrored];
            FLIPPED.store(on, Ordering::Relaxed);
        }
        *FRAMES.lock().unwrap() = Some(frames_in);
        let locked = choose_mode(&device, quality, fps);
        let _: () = msg_send![&*session, startRunning];
        if locked {
            let _: () = msg_send![&*device, unlockForConfiguration];
        }
        Running { session: Some(session), _delegate: Some(delegate) }
    }
    };
    *RUNNING.lock().unwrap() = Some(session);
    KEYFRAME.store(true, Ordering::Relaxed);
    UNWATCHED[CAMERA_TRACK as usize].store(false, Ordering::Relaxed);
    for counter in [&SENT, &BYTES, &ENCODE_US, &PAUSED, &DROPPED] {
        counter.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
    std::thread::Builder::new()
        .name("camera-encode".into())
        .spawn(move || {
            let mut encoder: Option<Encoder> = None;
            let every = Duration::from_secs_f64(0.9 / f64::from(fps.max(1)));
            let own = crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, CAMERA_TRACK);
            let mut presenter = crate::video_presenter::Presenter::new(own).ok();
            let mut last: Option<Instant> = None;
            let (mut rate, mut set_kbps, mut sent, mut paused) = (None::<RateControl>, 0, 0u64, false);
            let (started, mut read) = (Instant::now(), Instant::now());
            loop {
                let Captured(image, stamp) = match frames.recv_timeout(Duration::from_millis(500)) {
                    Ok(f) => f,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                };
                let began = Instant::now();
                if last.is_some_and(|l| began - l < every) {
                    continue;
                }
                last = Some(began);
                *LATEST.lock().unwrap() = Some(Captured(image.clone(), stamp));
                // SAFETY: a CVImageBuffer from AVCaptureVideoDataOutput is a CVPixelBuffer.
                let picture = unsafe { &*CFRetained::as_ptr(&image).as_ptr().cast::<CVPixelBuffer>() };
                if let Some(p) = presenter.as_mut() {
                    // SAFETY: retaining the frame's own buffer for the display layer.
                    let _ = p.present(&unsafe { CFRetained::retain(NonNull::from(picture)) });
                }
                if encoder.is_none() {
                    let (w, h) = (objc2_core_video::CVPixelBufferGetWidth(picture) as u32, objc2_core_video::CVPixelBufferGetHeight(picture) as u32);
                    *SIZE.lock().unwrap() = (w, h);
                    set_kbps = crate::screen_share_settings::send_kbps(kbps, w, h, fps);
                    rate = Some(RateControl::new(set_kbps as f64 * 1000.0, MIN_BITRATE, set_kbps as f64 * 1000.0));
                    TARGET_KBPS.store(u64::from(set_kbps), Ordering::Relaxed);
                    match Encoder::new(w, h, fps, set_kbps) {
                        Ok(e) => encoder = Some(e),
                        Err(e) => return eprintln!("camera   {e}"),
                    }
                }
                let (Some(enc), Some(rate)) = (encoder.as_mut(), rate.as_mut()) else { return };
                let sending = SENDING.load(Ordering::Relaxed);
                if sending && UNWATCHED[CAMERA_TRACK as usize].load(Ordering::Relaxed) {
                    paused = true;
                    PAUSED.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                if std::mem::take(&mut paused) {
                    KEYFRAME.store(true, Ordering::Relaxed);
                }
                if sending && began.duration_since(read) >= STATS_EVERY {
                    let want = (rate.update(began.duration_since(started).as_secs_f64() * 1000.0, sent, viewer_report(CAMERA_TRACK)) / 1000.0) as u32;
                    if want != set_kbps && enc.set_kbps(want).is_ok() {
                        set_kbps = want;
                        TARGET_KBPS.store(u64::from(want), Ordering::Relaxed);
                    }
                    read = began;
                }
                let key = KEYFRAME.swap(false, Ordering::Relaxed);
                match enc.encode(picture, key) {
                    Ok(Some(e)) => {
                        let head = Header {
                            keyframe: e.keyframe,
                            track: CAMERA_TRACK,
                            codec: Codec::H264 as u8,
                            frame: FRAME_NO.fetch_add(1, Ordering::Relaxed) as u16,
                            piece: 0,
                            pieces: 1,
                            layer: 0,
                            timestamp: stamp,
                        };
                        BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                        SENT.fetch_add(1, Ordering::Relaxed);
                        if SENDING.load(Ordering::Relaxed) {
                            sent += e.data.len() as u64;
                            crate::video_receive::send(head, e.data);
                        }
                    }
                    Ok(None) if key => KEYFRAME.store(true, Ordering::Relaxed),
                    Ok(None) => {
                        DROPPED.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(e) => eprintln!("camera   {e}"),
                }
                ENCODE_US.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            }
        })
        .ok();
    Ok(())
}

pub fn stop() {
    *FRAMES.lock().unwrap() = None;
    *LATEST.lock().unwrap() = None;
    crate::camera_synth::stop();
    if let Some(running) = RUNNING.lock().unwrap().take() {
        if let Some(session) = &running.session {
            // SAFETY: AVCaptureSession's documented stop.
            let _: () = unsafe { msg_send![&**session, stopRunning] };
        }
    }
}

pub fn error() -> Option<&'static str> {
    None
}

pub fn take_failure() -> Option<&'static str> {
    None
}

pub fn running() -> bool {
    RUNNING.lock().unwrap().is_some() && SENDING.load(Ordering::Relaxed)
}

pub fn previewing() -> bool {
    RUNNING.lock().unwrap().is_some() && !SENDING.load(Ordering::Relaxed)
}

pub fn go_live() {
    KEYFRAME.store(true, Ordering::Relaxed);
    SENDING.store(true, Ordering::Relaxed);
}

pub fn keyframe_wanted() {
    KEYFRAME.store(true, Ordering::Relaxed);
}

pub fn frames() -> u64 {
    SENT.load(Ordering::Relaxed)
}

pub fn stats() -> serde_json::Value {
    let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
    let sent = SENT.load(Ordering::Relaxed);
    serde_json::json!({
        "camera": running(),
        "preview": previewing(),
        "authorization": authorization(),
        "size": *SIZE.lock().unwrap(),
        "ceiling": capabilities("").ceiling.map(|m| (m.width, m.height, m.fps)),
        "fps": sent as f64 / secs,
        "flipped": FLIPPED.load(Ordering::Relaxed),
        "kbps": BYTES.load(Ordering::Relaxed) as f64 * 8.0 / 1000.0 / secs,
        "encodeMs": ENCODE_US.load(Ordering::Relaxed) as f64 / sent.max(1) as f64 / 1000.0,
        "pausedFrames": PAUSED.load(Ordering::Relaxed),
        "droppedFrames": DROPPED.load(Ordering::Relaxed),
        "targetKbps": TARGET_KBPS.load(Ordering::Relaxed),
    })
}
