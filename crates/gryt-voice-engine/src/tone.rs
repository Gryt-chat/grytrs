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
    let thread = std::thread::spawn(move || run(engine, mic, period, flag));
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
