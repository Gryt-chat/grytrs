use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};
use std::time::Duration;

use gryt_core::shared_input::Quality;
use gryt_core::video_wire::Demand;

pub struct Control {
    keyframe: AtomicBool,
    heard: AtomicBool,
    unwatched: AtomicBool,
    loss: AtomicU8,
    delay: AtomicU8,
    rate: AtomicU32,
    stopped: AtomicBool,
}

impl Default for Control {
    fn default() -> Self {
        Control { keyframe: AtomicBool::new(true), heard: AtomicBool::new(false), unwatched: AtomicBool::new(false), loss: AtomicU8::new(0), delay: AtomicU8::new(0), rate: AtomicU32::new(0), stopped: AtomicBool::new(false) }
    }
}

impl Control {
    pub fn want_keyframe(&self) {
        self.keyframe.store(true, Relaxed);
    }

    pub fn keyframe_wanted(&self) -> bool {
        self.keyframe.load(Relaxed)
    }

    pub fn take_keyframe(&self) -> bool {
        self.keyframe.swap(false, Relaxed)
    }

    pub fn demanded(&self, watchers: u8, demand: &Demand) {
        self.loss.fetch_max(demand.loss, Relaxed);
        self.delay.fetch_max(demand.delay, Relaxed);
        if demand.rate > 0 {
            let _ = self.rate.try_update(Relaxed, Relaxed, |r| Some(if r == 0 { demand.rate } else { r.min(demand.rate) }));
        }
        self.heard.store(true, Relaxed);
        self.unwatched.store(watchers == 0, Relaxed);
    }

    pub fn unwatched(&self) -> bool {
        self.unwatched.load(Relaxed)
    }

    pub fn heard(&self) -> bool {
        self.heard.load(Relaxed)
    }

    pub fn report(&self) -> Option<(f64, f64, f64)> {
        let loss = f64::from(self.loss.swap(0, Relaxed)) / 255.0;
        let delay = f64::from(self.delay.swap(0, Relaxed)) * 4.0;
        let rate = f64::from(self.rate.swap(0, Relaxed)) * 1000.0;
        self.heard.swap(false, Relaxed).then_some((loss, delay, rate))
    }

    pub fn stop(&self) {
        self.stopped.store(true, Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Relaxed)
    }
}

// Text has to stay readable, so a slow connection gets fewer pictures before it gets blurrier ones.
pub const LEAST_BITRATE: f64 = 1_500_000.0;

// What someone picked in the menu, for as long as this browser is open.
static QUALITY: AtomicU8 = AtomicU8::new(0);

pub fn set_quality(q: Quality) {
    QUALITY.store(q as u8, Relaxed);
}

pub fn quality() -> Quality {
    Quality::from_byte(QUALITY.load(Relaxed)).unwrap_or_default()
}

const SHARP_FPS: u32 = 12;

// What the last second was like, for the debug panel of whoever is in the browser. Times are in tenths of a millisecond.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Figures {
    pub drawn: u32,
    pub sent: u32,
    pub late: u32,
    pub kbps: u32,
    pub want: u32,
    pub encode: u32,
    pub ready: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub gpu: bool,
}

static FIGURES: std::sync::Mutex<Figures> = std::sync::Mutex::new(Figures { drawn: 0, sent: 0, late: 0, kbps: 0, want: 0, encode: 0, ready: 0, width: 0, height: 0, fps: 0, gpu: false });

impl Figures {
    pub fn of(before: &crate::Stats, now: &crate::Stats, secs: f64) -> Figures {
        let rate = |a: u64, b: u64| (b.saturating_sub(a) as f64 / secs.max(0.001)).round() as u32;
        let sent = now.sent.saturating_sub(before.sent).max(1);
        let each = |a: u64, b: u64| (b.saturating_sub(a) / sent / 100) as u32;
        Figures {
            drawn: rate(before.drawn, now.drawn),
            sent: rate(before.sent, now.sent),
            late: rate(before.skipped, now.skipped),
            kbps: rate(before.bytes, now.bytes) / 125,
            encode: each(before.encode_us, now.encode_us),
            ready: each(before.drawn_to_sent_us, now.drawn_to_sent_us),
            ..Default::default()
        }
    }

    pub fn list(self) -> [u32; 11] {
        [self.drawn, self.sent, self.late, self.kbps, self.want, self.encode, self.ready, self.width, self.height, self.fps, u32::from(self.gpu)]
    }
}

