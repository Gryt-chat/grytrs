use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::video_rate::{AutoSize, MIN_BITRATE, RateControl, STATS_EVERY};
use gryt_core::video_wire::{Codec, Header};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, Result};

use crate::capture_sources::Source;
use crate::h264::Encoder;
use crate::screen_capture::{Capture, video_device};

pub const SCREEN_TRACK: u8 = 1;

static RUNNING: Mutex<Vec<(u8, Arc<AtomicBool>)>> = Mutex::new(Vec::new());
static KEYFRAMES: AtomicU64 = AtomicU64::new(0);
static FRAME_NOS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static SOUND: Mutex<(Option<u8>, Vec<(u32, u8)>)> = Mutex::new((None, Vec::new()));
static SENT: AtomicU64 = AtomicU64::new(0);
static AUDIO_OUT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static WORK_US: AtomicU64 = AtomicU64::new(0);
static ENCODE_US: AtomicU64 = AtomicU64::new(0);
static CONVERT_US: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static CAPTURED: AtomicU64 = AtomicU64::new(0);
static PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
static KEYS: AtomicU64 = AtomicU64::new(0);
static KEY_BYTES: AtomicU64 = AtomicU64::new(0);
static KEY_MAX: AtomicU64 = AtomicU64::new(0);
static KEY_ASKS: AtomicU64 = AtomicU64::new(0);
static INFO: Mutex<Option<serde_json::Value>> = Mutex::new(None);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static HEVC_OK: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static CODEC: [AtomicU8; 64] = [const { AtomicU8::new(Codec::H264 as u8) }; 64];
static VIEWER_LOSS: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_DELAY: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_HEARD: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static VIEWER_RATE: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
pub static UNWATCHED: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
// A still screen gives nothing new, so a viewer who asks for a keyframe gets the last picture again after this long.
const STILL_FOR: Duration = Duration::from_millis(250);
const HEVC_AFTER: Duration = Duration::from_secs(2);

pub fn tracks() -> Vec<u8> {
    RUNNING.lock().unwrap().iter().map(|(t, _)| *t).collect()
}

fn take_keyframe(track: u8) -> bool {
    KEYFRAMES.fetch_and(!(1 << track), Ordering::Relaxed) & (1 << track) != 0
}

pub fn start_on(track: u8, source: &Source, fps: u32, height: u32, kbps: u32) {
    PATTERN.store(false, Ordering::Relaxed);
    launch(track.clamp(1, 63), Some(source.clone()), fps, height, kbps);
}

