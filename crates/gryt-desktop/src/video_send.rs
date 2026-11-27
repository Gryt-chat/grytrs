//! Sharing the screen: capture, conversion and encoding all stay on the GPU, and only the encoded frame
//! comes back to the CPU, to go out through the call's video session. Driven by `share` on the debug socket.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gryt_core::video_wire::{Codec, Header};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, Result};

use crate::h264::Encoder;
use crate::screen_capture::{Capture, video_device};

/// A screen share goes out on track 1; 0 is left for a camera.
pub const SCREEN_TRACK: u8 = 1;
/// One window at a time here, on track 1.
pub const MULTI: bool = false;

pub fn start_on(track: u8, source: &crate::capture_sources::Source, fps: u32, height: u32, kbps: u32, _sound: bool) {
    if track == SCREEN_TRACK {
        start(source, fps, height, kbps);
    }
}

/// Viewers' demands; this encoder keeps the bitrate it started with for now.
pub fn demanded(_: u8, _: u8, _: &gryt_core::video_wire::Demand) {}

pub fn stop_track(track: u8) {
    if track == SCREEN_TRACK {
        stop();
    }
}

pub fn keyframe_wanted_on(track: u8) {
    if track == SCREEN_TRACK {
        keyframe_wanted();
    }
}

pub fn sound_to(track: u8, source: &crate::capture_sources::Source) {
    if track == SCREEN_TRACK {
        sound(Some(source));
    }
}

pub fn sound_off() {
    crate::voice::command("share off".into());
}

/// The source list leaves our own windows out here.
pub fn is_own(_: &crate::capture_sources::Source) -> bool {
    false
}

static SHARING: AtomicBool = AtomicBool::new(false);
static KEYFRAME: AtomicBool = AtomicBool::new(false);
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static WORK_US: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static CONVERT_US: AtomicU64 = AtomicU64::new(0);
/// Frames captured while the encoder was still busy with two others, skipped rather than queued.
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static CAPTURED: AtomicU64 = AtomicU64::new(0);
static PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Kept across shares: a viewer drops frame numbers at or behind the last it showed.
static FRAME_NO: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static KEYS: AtomicU64 = AtomicU64::new(0);
static KEY_BYTES: AtomicU64 = AtomicU64::new(0);
static KEY_MAX: AtomicU64 = AtomicU64::new(0);
static KEY_ASKS: AtomicU64 = AtomicU64::new(0);
static INFO: Mutex<Option<serde_json::Value>> = Mutex::new(None);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// Starts sharing `source`, replacing any share already running.
pub fn start(source: &crate::capture_sources::Source, fps: u32, height: u32, kbps: u32) {
    PATTERN.store(false, Ordering::Relaxed);
    let source = source.clone();
    SHARING.store(false, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(150));
    for c in [&SENT, &BYTES, &WORK_US, &ENCODE_US, &CONVERT_US, &SKIPPED, &CAPTURED, &KEYS, &KEY_BYTES, &KEY_MAX, &KEY_ASKS] {
        c.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
    SHARING.store(true, Ordering::Relaxed);
    sound(Some(&source));
    std::thread::Builder::new()
        .name("screen-share".into())
        .spawn(move || {
            if let Err(e) = share(fps, height, kbps, Some(source)) {
                eprintln!("share    {e}");
                *INFO.lock().unwrap() = Some(serde_json::json!({ "error": e.to_string() }));
            }
            SHARING.store(false, Ordering::Relaxed);
        })
        .ok();
}

pub fn stop() {
    SHARING.store(false, Ordering::Relaxed);
    crate::voice::command("share off".into());
}

/// `screenAudio`: everything but Gryt for a screen, the window's own app for a window, and nothing for one of
/// ours or the test pattern. Our process tree takes in the voice helper, so nobody's voice goes out again.
fn sound(source: Option<&crate::capture_sources::Source>) {
    use crate::capture_sources::Source;
    let own = std::process::id();
    let line = match source {
        _ if PATTERN.load(Ordering::Relaxed) => None,
        None | Some(Source::Monitor { .. }) => Some(format!("share exclude {own}")),
        Some(Source::Window { hwnd, .. }) => {
            let mut pid = 0u32;
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(windows::Win32::Foundation::HWND(*hwnd as *mut _), Some(&mut pid)) };
            (pid != 0 && pid != own).then(|| format!("share include {pid}"))
        }
    };
    crate::voice::command(line.unwrap_or_else(|| "share off".into()));
}

