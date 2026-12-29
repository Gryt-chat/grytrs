use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn gv_engine_capture(engine: *mut c_void, input: *const f32, frames: usize, channels: c_int);
    fn gv_engine_render(engine: *mut c_void, out: *mut f32, frames: usize);
}

static HEARD: Mutex<Option<HashMap<String, f32>>> = Mutex::new(None);

pub fn heard(mic: &str) -> Option<f32> {
    HEARD.lock().unwrap().as_ref()?.get(mic).copied()
}

#[derive(Clone, Debug, Default)]
pub struct Probe {
    pub latency_ms: Vec<f64>,
    pub windows: u32,
    pub drops: u32,
    pub longest_drop: u32,
    pub max_rms: f32,
    pub envelope: Vec<f32>,
    pub longest_at: usize,
}

static PROBES: Mutex<Option<HashMap<String, Probe>>> = Mutex::new(None);
static ONSETS: Mutex<Option<HashMap<String, Vec<Instant>>>> = Mutex::new(None);

pub fn probe(mic: &str) -> Option<Probe> {
    PROBES.lock().unwrap().as_ref()?.get(mic).cloned()
}

const BURST: usize = 19_200;
const CYCLE: usize = 24_000;
const LOUD: f32 = 0.05;
const SLICE: usize = 120;