fn launch(track: u8, source: Option<Source>, fps: u32, height: u32, kbps: u32) {
    if stop_quietly(track) {
        std::thread::sleep(Duration::from_millis(150));
    }
    let running = Arc::new(AtomicBool::new(true));
    {
        let mut all = RUNNING.lock().unwrap();
        if all.is_empty() {
            for c in [&SENT, &BYTES, &WORK_US, &ENCODE_US, &CONVERT_US, &SKIPPED, &CAPTURED, &KEYS, &KEY_BYTES, &KEY_MAX, &KEY_ASKS] {
                c.store(0, Ordering::Relaxed);
            }
            *STARTED.lock().unwrap() = Some(Instant::now());
        }
        all.push((track, running.clone()));
    }
    std::thread::Builder::new()
        .name("screen-share".into())
        .spawn(move || {
            let (mut height, mut carry) = (height, None);
            loop {
                match share(track, &running, fps, height, kbps, source.clone(), carry.take()) {
                    Ok(Some(adapt)) if running.load(Ordering::Relaxed) => {
                        println!("share    track {track}: now {}p", adapt.auto.height());
                        height = adapt.auto.height();
                        carry = Some(adapt);
                    }
                    Ok(_) => break,
                    Err(e) => {
                        eprintln!("share    track {track}: {e}");
                        *INFO.lock().unwrap() = Some(serde_json::json!({ "track": track, "error": e.to_string() }));
                        break;
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
            RUNNING.lock().unwrap().retain(|(_, r)| !Arc::ptr_eq(r, &running));
        })
        .ok();
}

fn stop_quietly(track: u8) -> bool {
    let mut all = RUNNING.lock().unwrap();
    let Some(at) = all.iter().position(|(t, _)| *t == track) else { return false };
    all.remove(at).1.store(false, Ordering::Relaxed);
    HEVC_OK[track as usize].store(false, Ordering::Relaxed);
    crate::share_health::clear(track);
    true
}

pub fn demanded(track: u8, watchers: u8, demand: &gryt_core::video_wire::Demand) {
    let t = track as usize;
    if t >= 64 {
        return;
    }
    VIEWER_LOSS[t].fetch_max(demand.loss, Ordering::Relaxed);
    VIEWER_DELAY[t].fetch_max(demand.delay, Ordering::Relaxed);
    if demand.rate > 0 {
        let _ = VIEWER_RATE[t].try_update(Ordering::Relaxed, Ordering::Relaxed, |r| Some(if r == 0 { demand.rate } else { r.min(demand.rate) }));
    }
    VIEWER_HEARD[t].store(true, Ordering::Relaxed);
    UNWATCHED[t].store(watchers == 0, Ordering::Relaxed);
}

pub fn viewer_report(track: u8) -> Option<(f64, f64, f64)> {
    let t = track as usize;
    let loss = VIEWER_LOSS[t].swap(0, Ordering::Relaxed) as f64 / 255.0;
    let delay = VIEWER_DELAY[t].swap(0, Ordering::Relaxed) as f64 * 4.0;
    let rate = VIEWER_RATE[t].swap(0, Ordering::Relaxed) as f64 * 1000.0;
    VIEWER_HEARD[t].swap(false, Ordering::Relaxed).then_some((loss, delay, rate))
}

struct Adapt {
    rate: RateControl,
    auto: AutoSize,
    epoch: Instant,
    read: Instant,
    fps: u32,
    chosen: u32,
    kbps: u32,
    sent: u64,
    resize: bool,
}

impl Adapt {
    fn new(track: u8, kbps: u32, fps: u32, height: u32) -> Adapt {
        crate::share_health::note(track, kbps, kbps, 0.0);
        let now = Instant::now();
        let rate = RateControl::new(kbps as f64 * 1000.0, MIN_BITRATE, kbps as f64 * 1000.0);
        Adapt { rate, auto: AutoSize::new(height, kbps as f64 * 1000.0), epoch: now, read: now, fps, chosen: kbps, kbps, sent: 0, resize: false }
    }

    fn due(&mut self, track: u8, sent: u64, own: &mut gryt_core::video_rate::SenderDelay) -> Option<u32> {
        let now = Instant::now();
        if now.duration_since(self.read) < STATS_EVERY && !VIEWER_HEARD[track as usize].load(Ordering::Relaxed) {
            return None;
        }
        self.read = now;
        let own_ms = own.take_ms();
        let reported = viewer_report(track);
        let viewer = reported.map(|(loss, delay, rate)| (loss, (delay - own_ms).max(0.0), rate));
        let at = now.duration_since(self.epoch).as_secs_f64() * 1000.0;
        let want = (self.rate.update(at, sent, viewer) / 1000.0) as u32;
        if let Some((loss, delay, _)) = reported.filter(|_| want * 10 < self.kbps * 9) {
            println!("share    track {track}: cut to {want} kbps at {:.1} s, loss {:.0}%, delay {delay:.0} ms ({own_ms:.0} ms of it here)", at / 1000.0, loss * 100.0);
        }
        self.resize |= self.auto.update(at, f64::from(want) * 1000.0, self.rate.sent, self.fps).is_some();
        crate::share_health::lowered(track, if self.auto.lowered() { self.auto.height() } else { 0 });
        crate::share_health::note(track, want, self.chosen, viewer.map_or(0.0, |v| v.0));
        (want != self.kbps).then_some(want)
    }
}

pub fn codecs(track: u8, decodes: u8) {
    if let Some(ok) = HEVC_OK.get(track as usize) {
        ok.store(decodes & gryt_core::video_wire::DECODES_HEVC != 0, Ordering::Relaxed);
    }
}

fn codec_of(track: u8) -> &'static str {
    if CODEC[track as usize].load(Ordering::Relaxed) == Codec::Hevc as u8 { "hevc" } else { "h264" }
}

pub fn stop() {
    for (track, running) in RUNNING.lock().unwrap().drain(..) {
        running.store(false, Ordering::Relaxed);
        HEVC_OK[track as usize].store(false, Ordering::Relaxed);
    }
    crate::voice::command("share off".into());
}

pub fn stop_track(track: u8) {
    stop_quietly(track);
}

pub fn keyframe_wanted_on(track: u8) {
    if track < 64 {
        KEY_ASKS.fetch_add(1, Ordering::Relaxed);
        KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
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
    let Source::Window { hwnd, .. } = source else { return None };
    let mut pid = 0u32;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(windows::Win32::Foundation::HWND(*hwnd as *mut _), Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

pub fn is_own(source: &Source) -> bool {
    pid_of(source) == Some(std::process::id())
}

fn sound(source: Option<&Source>) {
    let own = std::process::id();
    let line = match source {
        _ if PATTERN.load(Ordering::Relaxed) => None,
        None | Some(Source::Monitor { .. }) => Some(format!("share exclude {own}")),
        Some(window) => pid_of(window).filter(|p| *p != own).map(|p| format!("share include {p}")),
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
    crate::video_receive::send(head, opus.to_vec());
    AUDIO_OUT.fetch_add(1, Ordering::Relaxed);
}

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
        Some("lose") => {
            let pct: f64 = words.next().and_then(|w| w.parse().ok()).unwrap_or(0.0);
            crate::video_receive::set_drop(pct);
            serde_json::json!({ "dropping": pct })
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
            let track = words.next().and_then(|w| w.parse::<u8>().ok()).unwrap_or(SCREEN_TRACK).clamp(1, 63);
            PATTERN.store(pick == Some("pattern"), Ordering::Relaxed);
            let source = pick.and_then(|w| w.parse::<usize>().ok()).and_then(|i| crate::capture_sources::list().into_iter().nth(i));
            launch(track, source.clone(), fps, height, kbps);
            sound_tracks(Some(track), source.as_ref().and_then(pid_of).map(|p| vec![(p, track)]).unwrap_or_default());
            sound(source.as_ref());
            serde_json::json!({ "share": { "track": track, "fps": fps, "height": height, "kbps": kbps } })
        }
    }
}

fn stats() -> serde_json::Value {
    let secs = STARTED.lock().unwrap().map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    let n = SENT.load(Ordering::Relaxed);
    serde_json::json!({
        "sharing": !tracks().is_empty(),
        "tracks": tracks(),
        "audioOut": AUDIO_OUT.load(Ordering::Relaxed),
        "audioIn": crate::video_receive::SHARE_AUDIO_IN.load(Ordering::Relaxed),
        "info": INFO.lock().unwrap().clone(),
        "inbound": crate::video_receive::inbound(),
        "codecs": serde_json::Value::Object(tracks().into_iter().map(|t| (t.to_string(), serde_json::json!(codec_of(t)))).collect()),
        "sendingKbps": serde_json::Value::Object(tracks().into_iter().map(|t| (t.to_string(), serde_json::json!(crate::share_health::sending(t)))).collect()),
        "viewerLoss": serde_json::Value::Object(tracks().into_iter().map(|t| (t.to_string(), serde_json::json!(crate::share_health::strain(t).map(|s| s.loss)))).collect()),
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

const RGB_FULL: u32 = 0;
const YUV_709_LIMITED: u32 = 1 << 2 | 1 << 4;

static PATTERN: AtomicBool = AtomicBool::new(false);

enum Frames {
    Capture(Capture),
    Pattern(Pattern),
}

impl Frames {
    fn size(&self) -> (u32, u32) {
        match self {
            Frames::Capture(c) => (c.width, c.height),
            Frames::Pattern(p) => (p.width, p.height),
        }
    }

    fn next(&mut self, wait: Duration) -> Option<ID3D11Texture2D> {
        match self {
            Frames::Capture(c) => c.next(wait),
            Frames::Pattern(p) => p.next(),
        }
    }
}

const STAMP_CELLS: i32 = 34;
const STAMP_CELL: i32 = 40;

struct Pattern {
    width: u32,
    height: u32,
    context: ID3D11DeviceContext1,
    ring: Vec<(ID3D11Texture2D, ID3D11RenderTargetView)>,
    n: u64,
    interval: Duration,
    due: Instant,
}

impl Pattern {
    fn new(device: &ID3D11Device, fps: u32, height: u32) -> Result<Pattern> {
        let height = height.clamp(360, 2160) & !1;
        let width = (height * 16 / 9) & !1;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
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
            Ok(Pattern { width, height, context, ring, n: 0, interval: Duration::from_secs_f64(1.0 / fps.max(1) as f64), due: Instant::now() })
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
                let x = (i * 397 + n * (3 + i % 7) * 4).rem_euclid(self.width as i32 - 160);
                let y = (i * 211 + n * (2 + i % 5) * 3).rem_euclid(self.height as i32 - 120);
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

const RING: usize = 6;

const MAX_IN_FLIGHT: usize = 3;

struct Gpu<T>(T);
unsafe impl<T> Send for Gpu<T> {}

pub(crate) struct FineTimer;

impl FineTimer {
    pub(crate) fn new() -> FineTimer {
        use windows::Win32::System::Threading::*;
        // Windows 11 drops a hidden window's timer request unless the process opts out like this.
        let keep = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, StateMask: 0 };
        // SAFETY: plain calls on this process with a struct that outlives them; the period is undone in drop.
        unsafe {
            let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &keep as *const _ as *const _, std::mem::size_of_val(&keep) as u32);
            windows::Win32::Media::timeBeginPeriod(1);
        }
        FineTimer
    }
}

impl Drop for FineTimer {
    fn drop(&mut self) {
        // SAFETY: matches the call in new.
        unsafe { windows::Win32::Media::timeEndPeriod(1) };
    }
}

fn share(track: u8, running: &AtomicBool, fps: u32, height: u32, kbps: u32, source: Option<Source>, carry: Option<Adapt>) -> Result<Option<Adapt>> {
    // The pacer spreads pieces across a frame; at the default 15.6 ms tick viewers read the gaps as loss.
    let _fine = FineTimer::new();
    // Its own device: AMF on the tiles' shared device crashed the next share's ResizeBuffers in the AMD driver.
    let (device, context) = video_device()?;
    let mut capture = match &source {
        _ if PATTERN.load(Ordering::Relaxed) => Frames::Pattern(Pattern::new(&device, fps, height)?),
        Some(s) => Frames::Capture(Capture::of(&device, s, fps)?),
        None => Frames::Capture(Capture::primary(&device, fps)?),
    };
    let (cw, ch) = capture.size();
    let h = height.min(ch) & !1;
    let w = ((cw as u64 * h as u64 / ch.max(1) as u64) as u32) & !1;
    let kbps = crate::screen_share_settings::send_kbps(kbps, w, h, fps);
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
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
            ..Default::default()
        };
        let view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
        };
        let mut ring = Vec::new();
        for _ in 0..RING {
            let mut nv12 = None;
            if device.CreateTexture2D(&desc, None, Some(&mut nv12)).is_err() {
                device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MiscFlags: 0, ..desc }, None, Some(&mut nv12))?;
            }
            let nv12 = nv12.unwrap();
            let mut view = None;
            video.CreateVideoProcessorOutputView(&nv12, &enumerator, &view_desc, Some(&mut view))?;
            ring.push((nv12, view.unwrap()));
        }
        (enumerator, processor, ring)
    };
    let previews: Vec<ID3D11Texture2D> = crate::video_presenter::device()
        .and_then(|shown| {
            ring.iter()
                .map(|(t, _)| unsafe {
                    let mut opened: Option<ID3D11Texture2D> = None;
                    shown.OpenSharedResource(t.cast::<windows::Win32::Graphics::Dxgi::IDXGIResource>()?.GetSharedHandle()?, &mut opened)?;
                    opened.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
                })
                .collect()
        })
        .unwrap_or_default();
    let (to_encoder, frames) = std::sync::mpsc::sync_channel::<(usize, Instant, u32)>(1);
    let job = Gpu((device.clone(), ring.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>()));
    let captured = (cw, ch);
    let encoder = std::thread::Builder::new()
        .name("screen-encode".into())
        .spawn(move || -> Result<Option<Adapt>> {
            let Gpu((device, textures)) = job;
            CODEC[track as usize].store(Codec::H264 as u8, Ordering::Relaxed);
            let mut adapt = carry.unwrap_or_else(|| Adapt::new(track, kbps, fps, h));
            adapt.resize = false;
            let sent = std::cell::Cell::new(adapt.sent);
            let own = std::cell::RefCell::new(gryt_core::video_rate::SenderDelay::default());
            let ship = |e: crate::h264::Encoded, arrived: Instant, stamp: u32| {
                let frame = FRAME_NOS[track as usize].fetch_add(1, Ordering::Relaxed) as u16;
                let codec = CODEC[track as usize].load(Ordering::Relaxed);
                let head = Header {
                    keyframe: e.keyframe,
                    track,
                    codec,
                    frame,
                    piece: 0,
                    pieces: 1,
                    layer: 0,
                    timestamp: stamp,
                };
                BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                sent.set(sent.get() + e.data.len() as u64);
                if e.keyframe {
                    KEYS.fetch_add(1, Ordering::Relaxed);
                    KEY_BYTES.fetch_add(e.data.len() as u64, Ordering::Relaxed);
                    KEY_MAX.fetch_max(e.data.len() as u64, Ordering::Relaxed);
                }
                SENT.fetch_add(1, Ordering::Relaxed);
                crate::video_receive::send(head, e.data);
                WORK_US.fetch_add(arrived.elapsed().as_micros() as u64, Ordering::Relaxed);
                own.borrow_mut().frame(arrived.elapsed(), Instant::now());
            };
            let amf = match std::env::var("GRYT_ENCODER").as_deref() {
                Ok("mft") => None,
                _ => crate::amf::AmfEncoder::new(&device, w, h, fps, adapt.kbps * 1000, false).unwrap_or_else(|e| {
                    eprintln!("video    AMF unavailable, using Media Foundation: {e}");
                    None
                }),
            };
            if let Some(mut amf) = amf {
                *INFO.lock().unwrap() = Some(serde_json::json!({ "captured": [captured.0, captured.1], "sent": [w, h], "encoder": "AMF" }));
                let mut waiting: std::collections::VecDeque<(Instant, Instant, u32)> = Default::default();
                let automatic = crate::screen_share_settings::automatic_codec();
                let (mut hevc, mut hevc_failed, mut hevc_since) = (false, false, None::<Instant>);
                loop {
                    hevc_since = HEVC_OK[track as usize].load(Ordering::Relaxed).then(|| hevc_since.unwrap_or_else(Instant::now));
                    let want = automatic && !hevc_failed && hevc_since.is_some_and(|t| t.elapsed() >= HEVC_AFTER);
                    if want != hevc && amf.in_flight() == 0 {
                        match crate::amf::AmfEncoder::new(&device, w, h, fps, adapt.kbps * 1000, want) {
                            Ok(Some(next)) => {
                                (amf, hevc) = (next, want);
                                CODEC[track as usize].store(if hevc { Codec::Hevc } else { Codec::H264 } as u8, Ordering::Relaxed);
                                KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
                            }
                            Ok(None) | Err(_) if want => hevc_failed = true,
                            Ok(None) => return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "AMF went away")),
                            Err(e) => return Err(e),
                        }
                    }
                    if let Some(kbps) = adapt.due(track, sent.get(), &mut own.borrow_mut())
                        && amf.set_bitrate(kbps * 1000).is_ok()
                    {
                        adapt.kbps = kbps;
                    }
                    if adapt.resize {
                        adapt.sent = sent.get();
                        return Ok(Some(adapt));
                    }
                    let got = if amf.in_flight() < MAX_IN_FLIGHT && want == hevc {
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
                        let keyframe = take_keyframe(track);
                        if amf.submit(&textures[slot], keyframe)? {
                            waiting.push_back((arrived, Instant::now(), stamp));
                        } else {
                            KEYFRAMES.fetch_or((keyframe as u64) << track, Ordering::Relaxed);
                            SKIPPED.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    for e in amf.poll()? {
                        let Some((arrived, submitted, stamp)) = waiting.pop_front() else { continue };
                        ENCODE_US.fetch_add(submitted.elapsed().as_micros() as u64, Ordering::Relaxed);
                        ship(e, arrived, stamp);
                    }
                }
                return Ok(None);
            }
            let mut encoder = Encoder::hardware_on(&device, w, h, fps, adapt.kbps * 1000)?
                .ok_or_else(|| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "no GPU encoder"))?;
            *INFO.lock().unwrap() = Some(serde_json::json!({ "captured": [captured.0, captured.1], "sent": [w, h], "encoder": encoder.name }));
            while let Ok((slot, arrived, stamp)) = frames.recv() {
                if let Some(kbps) = adapt.due(track, sent.get(), &mut own.borrow_mut())
                    && encoder.set_bitrate(kbps * 1000).is_ok()
                {
                    adapt.kbps = kbps;
                }
                if adapt.resize {
                    adapt.sent = sent.get();
                    return Ok(Some(adapt));
                }
                let keyframe = take_keyframe(track);
                let started = Instant::now();
                let out = encoder.encode_texture(&textures[slot], keyframe)?;
                ENCODE_US.fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);
                for e in out {
                    ship(e, arrived, stamp);
                }
            }
            Ok(None)
        })
        .map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))?;
    let (mut pace, mut slot) = (gryt_core::video_rate::FramePace::new(fps), 0usize);
    // The sender's own tile shows the frame it is about to encode, so it never decodes its own stream.
    let mut own = (!previews.is_empty()).then(|| crate::video_presenter::Presenter::new(crate::video_receive::underlay_of(crate::video_receive::OWN_SENDER, track)).ok()).flatten();
    KEYFRAMES.fetch_or(1 << track, Ordering::Relaxed);
    let mut last: Option<(usize, Instant)> = None;
    while running.load(Ordering::Relaxed) && !encoder.is_finished() {
        let texture = capture.next(Duration::from_millis(100));
        if PAUSED_UNTIL.lock().unwrap().is_some_and(|u| Instant::now() < u) {
            continue;
        }
        let Some(texture) = texture else {
            if let Some((still, _)) = last.filter(|(_, at)| at.elapsed() >= STILL_FOR && KEYFRAMES.load(Ordering::Relaxed) & 1 << track != 0)
                && to_encoder.try_send((still, Instant::now(), crate::video_receive::server_now_us())).is_ok()
            {
                (last, slot) = (Some((still, Instant::now())), (still + 1) % RING);
            }
            continue;
        };
        CAPTURED.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        if !pace.take(now) {
            continue;
        }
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
        if let Some(p) = own.as_mut() {
            unsafe { context.Flush() };
            let _ = p.show(&crate::h264::Picture::Gpu(crate::h264::Texture { texture: previews[slot].clone(), slice: 0, width: w, height: h }));
        }
        CONVERT_US.fetch_add(now.elapsed().as_micros() as u64, Ordering::Relaxed);
        last = Some((slot, now));
        match to_encoder.try_send((slot, now, crate::video_receive::server_now_us())) {
            Ok(()) => slot = (slot + 1) % RING,
            Err(_) => {
                SKIPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    drop(to_encoder);
    match encoder.join() {
        Ok(r) => r,
        Err(_) => Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "the encoder thread panicked")),
    }
}