/// A frame of the share's sound from the voice helper, on the screen track's audio twin.
pub fn share_audio(seq: u16, opus: &[u8]) {
    if !SHARING.load(Ordering::Relaxed) || opus.len() > gryt_core::video_wire::MAX_PIECE {
        return;
    }
    let head = Header {
        keyframe: true,
        track: SCREEN_TRACK | gryt_core::video_wire::AUDIO_TRACK,
        codec: Codec::Opus as u8,
        frame: seq,
        piece: 0,
        pieces: 1,
        layer: 0,
        timestamp: crate::video_receive::server_now_us(),
    };
    crate::video_receive::send(head, opus.to_vec());
}

/// A viewer asked the SFU for a keyframe of our share; the next frame will be one.
pub fn keyframe_wanted() {
    KEY_ASKS.fetch_add(1, Ordering::Relaxed);
    KEYFRAME.store(true, Ordering::Relaxed);
}

/// `share <fps> [height] [kbps] [source]`, `share stop`, `share stats`; source is an index into `capture_sources::list`.
pub fn verb(line: &str) -> serde_json::Value {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("stop") => {
            stop();
            serde_json::json!({ "share": "stopped" })
        }
        Some("stats") | None => stats(),
        Some("pause") => {
            let secs: f64 = words.next().and_then(|w| w.parse().ok()).unwrap_or(5.0);
            *PAUSED_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs_f64(secs));
            serde_json::json!({ "paused": secs })
        }
        Some("sources") => serde_json::json!(crate::capture_sources::list().iter().enumerate().map(|(i, s)| s.label(i)).collect::<Vec<_>>()),
        Some("thumb") => {
            let i: usize = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
            let Some(source) = crate::capture_sources::list().into_iter().nth(i) else { return serde_json::json!({ "error": "no such source" }) };
            let started = Instant::now();
            let got = video_device().ok().and_then(|(d, c)| crate::capture_sources::thumbnail(&d, &c, &source, 320));
            serde_json::json!({ "size": got.map(|(w, h, b)| (w, h, b.len())), "ms": started.elapsed().as_millis() as u64 })
        }
        Some(fps) => {
            let fps: u32 = fps.parse().unwrap_or(60);
            let height: u32 = words.next().and_then(|w| w.parse().ok()).unwrap_or(1080);
            let kbps: u32 = words.next().and_then(|w| w.parse().ok()).unwrap_or(8000);
            let pick = words.next();
            PATTERN.store(pick == Some("pattern"), Ordering::Relaxed);
            let source = pick.and_then(|w| w.parse::<usize>().ok()).and_then(|i| crate::capture_sources::list().into_iter().nth(i));
            SHARING.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(150));
            for c in [&SENT, &BYTES, &WORK_US] {
                c.store(0, Ordering::Relaxed);
            }
            *STARTED.lock().unwrap() = Some(Instant::now());
            SHARING.store(true, Ordering::Relaxed);
            sound(source.as_ref());
            std::thread::Builder::new()
                .name("screen-share".into())
                .spawn(move || {
                    if let Err(e) = share(fps, height, kbps, source) {
                        eprintln!("share    {e}");
                        *INFO.lock().unwrap() = Some(serde_json::json!({ "error": e.to_string() }));
                    }
                    SHARING.store(false, Ordering::Relaxed);
                })
                .ok();
            serde_json::json!({ "share": { "fps": fps, "height": height, "kbps": kbps } })
        }
    }
}

