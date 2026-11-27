//! Video congestion control (GRYT-2389), the same numbers as `rateControl.ts` in @gryt/voice. A viewer
//! tallies its resends and queueing delay and sends them in its demand; the sender's bitrate follows the
//! SFU's worst-of-viewers sum.

use std::time::{Duration, Instant};

pub const TICK: Duration = Duration::from_secs(1);
/// The quickest arrival in the last one or two of these is the delay's zero.
const BASE_WINDOW: Duration = Duration::from_secs(5);

/// One stream's pieces and frames since the last tick, on the viewer: `LayerControl`'s loss and `QueueDelay`.
#[derive(Default)]
pub struct Tally {
    since: Option<Instant>,
    got: u32,
    asked: u32,
    excess_us: u64,
    frames: u32,
    epoch: Option<Instant>,
    first_age: Option<u32>,
    base: (Option<i64>, Option<i64>),
    base_since: Option<Instant>,
}

impl Tally {
    pub fn received(&mut self) {
        self.got += 1;
    }

    /// Pieces asked for again.
    pub fn resent(&mut self, n: usize) {
        self.asked += n as u32;
    }

    /// A frame made whole, stamped `timestamp` µs on the sender, its last piece in `at`. The two clocks'
    /// offset cancels against the quickest frame seen in the last 5 to 10 s.
    pub fn arrived(&mut self, timestamp: u32, at: Instant) {
        let epoch = *self.epoch.get_or_insert(at);
        let age = (at.duration_since(epoch).as_micros() as u32).wrapping_sub(timestamp);
        let rel = age.wrapping_sub(*self.first_age.get_or_insert(age)) as i32 as i64;
        if self.base_since.is_none_or(|s| at.duration_since(s) >= BASE_WINDOW) {
            self.base = (None, self.base.0);
            self.base_since = Some(at);
        }
        let now_min = self.base.0.map_or(rel, |b| b.min(rel));
        self.base.0 = Some(now_min);
        self.excess_us += (rel - self.base.1.map_or(now_min, |b| b.min(now_min))) as u64;
        self.frames += 1;
    }

    /// Once a tick: the demand's loss (out of 255) and delay (4 ms steps), or None if nothing came.
    pub fn tick(&mut self, now: Instant) -> Option<(u8, u8)> {
        let since = *self.since.get_or_insert(now);
        if now.duration_since(since) < TICK {
            return None;
        }
        let loss = if self.got > 0 { (self.asked as f64 / self.got as f64).min(1.0) } else { 0.0 };
        let delay_ms = if self.frames > 0 { self.excess_us as f64 / self.frames as f64 / 1000.0 } else { 0.0 };
        let out = (self.got > 0).then(|| ((loss * 255.0).round() as u8, (delay_ms / 4.0).round().min(255.0) as u8));
        (self.since, self.got, self.asked, self.excess_us, self.frames) = (Some(now), 0, 0, 0, 0);
        out
    }
}

pub const LOSS_LIMIT: f64 = 0.05;
/// Queueing above this means a queue is building somewhere between sender and viewer.
pub const QUEUE_DELAY_MS: f64 = 60.0;
const BACK_OFF: f64 = 0.85;
const GROW: f64 = 1.08;
const GROW_STEP: f64 = 50_000.0;
const HOLD_MS: f64 = 1500.0;
/// Over this much loss the first cut of a bad spell goes deeper, by half the loss: a full link loses far more than 5%.
const HEAVY_LOSS: f64 = 0.1;
/// How often the sender reads its own byte count and the viewers' worst, as `STATS_MS`.
pub const STATS_EVERY: Duration = Duration::from_millis(500);
pub const MIN_BITRATE: f64 = 300_000.0;

/// `RateControl`: backs off to below what went on loss or queueing, holds, then grows to the ceiling. Bit/s.
pub struct RateControl {
    pub target: f64,
    min: f64,
    max: f64,
    last: Option<(f64, u64)>,
    hold_until: f64,
    /// The last reading was bad too.
    bad: bool,
}

impl RateControl {
    pub fn new(target: f64, min: f64, max: f64) -> RateControl {
        RateControl { target, min, max, last: None, hold_until: 0.0, bad: false }
    }

