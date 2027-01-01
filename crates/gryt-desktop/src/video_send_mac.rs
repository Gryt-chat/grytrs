use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::video_wire::{Codec, Header};

use crate::capture_sources::{Source, list, wait};
use gryt_core::video_rate::{AutoSize, MIN_BITRATE, RateControl, STATS_EVERY};

use crate::h264::Encoder;

pub const SCREEN_TRACK: u8 = 1;

// Two frames in VideoToolbox at once took 1080p from 219 to 257 fps; deeper added nothing.
const IN_FLIGHT: usize = 2;
static KEYFRAMES: AtomicU64 = AtomicU64::new(0);
static FRAME_NOS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static SOUND: Mutex<(Option<u8>, Vec<(u32, u8)>)> = Mutex::new((None, Vec::new()));
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static AUDIO_OUT: AtomicU64 = AtomicU64::new(0);
static TARGET_KBPS: Mutex<u32> = Mutex::new(0);
static VIEWER_LOSS: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_DELAY: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_HEARD: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static VIEWER_RATE: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
pub static UNWATCHED: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static HEVC_OK: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static CODEC: [AtomicU8; 64] = [const { AtomicU8::new(Codec::H264 as u8) }; 64];
const HEVC_AFTER: Duration = Duration::from_secs(2);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

struct Running {
    _capture: Box<dyn gpui::ScreenCaptureStream>,
    stop: std::sync::mpsc::SyncSender<()>,
}
// SAFETY: the capture stream is only dropped, which stops it; ScreenCaptureKit allows that from any thread.
unsafe impl Send for Running {}

static RUNNING: Mutex<Vec<(u8, Running)>> = Mutex::new(Vec::new());

// A still screen gives nothing new, so a viewer who asks for a keyframe gets the last picture again after this long.
const STILL_FOR: Duration = Duration::from_millis(250);

fn take_keyframe(track: u8) -> bool {
    KEYFRAMES.fetch_and(!(1 << track), Ordering::Relaxed) & (1 << track) != 0
}

pub fn tracks() -> Vec<u8> {
    RUNNING.lock().unwrap().iter().map(|(t, _)| *t).collect()
}

pub(crate) struct Captured(pub objc2_core_foundation::CFRetained<objc2_core_video::CVImageBuffer>, pub u32);
// SAFETY: a CVImageBuffer is a CoreFoundation object, safe to retain, release and read from any thread.
unsafe impl Send for Captured {}

struct Starting<T>(T);
// SAFETY: as Running; the stream inside is only stored or dropped.
unsafe impl<T> Send for Starting<T> {}

pub fn start(source: &Source, fps: u32, height: u32, kbps: u32) {
    stop();
    start_on(SCREEN_TRACK, source, fps, height, kbps);
    sound_tracks(Some(SCREEN_TRACK), pid_of(source).map(|p| vec![(p, SCREEN_TRACK)]).unwrap_or_default());
    sound(source);
}

