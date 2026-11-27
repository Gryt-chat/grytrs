//! Sharing a display or window from macOS: ScreenCaptureKit hands over frames already scaled and in the
//! encoder's pixel format, VideoToolbox encodes them on a thread of its own, and each frame goes
//! out through the call's video session. The same calls as Windows' `video_send`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use gryt_core::video_wire::{Codec, Header};

use crate::capture_sources::{Source, list, wait};
use gryt_core::video_rate::{MIN_BITRATE, RateControl, STATS_EVERY};

use crate::h264::Encoder;

/// A screen share goes out on track 1; 0 is left for a camera.
pub const SCREEN_TRACK: u8 = 1;

/// Several windows can go out at once, each on a track of its own from 1 up.
pub const MULTI: bool = true;
/// Tracks whose next frame must be a keyframe, one bit each.
static KEYFRAMES: AtomicU64 = AtomicU64::new(0);
/// Per track, and kept across shares: a viewer drops frame numbers at or behind the last it showed.
static FRAME_NOS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
/// The window whose sound goes out; the voice helper captures one at a time.
static SOUND_TRACK: AtomicU8 = AtomicU8::new(SCREEN_TRACK);
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static AUDIO_OUT: AtomicU64 = AtomicU64::new(0);
static TARGET_KBPS: Mutex<u32> = Mutex::new(0);
/// Per track, the worst loss and delay the SFU's demand sums carried since the encoder last looked.
static VIEWER_LOSS: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_DELAY: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_HEARD: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
/// Per track, the SFU's last sum said nobody draws it: nothing is encoded or sent until somebody does.
pub static UNWATCHED: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

struct Running {
    _capture: Box<dyn gpui::ScreenCaptureStream>,
    stop: std::sync::mpsc::SyncSender<()>,
}
// SAFETY: the capture stream is only dropped, which stops it; ScreenCaptureKit allows that from any thread.
unsafe impl Send for Running {}

static RUNNING: Mutex<Vec<(u8, Running)>> = Mutex::new(Vec::new());

fn take_keyframe(track: u8) -> bool {
    KEYFRAMES.fetch_and(!(1 << track), Ordering::Relaxed) & (1 << track) != 0
}

/// The tracks going out now.
pub fn tracks() -> Vec<u8> {
    RUNNING.lock().unwrap().iter().map(|(t, _)| *t).collect()
}

/// A captured frame on its way to the encoder.
struct Captured(objc2_core_foundation::CFRetained<objc2_core_video::CVImageBuffer>, u32);
// SAFETY: a CVImageBuffer is a CoreFoundation object, safe to retain, release and read from any thread.
unsafe impl Send for Captured {}

/// The capture starting up, waited on from a thread of its own.
struct Starting<T>(T);
// SAFETY: as Running; the stream inside is only stored or dropped.
unsafe impl<T> Send for Starting<T> {}

/// Starts sharing `source` at `fps`, scaled to `height` (even width, the source's shape),
/// replacing any share already running.
pub fn start(source: &Source, fps: u32, height: u32, kbps: u32) {
    stop();
    start_on(SCREEN_TRACK, source, fps, height, kbps, true);
}

