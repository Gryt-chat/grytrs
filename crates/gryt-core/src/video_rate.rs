//! Video congestion control (GRYT-2389), the same numbers as `rateControl.ts` in @gryt/voice. A viewer
//! tallies its resends and queueing delay and sends them in its demand; the sender's bitrate follows the
//! SFU's worst-of-viewers sum.

use std::time::{Duration, Instant};

pub const TICK: Duration = Duration::from_secs(1);
/// While loss or queueing is up, a demand goes this often: the sender can't cut on what it hasn't heard.
pub const FAST_TICK: Duration = Duration::from_millis(250);
/// The SFU counts one demand per viewer and track in 100 ms.
const EARLY_GAP: Duration = Duration::from_millis(100);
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
    fast: bool,
    /// The last two frames' queueing, µs, newest first.
    latest_us: (u64, u64),
}

impl Tally {
    pub fn received(&mut self) {
        self.got += 1;
    }

    /// Pieces asked for again.
    pub fn resent(&mut self, n: usize) {
        self.asked += n as u32;
    }

    /// A frame's first piece, stamped `timestamp` µs on the sender, in at `at`. The two clocks' offset
    /// cancels against the quickest frame seen in the last 5 to 10 s.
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
        self.latest_us = ((rel - self.base.1.map_or(now_min, |b| b.min(now_min))) as u64, self.latest_us.0);
        self.excess_us += self.latest_us.0;
        self.frames += 1;
    }

    /// Once a tick: the demand's loss (out of 255) and delay (4 ms steps), or None if nothing came.
    pub fn tick(&mut self, now: Instant) -> Option<(u8, u8)> {
        let since = *self.since.get_or_insert(now);
        let waited = now.duration_since(since);
        // Two frames in a row queued: that goes out at once, as the last saw it, since the window's mean is mostly from before.
        let floor = DELAY_FLOOR_MS as u64 * 1000;
        let early = !self.fast && self.frames > 1 && waited >= EARLY_GAP && self.latest_us.0.min(self.latest_us.1) >= floor;
        if waited < if self.fast { FAST_TICK } else { TICK } && !early {
            return None;
        }
        let loss = if self.got > 0 { (self.asked as f64 / self.got as f64).min(1.0) } else { 0.0 };
        let delay_ms = if early { self.latest_us.0 as f64 / 1000.0 } else if self.frames > 0 { self.excess_us as f64 / self.frames as f64 / 1000.0 } else { 0.0 };
        self.fast = loss > LOSS_LIMIT || delay_ms >= FAST_DELAY_MS;
        let out = (self.got > 0).then(|| ((loss * 255.0).round() as u8, (delay_ms / 4.0).round().min(255.0) as u8));
        (self.since, self.got, self.asked, self.excess_us, self.frames) = (Some(now), 0, 0, 0, 0);
        out
    }
}

pub const LOSS_LIMIT: f64 = 0.05;
/// Queueing under this is jitter. Over it and up by `DELAY_RISE_MS` since the last report, a queue is building.
pub const DELAY_FLOOR_MS: f64 = 25.0;
const DELAY_RISE_MS: f64 = 10.0;
/// A viewer reports at `FAST_TICK` from this much queueing, so a rise is seen before the queue overflows.
pub const FAST_DELAY_MS: f64 = 5.0;
/// A queue this long is cut on even when it holds steady.
pub const QUEUE_DELAY_MS: f64 = 100.0;
/// Loss with no queueing is the line's, and cutting doesn't help it. Over this much the link is going out.
const OUTAGE_LOSS: f64 = 0.5;
const BACK_OFF: f64 = 0.85;
/// Growth per second: a share of the target, and a step.
const GROW: f64 = 0.16;
const GROW_STEP: f64 = 100_000.0;
const HOLD_MS: f64 = 1500.0;
/// Between these shares of the rate last cut from, growth is `GROW_NEAR` a second: the next probe overshoots slowly.
const KNEE: (f64, f64) = (0.85, 1.0);
const GROW_NEAR: f64 = 0.08;
/// Over this much loss the first cut of a bad spell goes deeper, by half the loss: a full link loses far more than 5%.
const HEAVY_LOSS: f64 = 0.1;
/// How often the sender reads its own byte count and the viewers' worst, as `STATS_MS`.
pub const STATS_EVERY: Duration = Duration::from_millis(250);
pub const MIN_BITRATE: f64 = 300_000.0;
/// A keyframe asked mid-stream goes at this share of the target: at the full rate it overflows the queue that lost a frame.
const KEYFRAME_SHARE: f64 = 0.25;