fn stats() -> serde_json::Value {
    let secs = STARTED.lock().unwrap().map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    let n = SENT.load(Ordering::Relaxed);
    serde_json::json!({
        "sharing": SHARING.load(Ordering::Relaxed),
        "info": INFO.lock().unwrap().clone(),
        "seconds": secs,
        "frames": n,
        "fps": if secs > 0.0 { n as f64 / secs } else { 0.0 },
        "kbps": if secs > 0.0 { BYTES.load(Ordering::Relaxed) as f64 * 8.0 / secs / 1000.0 } else { 0.0 },
        "msPerFrame": if n > 0 { WORK_US.load(Ordering::Relaxed) as f64 / n as f64 / 1000.0 } else { 0.0 },
        "encodeMs": if n > 0 { ENCODE_US.load(Ordering::Relaxed) as f64 / n as f64 / 1000.0 } else { 0.0 },
        "convertMs": if n > 0 { CONVERT_US.load(Ordering::Relaxed) as f64 / n as f64 / 1000.0 } else { 0.0 },
        "skipped": SKIPPED.load(Ordering::Relaxed),
        "framesIn": CAPTURED.load(Ordering::Relaxed),
        "keyframes": KEYS.load(Ordering::Relaxed),
        "keyframeBytes": KEY_BYTES.load(Ordering::Relaxed),
        "keyframeMax": KEY_MAX.load(Ordering::Relaxed),
        "keyframeAsks": KEY_ASKS.load(Ordering::Relaxed),
    })
}

/// RGB in, BT.709 limited-range NV12 out, the same colours the receiving side expects.
const RGB_FULL: u32 = 0;
const YUV_709_LIMITED: u32 = 1 << 2 | 1 << 4;

/// `share <fps> <height> <kbps> pattern`: a test card drawn on the GPU at `fps`, for measuring without a game.
static PATTERN: AtomicBool = AtomicBool::new(false);

enum Frames {
    Capture(Capture),
    Pattern(Pattern),
}

impl Frames {
    fn size(&self) -> (u32, u32) {
        match self {
            Frames::Capture(c) => (c.width, c.height),
            Frames::Pattern(_) => (PATTERN_W, PATTERN_H),
        }
    }

    fn next(&mut self, wait: Duration) -> Option<ID3D11Texture2D> {
        match self {
            Frames::Capture(c) => c.next(wait),
            Frames::Pattern(p) => p.next(),
        }
    }
}

const PATTERN_W: u32 = 1920;
/// The pattern's clock, along the top edge in 40 px cells: white, then the low 32 bits of the PC's Unix time
/// in microseconds, most significant first, then black.
const STAMP_CELLS: i32 = 34;
const STAMP_CELL: i32 = 40;
const PATTERN_H: u32 = 1080;

/// Blocks of colour that move every frame, so each frame has something for the encoder to code.
struct Pattern {
    context: ID3D11DeviceContext1,
    ring: Vec<(ID3D11Texture2D, ID3D11RenderTargetView)>,
    n: u64,
    interval: Duration,
    due: Instant,
}

impl Pattern {
    fn new(device: &ID3D11Device, fps: u32) -> Result<Pattern> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: PATTERN_W,
            Height: PATTERN_H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32 | D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let mut ring = Vec::new();
        unsafe {
            for _ in 0..2 {
                let mut t = None;
                device.CreateTexture2D(&desc, None, Some(&mut t))?;
                let t = t.unwrap();
                let mut v = None;
                device.CreateRenderTargetView(&t, None, Some(&mut v))?;
                ring.push((t, v.unwrap()));
            }
            let context: ID3D11DeviceContext1 = device.GetImmediateContext()?.cast()?;
            Ok(Pattern { context, ring, n: 0, interval: Duration::from_secs_f64(1.0 / fps.max(1) as f64), due: Instant::now() })
        }
    }

    fn next(&mut self) -> Option<ID3D11Texture2D> {
        let now = Instant::now();
        if self.due > now {
            std::thread::sleep(self.due - now);
        }
        self.due = self.due.max(now - self.interval) + self.interval;
        self.n += 1;
        let (texture, view) = &self.ring[(self.n % 2) as usize];
        let n = self.n as i32;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u32);
        unsafe {
            self.context.ClearRenderTargetView(view, &[0.1, 0.1, 0.12, 1.0]);
            for i in 0..48i32 {
                let x = (i * 397 + n * (3 + i % 7) * 4).rem_euclid(PATTERN_W as i32 - 160);
                let y = (i * 211 + n * (2 + i % 5) * 3).rem_euclid(PATTERN_H as i32 - 120);
                let c = (i * 37 + n) as f32;
                let colour = [(c * 0.013).sin().abs(), (c * 0.021).cos().abs(), ((i as f32) * 0.3).sin().abs(), 1.0];
                let rect = windows::Win32::Foundation::RECT { left: x, top: y, right: x + 160, bottom: y + 120 };
                self.context.ClearView(view, &colour, Some(&[rect]));
            }
            for cell in 0..STAMP_CELLS {
                let on = match cell {
                    0 => true,
                    c if c == STAMP_CELLS - 1 => false,
                    c => stamp >> (32 - c) & 1 == 1,
                };
                let v = if on { 1.0 } else { 0.0 };
                let x = cell * STAMP_CELL;
                let rect = windows::Win32::Foundation::RECT { left: x, top: 0, right: x + STAMP_CELL, bottom: STAMP_CELL };
                self.context.ClearView(view, &[v, v, v, 1.0], Some(&[rect]));
            }
        }
        Some(texture.clone())
    }
}