/// `source` on `track` (1 to 63), next to whatever else is out. `sound_too` moves the share's sound to it.
pub fn start_on(track: u8, source: &Source, fps: u32, height: u32, kbps: u32, sound_too: bool) {
    let track = track.clamp(1, 63);
    stop_track(track);
    let (dw, dh) = source.pixels();
    let height = height.min(dh) & !1;
    let width = ((dw as u64 * height as u64 / dh.max(1) as u64) as u32 & !1).max(2);
    let kbps = kbps.max(gryt_core::stream_quality::share_kbps_floor(width, height, fps));
    *TARGET_KBPS.lock().unwrap() = kbps;
    let (frames_in, frames) = std::sync::mpsc::sync_channel::<Captured>(1);
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    UNWATCHED[track as usize].store(false, Ordering::Relaxed);
    if RUNNING.lock().unwrap().is_empty() {
        for counter in [&SENT, &BYTES, &ENCODE_US, &DROPPED] {
            counter.store(0, Ordering::Relaxed);
        }
        *STARTED.lock().unwrap() = Some(Instant::now());
    }
    if sound_too {
        SOUND_TRACK.store(track, Ordering::Relaxed);
        sound(source);
    }
    std::thread::Builder::new()
        .name("screen-encode".into())
        .spawn(move || {
            let mut encoder = match Encoder::new(width, height, fps, kbps) {
                Ok(e) => e,
                Err(e) => return eprintln!("video    share: {e}"),
            };
            let mut rate = RateControl::new(kbps as f64 * 1000.0, MIN_BITRATE, kbps as f64 * 1000.0);
            let (mut set_kbps, mut sent, epoch) = (kbps, 0u64, Instant::now());
            let (mut read, mut paused) = (epoch, false);
            loop {
                if stop_rx.try_recv().is_ok() {
                    return;
                }
                let Captured(image, stamp) = match frames.recv_timeout(Duration::from_millis(200)) {
                    Ok(f) => f,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                };
                if UNWATCHED[track as usize].load(Ordering::Relaxed) {
                    paused = true;
                    continue;
                }
                if std::mem::take(&mut paused) {
                    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                }
                let began = Instant::now();
                // A report is read as it comes, so a cut doesn't wait for the next reading.
                if began.duration_since(read) >= STATS_EVERY || VIEWER_HEARD[track as usize].load(Ordering::Relaxed) {
                    let loss = VIEWER_LOSS[track as usize].swap(0, Ordering::Relaxed) as f64 / 255.0;
                    let delay = VIEWER_DELAY[track as usize].swap(0, Ordering::Relaxed) as f64 * 4.0;
                    let heard = VIEWER_HEARD[track as usize].swap(false, Ordering::Relaxed);
                    let want = (rate.update(began.duration_since(epoch).as_secs_f64() * 1000.0, sent, heard.then_some((loss, delay))) / 1000.0) as u32;
                    if want != set_kbps && encoder.set_kbps(want).is_ok() {
                        set_kbps = want;
                        *TARGET_KBPS.lock().unwrap() = want;
                    }
                    read = began;
                }
                let key = take_keyframe(track);
                // SAFETY: a CVImageBuffer from ScreenCaptureKit is a CVPixelBuffer.
                let picture = unsafe { &*objc2_core_foundation::CFRetained::as_ptr(&image).as_ptr().cast::<objc2_core_video::CVPixelBuffer>() };
                match encoder.encode(picture, key) {
                    Ok(None) => {
                        DROPPED.fetch_add(1, Ordering::Relaxed);
                        if key {
                            KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                        }
                    }
                    Ok(Some(e)) => {
                        let head = Header {
                            keyframe: e.keyframe,
                            track,
                            codec: Codec::H264 as u8,
                            frame: FRAME_NOS[track as usize].fetch_add(1, Ordering::Relaxed) as u16,
                            piece: 0,
                            pieces: 1,
                            layer: 0,
                            timestamp: stamp,
                        };
                        BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                        sent += e.data.len() as u64;
                        SENT.fetch_add(1, Ordering::Relaxed);
                        crate::video_receive::send(head, e.data);
                    }
                    Err(e) => eprintln!("video    share: {e}"),
                }
                ENCODE_US.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            }
        })
        .ok();
    let settings = gpui_macos::CaptureSettings { width, height, fps, pixel_format: u32::from_be_bytes(*b"420v"), shows_cursor: true };
    let ready = gpui_macos::capture(
        source.target(),
        settings,
        Box::new(move |frame| {
            // A frame the encoder hasn't room for is dropped, so the share never runs behind.
            let _ = frames_in.try_send(Captured(frame.0, crate::video_receive::server_now_us()));
        }),
    );
    let ready = Starting(ready);
    std::thread::Builder::new()
        .name("screen-capture-start".into())
        .spawn(move || {
            let mut ready = ready;
            match wait(|| ready.0.try_recv().ok(), Duration::from_secs(5)) {
                Some(Ok(capture)) => RUNNING.lock().unwrap().push((track, Running { _capture: capture, stop: stop_tx })),
                Some(Err(e)) => eprintln!("video    share: {e}"),
                None => eprintln!("video    share: screen capture didn't start"),
            }
        })
        .ok();
}