/// The bitrate for one keyframe asked mid-stream, `keyframeBitrate` in rateControl.ts. Bit/s.
pub fn keyframe_bitrate(target: f64) -> f64 {
    MIN_BITRATE.max(target * KEYFRAME_SHARE)
}

/// `RateControl`: backs off to below what went on loss or queueing, holds, then grows to the ceiling. Bit/s.
pub struct RateControl {
    pub target: f64,
    min: f64,
    max: f64,
    last: Option<(f64, u64)>,
    hold_until: f64,
    /// The last reading was bad too.
    bad: bool,
    /// The delay in the last viewer report.
    delay: f64,
    /// The rate the last spell of queueing or loss first cut from, until growth passes it.
    ceiling: Option<f64>,
}

impl RateControl {
    pub fn new(target: f64, min: f64, max: f64) -> RateControl {
        RateControl { target, min, max, last: None, hold_until: 0.0, bad: false, delay: 0.0, ceiling: None }
    }

    /// One reading at `at` ms: bytes sent so far, and the worst viewer loss (0 to 1) and delay (ms) since the
    /// last, or None if no viewer reported.
    pub fn update(&mut self, at: f64, bytes_sent: u64, viewer: Option<(f64, f64)>) -> f64 {
        let Some((p_at, p_bytes)) = self.last.replace((at, bytes_sent)) else { return self.target };
        if at <= p_at {
            return self.target;
        }
        let rate = (bytes_sent.saturating_sub(p_bytes) as f64 * 8.0 * 1000.0) / (at - p_at);
        let (viewer_loss, delay) = viewer.unwrap_or((0.0, 0.0));
        let rising = viewer.is_some() && delay >= DELAY_FLOOR_MS && delay >= self.delay + DELAY_RISE_MS;
        if viewer.is_some() {
            self.delay = delay;
        }
        let queued = rising || delay >= QUEUE_DELAY_MS || (viewer_loss > LOSS_LIMIT && delay >= DELAY_FLOOR_MS);
        if queued || viewer_loss > OUTAGE_LOSS {
            let went = if rate > 0.0 { rate } else { self.target };
            let deeper = if !self.bad && viewer_loss > HEAVY_LOSS { 1.0 - viewer_loss / 2.0 } else { 1.0 };
            let from = self.target.min(went);
            // Deeper by the queue's share of a second, so it drains in about one.
            let drain = 1.0 - (delay / 1000.0).min(0.5);
            self.target = self.min.max(from * BACK_OFF * deeper * drain);
            // A cut while the queue drains sees less go, not a smaller link.
            self.ceiling = Some(self.ceiling.filter(|_| at < self.hold_until).map_or(from, |c| c.max(from)));
            self.hold_until = at + HOLD_MS;
            self.bad = true;
            return self.target;
        }
        self.bad = false;
        if at >= self.hold_until {
            let secs = (at - p_at) / 1000.0;
            let near = self.ceiling.is_some_and(|c| self.target >= c * KNEE.0);
            self.target = self.max.min(if near { self.target * (1.0 + GROW_NEAR * secs) } else { self.target * (1.0 + GROW * secs) + GROW_STEP * secs });
            if self.ceiling.is_some_and(|c| self.target >= c * KNEE.1) {
                self.ceiling = None;
            }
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
            // Frames 10 ms apart on the sender, the later half 20 ms behind on the way.
            let late = if i >= 45 { 20_000 } else { 0 };
            t.arrived(7_000_000 + i * 10_000, t0 + Duration::from_micros((i * 10_000 + late) as u64));
        }
        t.resent(9);
        assert_eq!(t.tick(t0 + Duration::from_millis(500)), None, "inside the second");
        assert_eq!(t.tick(t0 + TICK), Some((26, 3)), "10% asked again, 10 ms behind");
        t.received();
        assert_eq!(t.tick(t0 + TICK + FAST_TICK), Some((0, 0)), "waited a second after a lossy one");
        t.received();
        assert_eq!(t.tick(t0 + TICK + FAST_TICK * 2), None, "hurried after a clean one");
        assert_eq!(t.tick(t0 + TICK * 2 + FAST_TICK), Some((0, 0)), "a second after the clean one");
        assert_eq!(t.tick(t0 + TICK * 4), None, "nothing came");
    }