pub fn set_figures(f: Figures) {
    *FIGURES.lock().unwrap() = f;
}

pub fn figures() -> Figures {
    *FIGURES.lock().unwrap()
}

pub fn paced(kbps: u32, fps: u32, pixels: u32, quality: Quality) -> u32 {
    let sharp = u64::from(pixels) / 7_000;
    let kept = (u64::from(kbps) / sharp.max(1)).clamp(8, 240).min(u64::from(fps)) as u32;
    match quality {
        Quality::Auto => kept,
        Quality::Sharp => kept.min(SHARP_FPS),
        Quality::Smooth => fps,
    }
}

// A VA-API encoder keeps the rate it was opened with, so a new rate costs a new encoder and a keyframe.
pub fn worth_reopening(set: u32, want: u32, since: Duration) -> bool {
    want * 5 < set * 4 && since >= Duration::from_millis(500) || want * 4 > set * 5 && since >= Duration::from_secs(3)
}

pub fn without_gpu(size: (u32, u32), fps: u32, cpus: usize) -> ((u32, u32), u32) {
    let (tallest, fastest) = if cpus >= 8 { (1080, 60) } else { (720, 30) };
    let height = size.1.min(tallest) & !1;
    let width = (u64::from(size.0) * u64::from(height) / u64::from(size.1.max(1))) as u32 & !1;
    ((width.max(2), height.max(2)), fps.clamp(1, fastest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_connection_loses_pictures_before_sharpness() {
        assert_eq!((paced(40_000, 30, 2_073_600, Quality::Auto), paced(10_000, 30, 2_073_600, Quality::Auto), paced(4_000, 30, 2_073_600, Quality::Auto), paced(1_500, 30, 2_073_600, Quality::Auto)), (30, 30, 13, 8));
        assert_eq!((paced(4_000, 30, 921_600, Quality::Auto), paced(40_000, 120, 3_686_400, Quality::Auto)), (30, 76));
        assert_eq!((paced(40_000, 30, 900_000, Quality::Sharp), paced(1_500, 30, 900_000, Quality::Smooth)), (12, 30));
    }

    fn demand(loss: u8, delay: u8, rate: u32) -> Demand {
        Demand { width: 1, height: 1, fps: 1, loss, delay, rate }
    }

    #[test]
    fn the_worst_viewer_sets_the_report() {
        let c = Control::default();
        assert_eq!(c.report(), None);
        c.demanded(2, &demand(51, 5, 9000));
        c.demanded(2, &demand(0, 10, 4000));
        assert_eq!(c.report(), Some((0.2, 40.0, 4_000_000.0)));
        assert_eq!(c.report(), None);
        c.demanded(0, &demand(0, 0, 0));
        assert!(c.unwatched());
    }

    #[test]
    fn a_share_opens_with_a_keyframe() {
        let c = Control::default();
        assert!(c.take_keyframe() && !c.take_keyframe());
        c.want_keyframe();
        assert!(c.keyframe_wanted() && c.take_keyframe());
    }

    #[test]
    fn small_changes_keep_the_encoder() {
        let s = Duration::from_secs;
        assert!(!worth_reopening(10_000, 9_000, s(60)));
        assert!(worth_reopening(10_000, 7_000, s(1)) && !worth_reopening(10_000, 7_000, Duration::from_millis(100)));
        assert!(worth_reopening(10_000, 13_000, s(3)) && !worth_reopening(10_000, 13_000, s(2)));
    }

    #[test]
    fn a_server_without_a_gpu_gets_less() {
        assert_eq!(without_gpu((2560, 1440), 120, 4), ((1280, 720), 30));
        assert_eq!(without_gpu((2560, 1440), 120, 16), ((1920, 1080), 60));
        let (before, now) = (crate::Stats::default(), crate::Stats { drawn: 120, skipped: 4, sent: 100, bytes: 500_000, encode_us: 900_000, drawn_to_sent_us: 1_500_000 });
        let f = Figures::of(&before, &now, 2.0);
        assert_eq!((f.drawn, f.sent, f.late, f.kbps, f.encode, f.ready), (60, 50, 2, 2000, 90, 150));
        assert_eq!(without_gpu((800, 600), 15, 16), ((800, 600), 15));
        assert_eq!(without_gpu((1000, 1001), 30, 2).0, (718, 720));
    }
}