pub fn stop() {
    for (_, running) in RUNNING.lock().unwrap().drain(..) {
        let _ = running.stop.try_send(());
    }
    crate::voice::command("share off".into());
}

/// Stops the window on `track` and leaves the rest; its sound goes with it.
pub fn stop_track(track: u8) {
    let mut running = RUNNING.lock().unwrap();
    if let Some(at) = running.iter().position(|(t, _)| *t == track) {
        let _ = running.remove(at).1.stop.try_send(());
        if SOUND_TRACK.load(Ordering::Relaxed) == track {
            crate::voice::command("share off".into());
        }
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, window: u32) -> *const std::ffi::c_void;
    static kCGWindowOwnerPID: *const std::ffi::c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: *const std::ffi::c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const std::ffi::c_void, index: isize) -> *const std::ffi::c_void;
    fn CFDictionaryGetValue(dict: *const std::ffi::c_void, key: *const std::ffi::c_void) -> *const std::ffi::c_void;
    fn CFNumberGetValue(number: *const std::ffi::c_void, kind: isize, out: *mut std::ffi::c_void) -> u8;
    fn CFRelease(cf: *const std::ffi::c_void);
}

/// The process that owns a window, from the window server's own list.
fn window_pid(window: u32) -> Option<u32> {
    // SAFETY: CoreGraphics' documented window list for one window (kCGWindowListOptionIncludingWindow),
    // read as the CFArray of CFDictionary it is and released here.
    unsafe {
        let list = CGWindowListCopyWindowInfo(1 << 3, window);
        if list.is_null() {
            return None;
        }
        let mut pid: i32 = 0;
        if CFArrayGetCount(list) > 0 {
            let number = CFDictionaryGetValue(CFArrayGetValueAtIndex(list, 0), kCGWindowOwnerPID);
            // kCFNumberSInt32Type
            if !number.is_null() {
                CFNumberGetValue(number, 3, (&mut pid as *mut i32).cast());
            }
        }
        CFRelease(list);
        u32::try_from(pid).ok().filter(|p| *p != 0)
    }
}

/// The share's sound from the window on `track` now, in place of wherever it came from.
pub fn sound_to(track: u8, source: &Source) {
    SOUND_TRACK.store(track, Ordering::Relaxed);
    sound(source);
}

pub fn sound_off() {
    crate::voice::command("share off".into());
}

/// One of Gryt's own windows, whose sound would play the call back to everyone.
pub fn is_own(source: &Source) -> bool {
    matches!(source, Source::Window { id, .. } if window_pid(*id) == Some(std::process::id()))
}

/// `screenAudio`, as on Windows: everything but Gryt for a screen, the window's own app for a window,
/// and nothing for one of ours. Our process tree takes in the voice helper, so nobody's voice goes out again.
fn sound(source: &Source) {
    let own = std::process::id();
    let line = match source {
        Source::Monitor { .. } => Some(format!("share exclude {own}")),
        Source::Window { id, .. } => window_pid(*id).filter(|p| *p != own).map(|p| format!("share include {p}")),
    };
    crate::voice::command(line.unwrap_or_else(|| "share off".into()));
}

/// A frame of the share's sound from the voice helper, on the screen track's audio twin.
pub fn share_audio(seq: u16, opus: &[u8]) {
    let track = SOUND_TRACK.load(Ordering::Relaxed);
    if !tracks().contains(&track) || opus.len() > gryt_core::video_wire::MAX_PIECE {
        return;
    }
    let head = Header {
        keyframe: true,
        track: track | gryt_core::video_wire::AUDIO_TRACK,
        codec: Codec::Opus as u8,
        frame: seq,
        piece: 0,
        pieces: 1,
        layer: 0,
        timestamp: crate::video_receive::server_now_us(),
    };
    AUDIO_OUT.fetch_add(1, Ordering::Relaxed);
    crate::video_receive::send(head, opus.to_vec());
}