/// NV12 textures between capture and the encoder: up to MAX_IN_FLIGHT in AMF, one queued, one being written.
const RING: usize = 6;

/// Frames AMF may hold at once. With one queued and one being written, that's five of the ring's six.
const MAX_IN_FLIGHT: usize = 3;

/// D3D11 objects handed to the encoder thread; the device is multithread-protected.
struct Gpu<T>(T);
unsafe impl<T> Send for Gpu<T> {}

fn share(fps: u32, height: u32, kbps: u32, source: Option<crate::capture_sources::Source>) -> Result<()> {
    let (device, _context) = video_device()?;
    let mut capture = match &source {
        _ if PATTERN.load(Ordering::Relaxed) => Frames::Pattern(Pattern::new(&device, fps)?),
        Some(s) => Frames::Capture(Capture::of(&device, s, fps)?),
        None => Frames::Capture(Capture::primary(&device, fps)?),
    };
    let (cw, ch) = capture.size();
    let h = height.min(ch) & !1;
    let w = ((cw as u64 * h as u64 / ch.max(1) as u64) as u32) & !1;
    let kbps = kbps.max(gryt_core::stream_quality::share_kbps_floor(w, h, fps));
    let video: ID3D11VideoDevice = device.cast()?;
    let video_context: ID3D11VideoContext = unsafe { device.GetImmediateContext()?.cast()? };
    let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputFrameRate: DXGI_RATIONAL { Numerator: fps, Denominator: 1 },
        InputWidth: cw,
        InputHeight: ch,
        OutputFrameRate: DXGI_RATIONAL { Numerator: fps, Denominator: 1 },
        OutputWidth: w,
        OutputHeight: h,
        Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    };
    let (enumerator, processor, ring) = unsafe {
        let enumerator = video.CreateVideoProcessorEnumerator(&content)?;
        let processor = video.CreateVideoProcessor(&enumerator, 0)?;
        video_context.VideoProcessorSetStreamColorSpace(&processor, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: RGB_FULL });
        video_context.VideoProcessorSetOutputColorSpace(&processor, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: YUV_709_LIMITED });
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32 | D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut ring = Vec::new();
        for _ in 0..RING {
            let mut nv12 = None;
            device.CreateTexture2D(&desc, None, Some(&mut nv12))?;
            let nv12 = nv12.unwrap();
            let mut view = None;
            video.CreateVideoProcessorOutputView(&nv12, &enumerator, &view_desc, Some(&mut view))?;
            ring.push((nv12, view.unwrap()));
        }
        (enumerator, processor, ring)
    };
    // The encoder works on one texture while the next is captured and converted into another.
    let (to_encoder, frames) = std::sync::mpsc::sync_channel::<(usize, Instant, u32)>(1);
    let job = Gpu((device.clone(), ring.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>()));
    let captured = (cw, ch);
    let encoder = std::thread::Builder::new()
        .name("screen-encode".into())
        .spawn(move || -> Result<()> {
            let Gpu((device, textures)) = job;
            let ship = |e: crate::h264::Encoded, arrived: Instant, stamp: u32| {
                let frame = FRAME_NO.fetch_add(1, Ordering::Relaxed) as u16;
                crate::video_receive::show_own(SCREEN_TRACK, e.keyframe, frame, stamp, &e.data);
                let head = Header {
                    keyframe: e.keyframe,
                    track: SCREEN_TRACK,
                    codec: Codec::H264 as u8,
                    frame,
                    piece: 0,
                    pieces: 1,
                    layer: 0,
                    timestamp: stamp,
                };
                BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                if e.keyframe {
                    KEYS.fetch_add(1, Ordering::Relaxed);
                    KEY_BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                    KEY_MAX.fetch_max(e.data.len() as u64, Ordering::Relaxed);
                }
                SENT.fetch_add(1, Ordering::Relaxed);
                crate::video_receive::send(head, e.data);
                WORK_US.fetch_add(arrived.elapsed().as_micros() as u64, Ordering::Relaxed);
            };
            let amf = match std::env::var("GRYT_ENCODER").as_deref() {
                Ok("mft") => None,
                _ => crate::amf::AmfEncoder::new(&device, w, h, fps, kbps * 1000).unwrap_or_else(|e| {
                    eprintln!("video    AMF unavailable, using Media Foundation: {e}");
                    None
                }),
            };
            if let Some(mut amf) = amf {
                *INFO.lock().unwrap() = Some(serde_json::json!({ "captured": [captured.0, captured.1], "sent": [w, h], "encoder": "AMF" }));
                let mut waiting: std::collections::VecDeque<(Instant, Instant, u32)> = Default::default();
                loop {
                    let got = if amf.in_flight() < MAX_IN_FLIGHT {
                        match frames.recv_timeout(Duration::from_micros(500)) {
                            Ok(f) => Some(f),
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        std::thread::sleep(Duration::from_micros(200));
                        None
                    };
                    if let Some((slot, arrived, stamp)) = got {
                        let keyframe = KEYFRAME.swap(false, Ordering::Relaxed);
                        if amf.submit(&textures[slot], keyframe)? {
                            waiting.push_back((arrived, Instant::now(), stamp));
                        } else {
                            KEYFRAME.fetch_or(keyframe, Ordering::Relaxed);
                            SKIPPED.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    for e in amf.poll()? {
                        let Some((arrived, submitted, stamp)) = waiting.pop_front() else { continue };
                        ENCODE_US.fetch_add(submitted.elapsed().as_micros() as u64, Ordering::Relaxed);
                        ship(e, arrived, stamp);
                    }
                }
                return Ok(());
            }
            let mut encoder = Encoder::hardware_on(&device, w, h, fps, kbps * 1000)?
                .ok_or_else(|| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "no GPU encoder"))?;
            *INFO.lock().unwrap() = Some(serde_json::json!({ "captured": [captured.0, captured.1], "sent": [w, h], "encoder": encoder.name }));
            while let Ok((slot, arrived, stamp)) = frames.recv() {
                let keyframe = KEYFRAME.swap(false, Ordering::Relaxed);
                let started = Instant::now();
                let out = encoder.encode_texture(&textures[slot], keyframe)?;
                ENCODE_US.fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);
                for e in out {
                    ship(e, arrived, stamp);
                }
            }
            Ok(())
        })
        .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))?;
    let interval = Duration::from_secs_f64(1.0 / fps.max(1) as f64);
    let (mut last, mut slot) = (None::<Instant>, 0usize);
    KEYFRAME.store(true, Ordering::Relaxed);
    while SHARING.load(Ordering::Relaxed) && !encoder.is_finished() {
        let Some(texture) = capture.next(Duration::from_millis(100)) else { continue };
        if PAUSED_UNTIL.lock().unwrap().is_some_and(|u| Instant::now() < u) {
            continue;
        }
        CAPTURED.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        if last.is_some_and(|l| now.duration_since(l) < interval.mul_f64(0.9)) {
            continue;
        }
        last = Some(now);
        unsafe {
            let in_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
            };
            let mut in_view = None;
            video.CreateVideoProcessorInputView(&texture, &enumerator, &in_desc, Some(&mut in_view))?;
            let stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(in_view),
                ..Default::default()
            };
            let streams = [stream];
            let r = video_context.VideoProcessorBlt(&processor, &ring[slot].1, 0, &streams);
            let [mut stream] = streams;
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            r?;
        }
        CONVERT_US.fetch_add(now.elapsed().as_micros() as u64, Ordering::Relaxed);
        match to_encoder.try_send((slot, now, crate::video_receive::server_now_us())) {
            Ok(()) => slot = (slot + 1) % RING,
            Err(_) => {
                SKIPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    drop(to_encoder);
    match encoder.join() {
        Ok(r) => r?,
        Err(_) => return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "the encoder thread panicked")),
    }
    Ok(())
}
