//! Sharing a display or window from macOS: ScreenCaptureKit hands over frames already scaled and in the
//! encoder's pixel format, VideoToolbox encodes them on a thread of its own, and each frame goes
//! out through the call's video session. The same calls as Windows' `video_send`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::video_wire::{Codec, Header};

use crate::capture_sources::{Source, list, wait};
use crate::h264::Encoder;

/// A screen share goes out on track 1; 0 is left for a camera.
pub const SCREEN_TRACK: u8 = 1;

static KEYFRAME: AtomicBool = AtomicBool::new(false);
static FRAME_NO: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static TARGET_KBPS: Mutex<u32> = Mutex::new(0);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

struct Running {
    _capture: Box<dyn gpui::ScreenCaptureStream>,
    stop: std::sync::mpsc::SyncSender<()>,
}
// SAFETY: the capture stream is only dropped, which stops it; ScreenCaptureKit allows that from any thread.
unsafe impl Send for Running {}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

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
    let (dw, dh) = source.pixels();
    let height = height.min(dh) & !1;
    let width = ((dw as u64 * height as u64 / dh.max(1) as u64) as u32 & !1).max(2);
    let kbps = kbps.max(kbps_floor(width, height, fps));
    *TARGET_KBPS.lock().unwrap() = kbps;
    let (frames_in, frames) = std::sync::mpsc::sync_channel::<Captured>(1);
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    KEYFRAME.store(true, Ordering::Relaxed);
    for counter in [&SENT, &BYTES, &ENCODE_US, &DROPPED] {
        counter.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
    std::thread::Builder::new()
        .name("screen-encode".into())
        .spawn(move || {
            let mut encoder = match Encoder::new(width, height, fps, kbps) {
                Ok(e) => e,
                Err(e) => return eprintln!("video    share: {e}"),
            };
            loop {
                if stop_rx.try_recv().is_ok() {
                    return;
                }
                let Captured(image, stamp) = match frames.recv_timeout(Duration::from_millis(200)) {
                    Ok(f) => f,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                };
                let began = Instant::now();
                let key = KEYFRAME.swap(false, Ordering::Relaxed);
                // SAFETY: a CVImageBuffer from ScreenCaptureKit is a CVPixelBuffer.
                let picture = unsafe { &*objc2_core_foundation::CFRetained::as_ptr(&image).as_ptr().cast::<objc2_core_video::CVPixelBuffer>() };
                match encoder.encode(picture, key) {
                    Ok(None) => {
                        DROPPED.fetch_add(1, Ordering::Relaxed);
                        if key {
                            KEYFRAME.store(true, Ordering::Relaxed);
                        }
                    }
                    Ok(Some(e)) => {
                        let head = Header {
                            keyframe: e.keyframe,
                            track: SCREEN_TRACK,
                            codec: Codec::H264 as u8,
                            frame: FRAME_NO.fetch_add(1, Ordering::Relaxed) as u16,
                            piece: 0,
                            pieces: 1,
                            layer: 0,
                            timestamp: stamp,
                        };
                        BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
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
                Some(Ok(capture)) => *RUNNING.lock().unwrap() = Some(Running { _capture: capture, stop: stop_tx }),
                Some(Err(e)) => eprintln!("video    share: {e}"),
                None => eprintln!("video    share: screen capture didn't start"),
            }
        })
        .ok();
}

/// Low-latency rate control drops frames rather than overshoot. 0.06 bits per pixel per frame kept
/// a fast pan drop-free at 120 and 240 fps (1080p240 dropped below 24 Mbps); at 60 fps it stays under 8 Mbps.
fn kbps_floor(width: u32, height: u32, fps: u32) -> u32 {
    (width as u64 * height as u64 * fps as u64 * 6 / 100 / 1000) as u32
}

pub fn stop() {
    if let Some(running) = RUNNING.lock().unwrap().take() {
        let _ = running.stop.try_send(());
    }
}

/// A viewer asked the SFU for a keyframe of our share; the next frame will be one.
pub fn keyframe_wanted() {
    KEYFRAME.store(true, Ordering::Relaxed);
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
                "sharing": RUNNING.lock().unwrap().is_some(),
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

#[cfg(test)]
mod tests {
    #[test]
    fn bitrate_floor_rises_past_60_fps_only() {
        assert!(super::kbps_floor(1920, 1080, 60) < 8000);
        assert_eq!(super::kbps_floor(1920, 1080, 120), 14929);
        assert_eq!(super::kbps_floor(1920, 1080, 240), 29859);
    }
}
