//! How long each frame's `render` takes and how far apart frames start, for the debug socket.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static REFRESH_US: AtomicU64 = AtomicU64::new(0);
static BUILDS: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
static SAMPLES: Mutex<VecDeque<(f32, f32)>> = Mutex::new(VecDeque::new());
const KEEP: usize = 2000;

/// Times the render it lives in, from creation to drop.
pub struct Timed(Instant);

impl Timed {
    pub fn start() -> Timed {
        Timed(Instant::now())
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        leave(self.0);
    }
}

fn leave(start: Instant) {
    let render = start.elapsed().as_secs_f32() * 1000.0;
    let gap = LAST.lock().unwrap().replace(start).map(|l| start.duration_since(l).as_secs_f32() * 1000.0);
    if let Some(gap) = gap {
        let mut s = SAMPLES.lock().unwrap();
        if s.len() == KEEP {
            s.pop_front();
        }
        s.push_back((gap, render));
    }
}

/// What the window's display says its refresh interval is, the maximum on a variable-rate one.
pub fn display(interval: Option<Duration>) {
    REFRESH_US.store(interval.map_or(0, |d| d.as_micros() as u64), Ordering::Relaxed);
}

/// Drawn last in the root: render start to here is the whole frame's layout, prepaint and most of paint.
pub fn painted() -> impl gpui::IntoElement {
    use gpui::Styled;
    gpui::canvas(|_, _, _| {}, |_, _, _, _| {
        let Some(start) = *LAST.lock().unwrap() else { return };
        let mut b = BUILDS.lock().unwrap();
        if b.len() == KEEP {
            b.pop_front();
        }
        b.push_back(start.elapsed().as_secs_f32() * 1000.0);
    })
    .absolute()
    .size_0()
}

pub fn reset() {
    SAMPLES.lock().unwrap().clear();
    BUILDS.lock().unwrap().clear();
    *LAST.lock().unwrap() = None;
}

fn pct(mut v: Vec<f32>, p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * p) as usize]
}

/// Gaps between frames and render times, in ms: median, 95th percentile and worst.
pub fn summary() -> serde_json::Value {
    let s = SAMPLES.lock().unwrap();
    let gaps: Vec<f32> = s.iter().map(|x| x.0).collect();
    let renders: Vec<f32> = s.iter().map(|x| x.1).collect();
    let builds: Vec<f32> = BUILDS.lock().unwrap().iter().copied().collect();
    serde_json::json!({
        "frames": s.len(),
        "fps": if gaps.is_empty() { 0.0 } else { 1000.0 / pct(gaps.clone(), 0.5) },
        "displayHz": match REFRESH_US.load(Ordering::Relaxed) { 0 => 0.0, us => 1e6 / us as f32 },
        "gap": [pct(gaps.clone(), 0.5), pct(gaps.clone(), 0.95), pct(gaps, 1.0)],
        "render": [pct(renders.clone(), 0.5), pct(renders.clone(), 0.95), pct(renders, 1.0)],
        "build": [pct(builds.clone(), 0.5), pct(builds.clone(), 0.95), pct(builds, 1.0)],
    })
}