    /// One reading at `at` ms: bytes sent so far, and the worst viewer loss (0 to 1) and delay (ms) since the last.
    pub fn update(&mut self, at: f64, bytes_sent: u64, viewer_loss: f64, viewer_delay_ms: f64) -> f64 {
        let Some((p_at, p_bytes)) = self.last.replace((at, bytes_sent)) else { return self.target };
        if at <= p_at {
            return self.target;
        }
        let rate = (bytes_sent.saturating_sub(p_bytes) as f64 * 8.0 * 1000.0) / (at - p_at);
        if viewer_loss > LOSS_LIMIT || viewer_delay_ms > QUEUE_DELAY_MS {
            let went = if rate > 0.0 { rate } else { self.target };
            let deeper = if !self.bad && viewer_loss > HEAVY_LOSS { 1.0 - viewer_loss / 2.0 } else { 1.0 };
            self.target = self.min.max(self.target.min(went) * BACK_OFF * deeper);
            self.hold_until = at + HOLD_MS;
            self.bad = true;
            return self.target;
        }
        self.bad = false;
        if at >= self.hold_until {
            self.target = self.max.min(self.target * GROW + GROW_STEP);
        }
        self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tally_gives_resends_and_queueing_once_a_second() {
        let t0 = Instant::now();
        let mut t = Tally::default();
        assert_eq!(t.tick(t0), None);
        for i in 0..90u32 {
            t.received();
            // Frames 10 ms apart on the sender, the later half 40 ms behind on the way.
            let late = if i >= 45 { 40_000 } else { 0 };
            t.arrived(7_000_000 + i * 10_000, t0 + Duration::from_micros((i * 10_000 + late) as u64));
        }
        t.resent(9);
        assert_eq!(t.tick(t0 + Duration::from_millis(500)), None, "inside the second");
        assert_eq!(t.tick(t0 + TICK), Some((26, 5)), "10% asked again, 20 ms behind");
        assert_eq!(t.tick(t0 + TICK * 2), None, "nothing came");
    }

    /// The same steps as `check-video-wire.ts` takes rateControl.ts through, with queueing from the viewer.
    #[test]
    fn rate_control_matches_the_web_sender() {
        let bytes = |at: f64, mbit: f64| (mbit * 1e6 * at / 8000.0) as u64;
        let mut rc = RateControl::new(8e6, 3e5, 8e6);
        rc.update(0.0, bytes(0.0, 6.0), 0.0, 0.0);
        assert_eq!(rc.update(500.0, bytes(500.0, 6.0), 0.0, 0.0), 8e6, "grew past its ceiling");
        let cut = rc.update(1000.0, bytes(1000.0, 6.0), 0.0, 110.0);
        assert!(cut < 6e6 && cut > 4e6, "a queue cut to {cut}, not below what went");
        assert_eq!(rc.update(1500.0, bytes(1500.0, 6.0), 0.0, 0.0), cut, "grew inside the hold");
        assert!(rc.update(2600.0, bytes(2600.0, 6.0), 0.0, 0.0) > cut, "never grew again");
        assert!(rc.update(3100.0, bytes(3100.0, 6.0), 0.1, 0.0) < cut, "ignored 10% loss");
        let mut floor = RateControl::new(4e5, 3e5, 8e6);
        floor.update(0.0, bytes(0.0, 0.1), 0.0, 0.0);
        assert_eq!(floor.update(500.0, bytes(500.0, 0.1), 0.2, 0.0), 3e5, "went under the floor on a viewer's loss");
    }

    #[test]
    fn a_full_link_cuts_deep_once_then_as_usual() {
        let mut rc = RateControl::new(6e6, 3e5, 6e6);
        rc.update(0.0, 0, 0.0, 0.0);
        assert_eq!(rc.update(500.0, 375_000, 1.0, 0.0), 6e6 * 0.85 * 0.5, "all asked again: half again under the usual cut");
        assert_eq!(rc.update(1000.0, 750_000, 1.0, 0.0), 6e6 * 0.85 * 0.5 * 0.85, "the rest of the spell cuts as usual");
    }
}