/// The SFU's sum of what the viewers of `track` draw and how it reaches them; the encoder reads it.
pub fn demanded(track: u8, watchers: u8, demand: &gryt_core::video_wire::Demand) {
    if let (Some(loss), Some(delay), Some(heard)) = (VIEWER_LOSS.get(track as usize), VIEWER_DELAY.get(track as usize), VIEWER_HEARD.get(track as usize)) {
        loss.fetch_max(demand.loss, Ordering::Relaxed);
        delay.fetch_max(demand.delay, Ordering::Relaxed);
        heard.store(true, Ordering::Relaxed);
        UNWATCHED[track as usize].store(watchers == 0, Ordering::Relaxed);
    }
}

/// The viewers' worst loss (0 to 1) and delay (ms) on `track` since the last call, or None if none reported.
pub fn viewer_report(track: u8) -> Option<(f64, f64)> {
    let t = track as usize;
    let loss = VIEWER_LOSS[t].swap(0, Ordering::Relaxed) as f64 / 255.0;
    let delay = VIEWER_DELAY[t].swap(0, Ordering::Relaxed) as f64 * 4.0;
    VIEWER_HEARD[t].swap(false, Ordering::Relaxed).then_some((loss, delay))
}

/// A viewer asked the SFU for a keyframe of the window on `track`.
pub fn keyframe_wanted_on(track: u8) {
    if track < 64 {
        KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    }
}

/// `share <fps> [height] [kbps] [source]`, `share stop`, `share stats`, `share sources`; source is an
/// index into `capture_sources::list`, the first display by default.
pub fn verb(line: &str) -> serde_json::Value {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("stop") => {
            stop();
            serde_json::json!({ "ok": true })
        }
        Some("stats") => {
            let secs = STARTED.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64()).max(0.001);
            let sent = SENT.load(Ordering::Relaxed);
            serde_json::json!({
                "sharing": !RUNNING.lock().unwrap().is_empty(),
                "tracks": tracks(),
                "audioOut": AUDIO_OUT.load(Ordering::Relaxed),
                "audioIn": crate::video_receive::SHARE_AUDIO_IN.load(Ordering::Relaxed),
                "inbound": crate::video_receive::inbound(),
                "fps": sent as f64 / secs,
                "kbps": BYTES.load(Ordering::Relaxed) as f64 * 8.0 / 1000.0 / secs,
                "dropped": DROPPED.load(Ordering::Relaxed),
                "targetKbps": *TARGET_KBPS.lock().unwrap(),
                "encodeMs": ENCODE_US.load(Ordering::Relaxed) as f64 / (sent + DROPPED.load(Ordering::Relaxed)).max(1) as f64 / 1000.0,
            })
        }
        Some("sources") => serde_json::json!(list().iter().enumerate().map(|(i, s)| s.label(i)).collect::<Vec<_>>()),
        Some(fps) => {
            let Ok(fps) = fps.parse::<u32>() else { return serde_json::json!({ "error": "share <fps> [height] [kbps] [source] | stop | stats | sources" }) };
            let height = words.next().and_then(|w| w.parse().ok()).unwrap_or(1080);
            let kbps = words.next().and_then(|w| w.parse().ok()).unwrap_or(20000);
            let pick = words.next().and_then(|w| w.parse::<usize>().ok()).unwrap_or(0);
            let Some(source) = list().into_iter().nth(pick) else { return serde_json::json!({ "error": "no such source" }) };
            start(&source, fps, height, kbps);
            serde_json::json!({ "ok": true })
        }
        None => serde_json::json!({ "error": "share <fps> [height] [kbps] [source] | stop | stats | sources" }),
    }
}