    #[test]
    fn a_queue_starting_to_build_is_reported_at_once() {
        let t0 = Instant::now();
        let mut t = Tally::default();
        assert_eq!(t.tick(t0), None);
        // Frames 10 ms apart; 6 and 7 come 30 and 40 ms late, 4 alone 50 ms late.
        for (i, late) in [0, 0, 0, 0, 50, 0, 30, 40].into_iter().enumerate() {
            t.received();
            t.arrived(i as u32 * 10_000, t0 + Duration::from_millis(i as u64 * 10 + late));
            let at = t0 + Duration::from_millis(100 + i as u64);
            assert_eq!(t.tick(at), if i == 7 { Some((0, 10)) } else { None }, "frame {i}");
        }
        assert_eq!(t.tick(t0 + Duration::from_millis(200)), None, "fast now, and not due");
    }

    /// The same steps, and numbers, as `check-video-wire.ts` takes rateControl.ts through. 6 Mbit/s goes.
    #[test]
    fn rate_control_matches_the_web_sender() {
        let bytes = |at: f64, mbit: f64| (mbit * 1e6 * at / 8000.0) as u64;
        let run = |rc: &mut RateControl, steps: &[(f64, Option<(f64, f64)>, f64, &str)]| {
            for &(at, viewer, want, why) in steps {
                assert_eq!(rc.update(at, bytes(at, 6.0), viewer), want, "{why} at {at} ms");
            }
        };
        run(&mut RateControl::new(4e6, 3e5, 8e6), &[
            (0.0, None, 4e6, "first reading"),
            (250.0, None, 4_185_000.0, "grew 16% and 100 kbit/s a second"),
            (500.0, Some((0.15, 4.0)), 4_377_400.0, "cut on loss with no queueing"),
            (750.0, Some((0.0, 20.0)), 4_577_496.0, "cut on jitter"),
            (1000.0, Some((0.0, 40.0)), 3_735_236.736, "didn't cut on a rising delay, by its share of a second"),
            (1250.0, Some((0.0, 45.0)), 3_735_236.736, "grew inside the hold, or cut on a steady delay"),
            (1500.0, Some((0.2, 45.0)), 2_728_870.5784032, "didn't cut deeper on loss with a queue"),
            (3000.0, None, 3_533_799.517219968, "didn't grow by the time since the last reading"),
            (3250.0, Some((0.0, 120.0)), 2_643_282.038880536, "didn't cut on a long queue"),
            (3500.0, Some((0.6, 0.0)), 2_246_789.7330484553, "didn't cut on a link going out"),
        ]);
        assert_eq!((keyframe_bitrate(6e6), keyframe_bitrate(8e5)), (1.5e6, 3e5), "a keyframe's share, over the floor");
        run(&mut RateControl::new(4e5, 3e5, 8e6), &[(0.0, None, 4e5, "first reading"), (250.0, Some((0.9, 0.0)), 3e5, "went under the floor")]);
        run(&mut RateControl::new(5.5e6, 3e5, 8e6), &[
            (0.0, None, 5.5e6, "first reading"),
            (250.0, Some((0.0, 120.0)), 4_114_000.0, "didn't cut on a long queue"),
            (1750.0, None, 5_251_360.0, "didn't grow as usual under the knee"),
            (2000.0, None, 5_356_387.2, "grew more than 8% a second near the rate cut from"),
            (5250.0, None, 6_749_047.872, "grew more than 8% a second near the rate cut from"),
            (5500.0, None, 7_044_009.786_880_000_5, "didn't grow as usual past the rate cut from"),
        ]);
    }
}