// "probe:<hz>" sends 400 ms bursts of a sine with 100 ms gaps, and times what comes back against the other probes' bursts.
fn run_probe(engine: EnginePtr, mic: String, period: usize, stop: Arc<AtomicBool>) {
    let hz: f64 = mic.strip_prefix("probe:").and_then(|h| h.parse().ok()).unwrap_or(440.0);
    let (mut input, mut out) = (vec![0f32; period], vec![0f32; period * 2]);
    let (mut phase, mut sent, mut quiet, mut since_onset, mut run) = (0f64, 0usize, 0u32, None::<usize>, 0u32);
    let in_burst = BURST / SLICE - 16;
    let start = Instant::now();
    let mut ticks = 0u64;
    while !stop.load(Ordering::Relaxed) {
        if sent % CYCLE == 0 {
            ONSETS.lock().unwrap().get_or_insert_default().entry(mic.clone()).or_default().push(Instant::now());
        }
        for s in input.iter_mut() {
            *s = if sent % CYCLE < BURST { (0.25 * phase.sin()) as f32 } else { 0.0 };
            phase += 2.0 * std::f64::consts::PI * hz / 48000.0;
            sent += 1;
        }
        let e = &engine;
        unsafe {
            gv_engine_capture(e.0, input.as_ptr(), period, 1);
            gv_engine_render(e.0, out.as_mut_ptr(), period);
        }
        let now = Instant::now();
        let mut probes = PROBES.lock().unwrap();
        let p = probes.get_or_insert_default().entry(mic.clone()).or_default();
        for (k, slice) in out.chunks(SLICE * 2).enumerate() {
            let rms = (slice.iter().step_by(2).map(|v| v * v).sum::<f32>() / (slice.len() / 2) as f32).sqrt();
            let at = now + Duration::from_secs_f64((k * SLICE) as f64 / 48000.0);
            p.max_rms = p.max_rms.max(rms);
            if p.envelope.len() < 40000 {
                p.envelope.push(rms);
            }
            if rms > LOUD && quiet >= 16 {
                let onsets = ONSETS.lock().unwrap();
                let theirs = onsets.as_ref().into_iter().flat_map(|m| m.iter()).filter(|(k, _)| **k != mic).flat_map(|(_, v)| v.iter()).filter(|t| **t <= at).max().copied();
                if let Some(t) = theirs {
                    p.latency_ms.push(at.duration_since(t).as_secs_f64() * 1000.0);
                }
                since_onset = Some(0);
            }
            quiet = if rms > LOUD { 0 } else { quiet + 1 };
            if let Some(n) = since_onset.as_mut() {
                *n += 1;
                if *n > 8 && *n <= 8 + in_burst {
                    p.windows += 1;
                    if rms < LOUD {
                        p.drops += 1;
                        run += 1;
                        if run > p.longest_drop {
                            p.longest_drop = run;
                            p.longest_at = p.envelope.len();
                        }
                    } else {
                        run = 0;
                    }
                } else if *n > 8 + in_burst {
                    since_onset = None;
                    run = 0;
                }
            }
        }
        drop(probes);
        ticks += 1;
        let next = start + Duration::from_secs_f64(ticks as f64 * period as f64 / 48000.0);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

pub struct Device {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct EnginePtr(*mut c_void);
// SAFETY: the engine outlives the device; gv_voice stops the device before it frees the engine.
unsafe impl Send for EnginePtr {}

fn run(engine: EnginePtr, mic: String, period: usize, stop: Arc<AtomicBool>) {
    let hz: f64 = mic.strip_prefix("tone:").and_then(|h| h.parse().ok()).unwrap_or(0.0);
    let (mut input, mut out) = (vec![0f32; period], vec![0f32; period * 2]);
    let (mut phase, mut sign, mut crossings, mut frames) = (0f64, 0i8, 0u32, 0usize);
    let start = Instant::now();
    let mut ticks = 0u64;
    while !stop.load(Ordering::Relaxed) {
        for s in input.iter_mut() {
            *s = (0.25 * phase.sin()) as f32;
            phase += 2.0 * std::f64::consts::PI * hz / 48000.0;
        }
        let e = &engine;
        unsafe {
            gv_engine_capture(e.0, input.as_ptr(), period, 1);
            gv_engine_render(e.0, out.as_mut_ptr(), period);
        }
        for left in out.iter().step_by(2) {
            let now = if *left > 0.02 { 1 } else if *left < -0.02 { -1 } else { sign };
            crossings += u32::from(sign != 0 && now != sign);
            sign = now;
        }
        frames += period;
        if frames >= 48000 {
            let hz = crossings as f32 * 48000.0 / frames as f32 / 2.0;
            HEARD.lock().unwrap().get_or_insert_default().insert(mic.clone(), hz);
            (crossings, frames) = (0, 0);
        }
        ticks += 1;
        let next = start + Duration::from_secs_f64(ticks as f64 * period as f64 / 48000.0);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gv_device_start(engine: *mut c_void, capture: *const c_char, _playback: *const c_char, period: c_uint, _tap: *const c_void, _user: *mut c_void) -> *mut Device {
    let mic = if capture.is_null() { String::new() } else { unsafe { CStr::from_ptr(capture) }.to_string_lossy().into_owned() };
    let period = if period == 0 { 960 } else { period.min(4096) as usize };
    let stop = Arc::new(AtomicBool::new(false));
    let (engine, flag) = (EnginePtr(engine), stop.clone());
    let thread = if mic.starts_with("probe:") {
        std::thread::spawn(move || run_probe(engine, mic, period, flag))
    } else {
        std::thread::spawn(move || run(engine, mic, period, flag))
    };
    Box::into_raw(Box::new(Device { stop, thread: Some(thread) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn gv_device_list(each: extern "C" fn(*mut c_void, c_int, *const c_char), user: *mut c_void) -> c_int {
    each(user, 1, c"Test tone".as_ptr());
    each(user, 0, c"Test sink".as_ptr());
    2
}

#[unsafe(no_mangle)]
pub extern "C" fn gv_device_stop(d: *mut Device) {
    if d.is_null() {
        return;
    }
    let mut d = unsafe { Box::from_raw(d) };
    d.stop.store(true, Ordering::Relaxed);
    if let Some(t) = d.thread.take() {
        let _ = t.join();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gv_device_mic_channels(_d: *const Device) -> c_int {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn gv_device_delay_ms(_d: *const Device, capture: *mut f32, playback: *mut f32) {
    // SAFETY: voice.c passes pointers to two floats it owns.
    unsafe {
        *capture = 0.0;
        *playback = 0.0;
    }
}
