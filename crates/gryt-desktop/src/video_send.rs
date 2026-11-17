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

static SHARING: AtomicBool = AtomicBool::new(false);
static KEYFRAME: AtomicBool = AtomicBool::new(false);
static SENT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static WORK_US: AtomicU64 = AtomicU64::new(0);
static INFO: Mutex<Option<serde_json::Value>> = Mutex::new(None);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// Starts sharing `source`, replacing any share already running.
pub fn start(source: &crate::capture_sources::Source, fps: u32, height: u32, kbps: u32) {
    let source = source.clone();
    SHARING.store(false, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(150));
    for c in [&SENT, &BYTES, &WORK_US] {
        c.store(0, Ordering::Relaxed);
    }
    *STARTED.lock().unwrap() = Some(Instant::now());
    SHARING.store(true, Ordering::Relaxed);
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
}

/// A viewer asked the SFU for a keyframe of our share; the next frame will be one.
pub fn keyframe_wanted() {
    KEYFRAME.store(true, Ordering::Relaxed);
}

/// `share <fps> [height] [kbps] [source]`, `share stop`, `share stats`; source is an index into `capture_sources::list`.
pub fn verb(line: &str) -> serde_json::Value {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("stop") => {
            SHARING.store(false, Ordering::Relaxed);
            serde_json::json!({ "share": "stopped" })
        }
        Some("stats") | None => stats(),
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
            let source = words.next().and_then(|w| w.parse::<usize>().ok()).and_then(|i| crate::capture_sources::list().into_iter().nth(i));
            SHARING.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(150));
            for c in [&SENT, &BYTES, &WORK_US] {
                c.store(0, Ordering::Relaxed);
            }
            *STARTED.lock().unwrap() = Some(Instant::now());
            SHARING.store(true, Ordering::Relaxed);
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
    })
}

/// RGB in, BT.709 limited-range NV12 out, the same colours the receiving side expects.
const RGB_FULL: u32 = 0;
const YUV_709_LIMITED: u32 = 1 << 2 | 1 << 4;

fn share(fps: u32, height: u32, kbps: u32, source: Option<crate::capture_sources::Source>) -> Result<()> {
    let (device, _context) = video_device()?;
    let capture = match &source {
        Some(s) => Capture::of(&device, s, fps)?,
        None => Capture::primary(&device, fps)?,
    };
    let h = height.min(capture.height) & !1;
    let w = ((capture.width as u64 * h as u64 / capture.height.max(1) as u64) as u32) & !1;
    let video: ID3D11VideoDevice = device.cast()?;
    let video_context: ID3D11VideoContext = unsafe { device.GetImmediateContext()?.cast()? };
    let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
        InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        InputFrameRate: DXGI_RATIONAL { Numerator: fps, Denominator: 1 },
        InputWidth: capture.width,
        InputHeight: capture.height,
        OutputFrameRate: DXGI_RATIONAL { Numerator: fps, Denominator: 1 },
        OutputWidth: w,
        OutputHeight: h,
        Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    };
    let (enumerator, processor, nv12, out_view) = unsafe {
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
        let mut nv12 = None;
        device.CreateTexture2D(&desc, None, Some(&mut nv12))?;
        let nv12 = nv12.unwrap();
        let view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut out_view = None;
        video.CreateVideoProcessorOutputView(&nv12, &enumerator, &view_desc, Some(&mut out_view))?;
        (enumerator, processor, nv12, out_view.unwrap())
    };
    let mut encoder = Encoder::hardware_on(&device, w, h, fps, kbps * 1000)?
        .ok_or_else(|| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "no GPU encoder"))?;
    *INFO.lock().unwrap() = Some(serde_json::json!({
        "captured": [capture.width, capture.height],
        "sent": [w, h],
        "encoder": encoder.name,
    }));
    let interval = Duration::from_secs_f64(1.0 / fps.max(1) as f64);
    let (mut last, mut frame, epoch) = (None::<Instant>, 0u32, Instant::now());
    KEYFRAME.store(true, Ordering::Relaxed);
    while SHARING.load(Ordering::Relaxed) {
        let Some(texture) = capture.next(Duration::from_millis(100)) else { continue };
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
            let r = video_context.VideoProcessorBlt(&processor, &out_view, 0, &streams);
            let [mut stream] = streams;
            std::mem::ManuallyDrop::drop(&mut stream.pInputSurface);
            r?;
        }
        let keyframe = KEYFRAME.swap(false, Ordering::Relaxed);
        for e in encoder.encode_texture(&nv12, keyframe)? {
            let timestamp = (now.duration_since(epoch).as_micros() * 9 / 100) as u32;
            let head = Header {
                keyframe: e.keyframe,
                track: SCREEN_TRACK,
                codec: Codec::H264 as u8,
                frame: frame as u16,
                piece: 0,
                pieces: 1,
                layer: 0,
                timestamp,
            };
            frame = frame.wrapping_add(1);
            BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
            SENT.fetch_add(1, Ordering::Relaxed);
            crate::video_receive::send(head, e.data);
        }
        WORK_US.fetch_add(now.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
    Ok(())
}
