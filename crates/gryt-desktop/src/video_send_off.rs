use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

pub const SCREEN_TRACK: u8 = 1;

static VIEWER_LOSS: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_DELAY: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
static VIEWER_HEARD: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];
static VIEWER_RATE: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
pub static UNWATCHED: [AtomicBool; 64] = [const { AtomicBool::new(false) }; 64];

pub fn keyframe_wanted_on(_: u8) {}

pub fn demanded(track: u8, watchers: u8, demand: &gryt_core::video_wire::Demand) {
    let t = track as usize;
    if t >= 64 {
        return;
    }
    VIEWER_LOSS[t].fetch_max(demand.loss, Ordering::Relaxed);
    VIEWER_DELAY[t].fetch_max(demand.delay, Ordering::Relaxed);
    if demand.rate > 0 {
        let _ = VIEWER_RATE[t].fetch_update(Ordering::Relaxed, Ordering::Relaxed, |r| Some(if r == 0 { demand.rate } else { r.min(demand.rate) }));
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

pub fn codecs(_: u8, _: u8) {}

pub fn verb(_: &str) -> serde_json::Value {
    serde_json::json!({ "error": "sharing is not available on this platform yet" })
}