pub fn start_on(track: u8, source: &Source, fps: u32, height: u32, kbps: u32) {
    let track = track.clamp(1, 63);
    stop_track(track);
    let (dw, dh) = source.pixels();
    let height = height.min(dh) & !1;
    let width = ((dw as u64 * height as u64 / dh.max(1) as u64) as u32 & !1).max(2);
    let kbps = crate::screen_share_settings::send_kbps(kbps, width, height, fps);
    *TARGET_KBPS.lock().unwrap() = kbps;
    let (frames_in, frames) = std::sync::mpsc::sync_channel::<Captured>(1);
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    UNWATCHED[track as usize].store(false, Ordering::Relaxed);
    if RUNNING.lock().unwrap().is_empty() {
        reset_stats();
    }
    std::thread::Builder::new().name("screen-encode".into()).spawn(move || encode(track, width, height, fps, kbps, frames, stop_rx)).ok();
    let settings = gpui_macos::CaptureSettings { width, height, fps, pixel_format: u32::from_be_bytes(*b"420v"), shows_cursor: true };
    let ready = gpui_macos::capture(
        source.target(),
        settings,
        Box::new(move |frame| {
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

pub(crate) fn reset_stats() {
    for counter in [&SENT, &BYTES, &ENCODE_US, &DROPPED] {
        counter.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
}

pub(crate) fn encode(track: u8, width: u32, height: u32, fps: u32, kbps: u32, frames: std::sync::mpsc::Receiver<Captured>, stop_rx: std::sync::mpsc::Receiver<()>) {
    let mut encoder = match Encoder::new(width, height, fps, kbps) {
        Ok(e) => e,
        Err(e) => return eprintln!("video    share: {e}"),
    };
    let mut rate = RateControl::new(kbps as f64 * 1000.0, MIN_BITRATE, kbps as f64 * 1000.0);
    let mut auto = AutoSize::new(height, kbps as f64 * 1000.0);
    let (mut size, mut resize) = ((width, height), None::<u32>);
    let (mut set_kbps, mut sent, epoch) = (kbps, 0u64, Instant::now());
    let (mut read, mut paused, mut last) = (epoch, false, None);
    let mut submitted = std::collections::VecDeque::new();
    let automatic = crate::screen_share_settings::automatic_codec();
    let (mut codec, mut hevc_failed, mut hevc_since) = (Codec::H264, false, None::<Instant>);
    CODEC[track as usize].store(codec as u8, Ordering::Relaxed);
    loop {
        if stop_rx.try_recv().is_ok() {
            return;
        }
        hevc_since = HEVC_OK[track as usize].load(Ordering::Relaxed).then(|| hevc_since.unwrap_or_else(Instant::now));
        let settled = hevc_since.is_some_and(|t| t.elapsed() >= HEVC_AFTER);
        let want = if automatic && settled && !hevc_failed { Codec::Hevc } else { Codec::H264 };
        let full = encoder.in_flight() >= IN_FLIGHT || ((want != codec || resize.is_some()) && encoder.in_flight() > 0);
        for done in encoder.take(full.then_some(Duration::from_millis(100))) {
            if let Some(at) = submitted.pop_front() {
                ENCODE_US.fetch_add(Instant::elapsed(&at).as_micros() as u64, Ordering::Relaxed);
            }
            match done.out {
                Ok(None) => {
                    DROPPED.fetch_add(1, Ordering::Relaxed);
                    if done.asked_key {
                        KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                    }
                }
                Ok(Some(e)) => {
                    let head = Header {
                        keyframe: e.keyframe,
                        track,
                        codec: codec as u8,
                        frame: FRAME_NOS[track as usize].fetch_add(1, Ordering::Relaxed) as u16,
                        piece: 0,
                        pieces: 1,
                        layer: 0,
                        timestamp: done.stamp,
                    };
                    BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                    sent += e.data.len() as u64;
                    SENT.fetch_add(1, Ordering::Relaxed);
                    crate::video_receive::send(head, e.data);
                }
                Err(e) => eprintln!("video    share: {e}"),
            }
        }
        if want != codec || resize.is_some() {
            if encoder.in_flight() > 0 {
                continue;
            }
            // VideoToolbox scales a captured frame that doesn't match the session's size, so the capture keeps running as it is.
            let (w, h) = resize.take().map_or(size, |h| (((u64::from(width) * u64::from(h) / u64::from(height)) as u32 & !1).max(2), h));
            let made = if want == Codec::Hevc { Encoder::hevc(w, h, fps, set_kbps) } else { Encoder::new(w, h, fps, set_kbps) };
            match made {
                Ok(e) => {
                    (encoder, codec, size) = (e, want, (w, h));
                    CODEC[track as usize].store(codec as u8, Ordering::Relaxed);
                    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                }
                Err(e) if want == Codec::Hevc => {
                    eprintln!("video    share: HEVC: {e}");
                    hevc_failed = true;
                }
                Err(e) => {
                    eprintln!("video    share: {e}");
                    return stop_track(track);
                }
            }
        }
        let wait = Duration::from_millis(if encoder.in_flight() > 0 { 2 } else { 200 });
        let Captured(image, stamp) = match frames.recv_timeout(wait) {
            Ok(f) => f,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => match last.take() {
                Some((image, at)) if KEYFRAMES.load(Ordering::Relaxed) & 1 << track != 0 && Instant::elapsed(&at) >= STILL_FOR => Captured(image, crate::video_receive::server_now_us()),
                other => {
                    last = other;
                    continue;
                }
            },
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        };
        last = Some((image.clone(), Instant::now()));
        if UNWATCHED[track as usize].load(Ordering::Relaxed) {
            paused = true;
            continue;
        }
        if std::mem::take(&mut paused) {
            KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
        }
        let began = Instant::now();
        if began.duration_since(read) >= STATS_EVERY || VIEWER_HEARD[track as usize].load(Ordering::Relaxed) {
            let viewer = viewer_report(track);
            let at = began.duration_since(epoch).as_secs_f64() * 1000.0;
            let want = (rate.update(at, sent, viewer) / 1000.0) as u32;
            if let Some(h) = auto.update(at, f64::from(want) * 1000.0, rate.sent, fps) {
                println!("share    track {track}: now {h}p");
                resize = Some(h);
            }
            crate::share_health::lowered(track, if auto.lowered() { auto.height() } else { 0 });
            crate::share_health::note(track, want, kbps, viewer.map_or(0.0, |v| v.0));
            if want != set_kbps && encoder.set_kbps(want).is_ok() {
                set_kbps = want;
                *TARGET_KBPS.lock().unwrap() = want;
            }
            read = began;
        }
        let key = take_keyframe(track);
        // SAFETY: a CVImageBuffer from ScreenCaptureKit is a CVPixelBuffer.
        let picture = unsafe { &*objc2_core_foundation::CFRetained::as_ptr(&image).as_ptr().cast::<objc2_core_video::CVPixelBuffer>() };
        match encoder.submit(picture, key, stamp) {
            Ok(()) => submitted.push_back(began),
            Err(e) => {
                eprintln!("video    share: {e}");
                if key {
                    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                }
            }
        }
    }
}

pub fn stop() {
    for (track, running) in RUNNING.lock().unwrap().drain(..) {
        HEVC_OK[track as usize].store(false, Ordering::Relaxed);
        crate::share_health::clear(track);
        let _ = running.stop.try_send(());
    }
    crate::voice::command("share off".into());
}

pub(crate) fn codec_of(track: u8) -> &'static str {
    if CODEC[track as usize].load(Ordering::Relaxed) == Codec::Hevc as u8 { "hevc" } else { "h264" }
}

pub fn stop_track(track: u8) {
    let mut running = RUNNING.lock().unwrap();
    if let Some(at) = running.iter().position(|(t, _)| *t == track) {
        HEVC_OK[track as usize].store(false, Ordering::Relaxed);
        crate::share_health::clear(track);
        let _ = running.remove(at).1.stop.try_send(());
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

fn window_pid(window: u32) -> Option<u32> {
    // SAFETY: CoreGraphics' window list for one window, read as the CFArray of CFDictionary it is and released here.
    unsafe {
        let list = CGWindowListCopyWindowInfo(1 << 3, window);
        if list.is_null() {
            return None;
        }
        let mut pid: i32 = 0;
        if CFArrayGetCount(list) > 0 {
            let number = CFDictionaryGetValue(CFArrayGetValueAtIndex(list, 0), kCGWindowOwnerPID);
            if !number.is_null() {
                CFNumberGetValue(number, 3, (&mut pid as *mut i32).cast());
            }
        }
        CFRelease(list);
        u32::try_from(pid).ok().filter(|p| *p != 0)
    }
}

pub fn sound_tracks(untagged: Option<u8>, by_pid: Vec<(u32, u8)>) {
    *SOUND.lock().unwrap() = (untagged, by_pid);
}

fn route(pid: Option<u32>) -> Option<u8> {
    let sound = SOUND.lock().unwrap();
    match pid {
        Some(pid) => sound.1.iter().find(|(p, _)| *p == pid).map(|(_, t)| *t),
        None => sound.0,
    }
}

pub fn pid_of(source: &Source) -> Option<u32> {
    match source {
        Source::Monitor { .. } => None,
        Source::Window { id, .. } => window_pid(*id),
    }
}

pub fn is_own(source: &Source) -> bool {
    matches!(source, Source::Window { id, .. } if window_pid(*id) == Some(std::process::id()))
}

fn sound(source: &Source) {
    let own = std::process::id();
    let line = match source {
        Source::Monitor { .. } => Some(format!("share exclude {own}")),
        Source::Window { id, .. } => window_pid(*id).filter(|p| *p != own).map(|p| format!("share include {p}")),
    };
    crate::voice::command(line.unwrap_or_else(|| "share off".into()));
}

pub fn share_audio(seq: u16, opus: &[u8], pid: Option<u32>) {
    let Some(track) = route(pid) else { return };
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

pub fn codecs(track: u8, decodes: u8) {
    if let Some(ok) = HEVC_OK.get(track as usize) {
        ok.store(decodes & gryt_core::video_wire::DECODES_HEVC != 0, Ordering::Relaxed);
    }
}

pub fn demanded(track: u8, watchers: u8, demand: &gryt_core::video_wire::Demand) {
    if let (Some(loss), Some(delay), Some(heard)) = (VIEWER_LOSS.get(track as usize), VIEWER_DELAY.get(track as usize), VIEWER_HEARD.get(track as usize)) {
        loss.fetch_max(demand.loss, Ordering::Relaxed);
        delay.fetch_max(demand.delay, Ordering::Relaxed);
        if demand.rate > 0 {
            let _ = VIEWER_RATE[track as usize].try_update(Ordering::Relaxed, Ordering::Relaxed, |r| Some(if r == 0 { demand.rate } else { r.min(demand.rate) }));
        }
        heard.store(true, Ordering::Relaxed);
        UNWATCHED[track as usize].store(watchers == 0, Ordering::Relaxed);
    }
}

pub fn viewer_report(track: u8) -> Option<(f64, f64, f64)> {
    let t = track as usize;
    let loss = VIEWER_LOSS[t].swap(0, Ordering::Relaxed) as f64 / 255.0;
    let delay = VIEWER_DELAY[t].swap(0, Ordering::Relaxed) as f64 * 4.0;
    let rate = VIEWER_RATE[t].swap(0, Ordering::Relaxed) as f64 * 1000.0;
    VIEWER_HEARD[t].swap(false, Ordering::Relaxed).then_some((loss, delay, rate))
}

pub fn keyframe_wanted_on(track: u8) {
    if track < 64 {
        KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    }
}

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
                "codecs": serde_json::Value::Object(tracks().into_iter().map(|t| (t.to_string(), serde_json::json!(codec_of(t)))).collect()),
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
    use super::*;

    #[test]
    fn a_still_screen_is_sent_again_to_a_viewer_who_asks() {
        const TRACK: u8 = 61;
        let image = crate::h264::picture(320, 180, true, |_| {}).unwrap();
        // SAFETY: a CVPixelBuffer is a CVImageBuffer, and the cast keeps the one retain.
        let image = unsafe { objc2_core_foundation::CFRetained::from_raw(objc2_core_foundation::CFRetained::into_raw(image).cast()) };
        let (frames, taken) = std::sync::mpsc::sync_channel(1);
        let (_stop, stopped) = std::sync::mpsc::sync_channel(1);
        frames.send(Captured(image, 0)).unwrap();
        let sender = std::thread::spawn(move || encode(TRACK, 320, 180, 30, 1000, taken, stopped));
        let sent = || FRAME_NOS[TRACK as usize].load(Ordering::Relaxed);
        let reaches = |n| (0..100).any(|_| sent() == n || (std::thread::sleep(Duration::from_millis(50)), false).1);
        assert!(reaches(1), "the first picture goes out");
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(sent(), 1, "nobody asked, so nothing more is sent");
        keyframe_wanted_on(TRACK);
        assert!(reaches(2), "a viewer who asks gets the picture again");
        drop(frames);
        sender.join().unwrap();
    }
}
