use std::time::{Duration, Instant};

pub const TICK: Duration = Duration::from_secs(1);
pub const FAST_TICK: Duration = Duration::from_millis(250);
const EARLY_GAP: Duration = Duration::from_millis(100);
const BASE_WINDOW: Duration = Duration::from_secs(5);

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
    latest_us: (u64, u64),
    reported_ms: f64,
    bytes: u64,
    mark: Option<(Instant, u64)>,
    rate: u32,
}

impl Tally {
    pub fn received(&mut self, bytes: usize) {
        self.got += 1;
        self.bytes += bytes as u64;
    }

    pub fn resent(&mut self, n: usize) {
        self.asked += n as u32;
    }

    pub fn arrived(&mut self, timestamp: u32, bytes: usize, at: Instant) {
        let before = self.bytes.saturating_sub(bytes as u64);
        if let Some((t, b)) = self.mark.filter(|(t, _)| at > *t) {
            self.rate = (before.saturating_sub(b) as f64 * 8.0 / (at.duration_since(t).as_micros() as f64 / 1000.0)).round() as u32;
        }
        self.mark = Some((at, before));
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

    pub fn tick(&mut self, now: Instant) -> Option<(u8, u8, u32)> {
        let since = *self.since.get_or_insert(now);
        let waited = now.duration_since(since);
        let floor = DELAY_FLOOR_MS as u64 * 1000;
        let early = self.reported_ms < DELAY_FLOOR_MS && self.frames > 1 && waited >= EARLY_GAP && self.latest_us.0.min(self.latest_us.1) >= floor;
        if waited < if self.fast { FAST_TICK } else { TICK } && !early {
            return None;
        }
        let loss = if self.got > 0 { (self.asked as f64 / self.got as f64).min(1.0) } else { 0.0 };
        let delay_ms = if early { self.latest_us.0 as f64 / 1000.0 } else if self.frames > 0 { self.excess_us as f64 / self.frames as f64 / 1000.0 } else { 0.0 };
        self.fast = loss > LOSS_LIMIT || delay_ms >= FAST_DELAY_MS;
        self.reported_ms = delay_ms;
        let out = (self.got > 0).then(|| ((loss * 255.0).round() as u8, (delay_ms / 4.0).round().min(255.0) as u8, self.rate));
        (self.since, self.got, self.asked, self.excess_us, self.frames) = (Some(now), 0, 0, 0, 0);
        out
    }
}

// A viewer's delay counts the sender's own capture-to-send time; this is that part, measured the same way.
#[derive(Default)]
pub struct SenderDelay {
    base: (Option<u64>, Option<u64>),
    base_since: Option<Instant>,
    excess_us: u64,
    frames: u32,
}

impl SenderDelay {
    pub fn frame(&mut self, latency: Duration, at: Instant) {
        let us = latency.as_micros() as u64;
        if self.base_since.is_none_or(|s| at.duration_since(s) >= BASE_WINDOW) {
            self.base = (None, self.base.0);
            self.base_since = Some(at);
        }
        let now_min = self.base.0.map_or(us, |b| b.min(us));
        self.base.0 = Some(now_min);
        self.excess_us += us - self.base.1.map_or(now_min, |b| b.min(now_min));
        self.frames += 1;
    }

    pub fn take_ms(&mut self) -> f64 {
        let ms = if self.frames > 0 { self.excess_us as f64 / self.frames as f64 / 1000.0 } else { 0.0 };
        (self.excess_us, self.frames) = (0, 0);
        ms
    }
}

// The smallest value seen in the last two windows, so one slow start or a clock step ages out.
#[derive(Default)]
pub struct MinWindow {
    now: Option<i64>,
    last: Option<i64>,
    since: Option<Instant>,
}

impl MinWindow {
    pub fn push(&mut self, v: i64, at: Instant) -> i64 {
        if self.since.is_none_or(|s| at.duration_since(s) >= Duration::from_secs(2)) {
            (self.last, self.now, self.since) = (self.now, None, Some(at));
        }
        self.now = Some(self.now.map_or(v, |n| n.min(v)));
        self.last.map_or(self.now.unwrap(), |l| l.min(self.now.unwrap()))
    }
}

const MAX_HOLD_US: i64 = 40_000;
const RECENT: usize = 120;

// Ages are taken on arrival: time a frame spent queued behind another stream's hold must not raise the target.
#[derive(Default)]
pub struct Playout {
    quickest: MinWindow,
    recent: std::collections::VecDeque<i64>,
}

impl Playout {
    pub fn hold(&mut self, age_us: i64, waited_us: i64, at: Instant) -> Duration {
        let base = self.quickest.push(age_us, at);
        if self.recent.len() == RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back(age_us);
        let mut spread: Vec<i64> = self.recent.iter().map(|a| a - base).collect();
        spread.sort_unstable();
        let margin = spread[spread.len() * 9 / 10].clamp(0, MAX_HOLD_US);
        Duration::from_micros((base + margin - age_us - waited_us).clamp(0, MAX_HOLD_US) as u64)
    }
}

// Paced by when the next frame is due, not by the gap since the last: a 340 fps source sends every other frame at a gap test.
pub struct FramePace {
    interval: Duration,
    due: Option<Instant>,
}

impl FramePace {
    pub fn new(fps: u32) -> FramePace {
        FramePace { interval: Duration::from_secs_f64(1.0 / f64::from(fps.max(1))), due: None }
    }

    pub fn take(&mut self, now: Instant) -> bool {
        if self.due.is_some_and(|d| now + self.interval / 4 < d) {
            return false;
        }
        self.due = Some(self.due.map_or(now, |d| d.max(now - self.interval)) + self.interval);
        true
    }
}

pub const LOSS_LIMIT: f64 = 0.05;
pub const DELAY_FLOOR_MS: f64 = 25.0;
const DELAY_RISE_MS: f64 = 10.0;
pub const FAST_DELAY_MS: f64 = 5.0;
pub const QUEUE_DELAY_MS: f64 = 100.0;
const OUTAGE_LOSS: f64 = 0.5;
const BACK_OFF: f64 = 0.85;
const GROW: f64 = 0.16;
const GROW_STEP: f64 = 100_000.0;
const GROW_FAR: f64 = 0.5;
const FAR_SHARE: f64 = 0.5;
const CALM_MS: f64 = 5000.0;
const HOLD_MS: f64 = 1500.0;
const KNEE: (f64, f64) = (0.85, 1.0);
const GROW_NEAR: f64 = 0.08;
const HEAVY_LOSS: f64 = 0.1;
pub const STATS_EVERY: Duration = Duration::from_millis(250);
pub const MIN_BITRATE: f64 = 300_000.0;
const KEYFRAME_SHARE: f64 = 0.25;

const STRAINED_SHARE: f64 = 0.6;
const AUTO_STEPS: [u32; 5] = [360, 480, 720, 1080, 1440];
const AUTO_DOWN_MS: f64 = 2000.0;
const AUTO_UP_MS: f64 = 10_000.0;
const AUTO_ROOMY_MS: f64 = 3000.0;
const AUTO_DOWN_SHARE: f64 = 0.5;
const AUTO_UP_SHARE: f64 = 0.8;
const UNCAPPED_SHARE: f64 = 0.7;
const CONTENT_DECAY: f64 = 0.97;

pub struct AutoSize {
    chosen: u32,
    chosen_bps: f64,
    now: u32,
    low: Option<f64>,
    high: Option<f64>,
    roomy: Option<f64>,
    content: Option<f64>,
}

impl AutoSize {
    pub fn new(chosen: u32, chosen_bps: f64) -> AutoSize {
        AutoSize { chosen, chosen_bps, now: chosen, low: None, high: None, roomy: None, content: None }
    }

    pub fn height(&self) -> u32 {
        self.now
    }

    pub fn lowered(&self) -> bool {
        self.now < self.chosen
    }

    // An easy share sends far under its table rate, and a cut starts from what was sent, so the table alone would step it down.
    pub fn update(&mut self, at: f64, target: f64, sent: f64, fps: u32) -> Option<u32> {
        let table = |height: u32| f64::from(crate::stream_quality::ShareChoice { height, fps }.kbps(false, 0.0)).max(1.0);
        if sent > 0.0 && sent < target * UNCAPPED_SHARE {
            self.content = Some(self.content.map_or(sent, |c| sent.max(c * CONTENT_DECAY)));
        }
        let (now, content) = (self.now, self.content);
        let need = |height: u32| {
            let listed = self.chosen_bps * table(height) / table(self.chosen);
            content.map_or(listed, |c| listed.min(c * table(height) / table(now)))
        };
        let down = AUTO_STEPS.iter().rev().copied().find(|h| *h < self.now);
        let up = self.lowered().then(|| AUTO_STEPS.iter().copied().find(|h| *h > self.now && *h < self.chosen).unwrap_or(self.chosen));
        let low = down.is_some() && target < need(self.now) * AUTO_DOWN_SHARE;
        let high = up.is_some_and(|h| target >= need(h) * AUTO_UP_SHARE);
        // Each size is a new encoder, so with room for the chosen one it goes straight there.
        let roomy = up.is_some() && target >= need(self.chosen);
        self.low = if low { self.low.or(Some(at)) } else { None };
        self.high = if high { self.high.or(Some(at)) } else { None };
        self.roomy = if roomy { self.roomy.or(Some(at)) } else { None };
        let next = if self.low.is_some_and(|t| at - t >= AUTO_DOWN_MS) {
            down
        } else if self.roomy.is_some_and(|t| at - t >= AUTO_ROOMY_MS) {
            Some(self.chosen)
        } else if self.high.is_some_and(|t| at - t >= AUTO_UP_MS) {
            up
        } else {
            None
        }?;
        self.content = self.content.map(|c| c * table(next) / table(self.now));
        (self.now, self.low, self.high, self.roomy) = (next, None, None, None);
        Some(next)
    }
}

pub fn strained(target: f64, chosen: f64, viewer_loss: f64) -> bool {
    viewer_loss > LOSS_LIMIT || target < chosen * STRAINED_SHARE
}

pub fn keyframe_bitrate(target: f64) -> f64 {
    MIN_BITRATE.max(target * KEYFRAME_SHARE)
}

pub struct RateControl {
    pub target: f64,
    pub sent: f64,
    min: f64,
    max: f64,
    last: Option<(f64, u64)>,
    hold_until: f64,
    bad: bool,
    delay: f64,
    risen: bool,
    ceiling: Option<f64>,
}

impl RateControl {
    pub fn new(target: f64, min: f64, max: f64) -> RateControl {
        RateControl { target, sent: 0.0, min, max, last: None, hold_until: 0.0, bad: false, delay: 0.0, risen: false, ceiling: None }
    }

    pub fn update(&mut self, at: f64, bytes_sent: u64, viewer: Option<(f64, f64, f64)>) -> f64 {
        let Some((p_at, p_bytes)) = self.last.replace((at, bytes_sent)) else { return self.target };
        if at <= p_at {
            return self.target;
        }
        let rate = (bytes_sent.saturating_sub(p_bytes) as f64 * 8.0 * 1000.0) / (at - p_at);
        self.sent = rate;
        let (viewer_loss, delay, received) = viewer.unwrap_or((0.0, 0.0, 0.0));
        let rising = viewer.is_some() && delay >= DELAY_FLOOR_MS && delay >= self.delay + DELAY_RISE_MS;
        // Wi-Fi holds packets back for a moment with nothing queued, so a rise has to be there in the next report too.
        let stayed = self.risen && viewer.is_some() && delay >= DELAY_FLOOR_MS;
        if viewer.is_some() {
            self.delay = delay;
            self.risen = rising;
        }
        let queued = stayed || delay >= QUEUE_DELAY_MS || (viewer_loss > LOSS_LIMIT && delay >= DELAY_FLOOR_MS);
        if queued || viewer_loss > OUTAGE_LOSS {
            let went = if rate > 0.0 { rate } else { self.target };
            let deeper = if !self.bad && viewer_loss > HEAVY_LOSS { 1.0 - viewer_loss / 2.0 } else { 1.0 };
            // A quiet picture sends next to nothing, so its rate says nothing about what the link carries.
            let quiet = rate < self.target * UNCAPPED_SHARE && viewer_loss <= LOSS_LIMIT && delay < QUEUE_DELAY_MS;
            let from = match received {
                _ if quiet => self.target,
                r if r > 0.0 => self.target.min(went).min(r),
                _ => self.target.min(went),
            };
            let drain = 1.0 - (delay / 1000.0).min(0.5);
            self.target = self.min.max(from * BACK_OFF * deeper * drain);
            self.ceiling = Some(self.ceiling.filter(|_| at < self.hold_until).map_or(from, |c| c.max(from)));
            self.hold_until = at + HOLD_MS;
            (self.bad, self.risen) = (true, false);
            return self.target;
        }
        self.bad = false;
        if at >= self.hold_until && !self.risen {
            let secs = (at - p_at) / 1000.0;
            let near = self.ceiling.is_some_and(|c| self.target >= c * KNEE.0);
            let far = self.ceiling.is_none() && self.target < self.max * FAR_SHARE && at >= self.hold_until + CALM_MS;
            let grow = if far { GROW_FAR } else { GROW };
            self.target = self.max.min(if near { self.target * (1.0 + GROW_NEAR * secs) } else { self.target * (1.0 + grow * secs) + GROW_STEP * secs });
            if self.ceiling.is_some_and(|c| self.target >= c * KNEE.1) {
                self.ceiling = None;
            }
        }
        self.target
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_slow_start_ages_out_after_two_windows() {
        let (t, mut w) = (std::time::Instant::now(), super::MinWindow::default());
        assert_eq!(w.push(50, t), 50);
        assert_eq!(w.push(10, t + std::time::Duration::from_millis(500)), 10);
        assert_eq!(w.push(30, t + std::time::Duration::from_secs(2)), 10);
        assert_eq!(w.push(40, t + std::time::Duration::from_secs(4)), 30);
    }

    #[test]
    fn a_late_frame_shows_at_once_and_an_early_one_waits() {
        let (t, mut p) = (std::time::Instant::now(), super::Playout::default());
        let ms = std::time::Duration::from_millis;
        for _ in 0..8 {
            assert_eq!(p.hold(10_000, 0, t), ms(0));
        }
        assert_eq!(p.hold(30_000, 0, t), ms(0));
        assert_eq!(p.hold(30_000, 0, t), ms(0));
        assert_eq!(p.hold(10_000, 0, t), ms(20));
        assert_eq!(p.hold(10_000, 15_000, t), ms(5));
        assert_eq!(p.hold(90_000, 0, t), ms(0));
    }

    use super::*;

    #[test]
    fn a_short_delay_on_a_quiet_share_does_not_cut_to_what_it_sent() {
        let quiet = |delay| {
            let mut c = RateControl::new(40e6, MIN_BITRATE, 40e6);
            c.update(0.0, 0, None);
            c.update(250.0, 3_000, Some((0.0, delay, 100_000.0)))
        };
        assert!(quiet(32.0) > 30e6, "{}", quiet(32.0));
        assert_eq!(quiet(QUEUE_DELAY_MS), MIN_BITRATE, "a real queue still cuts to what went through");
    }

    #[test]
    fn a_tally_gives_resends_and_queueing_once_a_second() {
        let t0 = Instant::now();
        let mut t = Tally::default();
        assert_eq!(t.tick(t0), None);
        for i in 0..90u32 {
            let late = if i >= 45 { 20_000 } else { 0 };
            let at = t0 + Duration::from_micros((i * 10_000 + late) as u64);
            t.received(1000);
            t.arrived(7_000_000 + i * 10_000, 1000, at);
        }
        t.resent(9);
        assert_eq!(t.tick(t0 + Duration::from_millis(500)), None, "inside the second");
        assert_eq!(t.tick(t0 + TICK), Some((26, 3, 800)), "10% asked again, 10 ms behind, 1000 bytes in 10 ms");
        t.received(1000);
        assert_eq!(t.tick(t0 + TICK + FAST_TICK), Some((0, 0, 800)), "waited a second after a lossy one");
        t.received(1000);
        assert_eq!(t.tick(t0 + TICK + FAST_TICK * 2), None, "hurried after a clean one");
        assert_eq!(t.tick(t0 + TICK * 2 + FAST_TICK), Some((0, 0, 800)), "a second after the clean one");
        assert_eq!(t.tick(t0 + TICK * 4), None, "nothing came");
    }

    #[test]
    fn a_queue_starting_to_build_is_reported_at_once() {
        let t0 = Instant::now();
        let mut t = Tally::default();
        assert_eq!(t.tick(t0), None);
        for (i, late) in [0, 0, 0, 0, 50, 0, 30, 40].into_iter().enumerate() {
            t.received(1000);
            t.arrived(i as u32 * 10_000, 1000, t0 + Duration::from_millis(i as u64 * 10 + late));
            let at = t0 + Duration::from_millis(100 + i as u64);
            assert_eq!(t.tick(at), if i == 7 { Some((0, 10, 400)) } else { None }, "frame {i}");
        }
        assert_eq!(t.tick(t0 + Duration::from_millis(200)), None, "fast now, and not due");
    }

    #[test]
    fn rate_control_matches_the_web_sender() {
        let bytes = |at: f64, mbit: f64| (mbit * 1e6 * at / 8000.0) as u64;
        let run = |rc: &mut RateControl, steps: &[(f64, Option<(f64, f64, f64)>, f64, &str)]| {
            for &(at, viewer, want, why) in steps {
                assert_eq!(rc.update(at, bytes(at, 6.0), viewer), want, "{why} at {at} ms");
            }
        };
        run(&mut RateControl::new(4e6, 3e5, 8e6), &[
            (0.0, None, 4e6, "first reading"),
            (250.0, None, 4_185_000.0, "grew 16% and 100 kbit/s a second"),
            (500.0, Some((0.15, 4.0, 0.0)), 4_377_400.0, "cut on loss with no queueing"),
            (750.0, Some((0.0, 20.0, 0.0)), 4_577_496.0, "cut on jitter"),
            (1000.0, Some((0.0, 40.0, 0.0)), 4_577_496.0, "cut or grew on the first report of a rising delay"),
            (1250.0, Some((0.0, 45.0, 0.0)), 3_715_782.378, "didn't cut when the delay was still there"),
            (1375.0, Some((0.0, 45.0, 0.0)), 3_715_782.378, "grew inside the hold, or cut on a steady delay"),
            (1500.0, Some((0.2, 45.0, 0.0)), 2_714_657.71080735, "didn't cut deeper on loss with a queue"),
            (3000.0, None, 3_516_175.561401114, "didn't grow by the time since the last reading"),
            (3250.0, Some((0.0, 120.0, 0.0)), 2_630_099.3199280333, "didn't cut on a long queue"),
            (3500.0, Some((0.6, 0.0, 0.0)), 2_235_584.421938828, "didn't cut on a link going out"),
        ]);
        assert_eq!((keyframe_bitrate(6e6), keyframe_bitrate(8e5)), (1.5e6, 3e5), "a keyframe's share, over the floor");
        run(&mut RateControl::new(4e5, 3e5, 8e6), &[(0.0, None, 4e5, "first reading"), (250.0, Some((0.9, 0.0, 0.0)), 3e5, "went under the floor")]);
        run(&mut RateControl::new(5.5e6, 3e5, 8e6), &[
            (0.0, None, 5.5e6, "first reading"),
            (250.0, Some((0.0, 120.0, 0.0)), 4_114_000.0, "didn't cut on a long queue"),
            (1750.0, None, 5_251_360.0, "didn't grow as usual under the knee"),
            (2000.0, None, 5_356_387.2, "grew more than 8% a second near the rate cut from"),
            (5250.0, None, 6_749_047.872, "grew more than 8% a second near the rate cut from"),
            (5500.0, None, 7_044_009.786_880_000_5, "didn't grow as usual past the rate cut from"),
        ]);
        run(&mut RateControl::new(6e6, 3e5, 8e6), &[
            (0.0, None, 6e6, "first reading"),
            (250.0, Some((0.0, 120.0, 9e6)), 4_488_000.0, "cut from more than went"),
            (2000.0, Some((0.0, 120.0, 2e6)), 1_496_000.0, "didn't cut from what the slowest viewer received"),
        ]);
    }

    #[test]
    fn a_moment_of_delay_costs_nothing_and_one_that_stays_cuts_within_half_a_second() {
        let report = |delay| Some((0.0, delay, 0.0));
        let run = |rc: &mut RateControl, delays: &[f64]| delays.iter().enumerate().map(|(i, d)| rc.update(250.0 * i as f64, 40_000_000 / 32 * i as u64, report(*d))).collect::<Vec<_>>();
        let calm = run(&mut RateControl::new(4e7, MIN_BITRATE, 4e7), &[0.0, 40.0, 5.0, 0.0, 35.0, 10.0, 0.0]);
        assert!(calm.iter().all(|t| *t == 4e7), "{calm:?}");
        let growing = run(&mut RateControl::new(4e7, MIN_BITRATE, 4e7), &[0.0, 0.0, 30.0, 60.0]);
        assert!(growing[2] == 4e7 && growing[3] < 3.3e7, "{growing:?}");
    }

    #[test]
    fn a_share_far_under_its_rate_climbs_fast_once_things_are_calm() {
        let mut rc = RateControl::new(3e6, MIN_BITRATE, 3e7);
        let at = |rc: &mut RateControl, secs: f64| rc.update(secs * 1000.0, 0, None);
        assert!((0..=20).map(|i| at(&mut rc, f64::from(i) / 4.0)).all(|t| t < 8e6), "not in the first five seconds");
        assert!((21..=40).map(|i| at(&mut rc, f64::from(i) / 4.0)).last().unwrap() > 2e7);
    }

    #[test]
    fn a_starved_share_steps_down_a_size_and_back_up_when_it_can() {
        let mut a = AutoSize::new(1080, 8e6);
        assert_eq!(a.update(0.0, 1e9, 0.0, 60), None, "plenty, and nowhere to go up");
        assert_eq!(a.update(100.0, 1.0, 0.0, 60), None, "starved, but not for long");
        assert_eq!(a.update(2100.0, 1.0, 0.0, 60), Some(720));
        assert_eq!(a.update(4100.0, 1.0, 0.0, 60), None, "the wait starts over at each size");
        assert_eq!(a.update(6100.0, 1.0, 0.0, 60), Some(480));
        assert!(a.lowered());
        assert_eq!(a.update(7000.0, 1e9, 0.0, 60), None);
        assert_eq!(a.update(9900.0, 1e9, 0.0, 60), None);
        assert_eq!(a.update(10_000.0, 1e9, 0.0, 60), Some(1080), "straight back to the chosen size with room for it");
        assert!(!a.lowered());
        let mut steps = AutoSize::new(1080, 8e6);
        for at in [0.0, 2000.0, 2100.0, 4100.0] {
            steps.update(at, 1.0, 0.0, 60);
        }
        assert_eq!((steps.height(), steps.update(5000.0, 5e6, 0.0, 60)), (480, None));
        assert_eq!(steps.update(14_900.0, 5e6, 0.0, 60), None);
        assert_eq!(steps.update(15_000.0, 5e6, 0.0, 60), Some(720), "one size at a time without");
        let mut b = AutoSize::new(901, 8e6);
        b.update(0.0, 1.0, 0.0, 60);
        assert_eq!(b.update(2000.0, 1.0, 0.0, 60), Some(720));
        b.update(3000.0, 1e9, 0.0, 60);
        assert_eq!(b.update(6000.0, 1e9, 0.0, 60), Some(901), "up to an odd chosen size");
        let mut c = AutoSize::new(360, 8e6);
        assert_eq!(c.update(5000.0, 1.0, 0.0, 60), None, "nothing under the smallest size");
        let mut d = AutoSize::new(2160, 40e6);
        d.update(0.0, 40e6, 0.0, 240);
        assert_eq!(d.update(5000.0, 40e6, 0.0, 240), None, "the chosen rate is enough for the chosen size");
        let mut e = AutoSize::new(2160, 119e6);
        e.update(0.0, 119e6, 9.6e6, 240);
        e.update(250.0, 8.2e6, 8.2e6, 240);
        assert_eq!(e.update(5000.0, 8.2e6, 8.2e6, 240), None, "an easy share cut to near what it sends");
        assert_eq!(e.update(5250.0, 3e6, 3e6, 240), None, "starved, but not for long");
        assert_eq!(e.update(7300.0, 3e6, 3e6, 240), Some(1440), "starved under half of what it sends");
    }

    #[test]
    fn the_sender_measures_its_own_delay_over_its_fastest_frame() {
        let t0 = Instant::now();
        let mut d = SenderDelay::default();
        assert_eq!(d.take_ms(), 0.0);
        for (i, ms) in [10, 12, 30, 10].into_iter().enumerate() {
            d.frame(Duration::from_millis(ms), t0 + Duration::from_millis(i as u64 * 5));
        }
        assert_eq!(d.take_ms(), 5.5, "0, 2, 20 and 0 ms over 10");
        d.frame(Duration::from_millis(10), t0 + Duration::from_millis(30));
        assert_eq!(d.take_ms(), 0.0, "and it starts over at each reading");
    }

    #[test]
    fn frames_go_out_at_the_chosen_rate_from_a_faster_or_jittery_source() {
        let t0 = Instant::now();
        let sent = |every_us: i64, jitter: &[i64]| {
            let mut p = FramePace::new(240);
            (0..1000i64).filter(|i| p.take(t0 + Duration::from_micros((1000 + i * every_us + jitter[*i as usize % jitter.len()]) as u64))).count()
        };
        assert_eq!(sent(2941, &[0]), 706, "340 fps in, 240 out over 2.94 s");
        assert_eq!(sent(4167, &[0, -400, 300, -200]), 1000, "a jittery 240 Hz source loses nothing");
        assert!(sent(1000, &[0]) <= 241, "never past the rate");
    }

    #[test]
    fn a_share_is_strained_by_loss_or_a_deep_cut() {
        assert!(!strained(8e6, 8e6, 0.0));
        assert!(!strained(5e6, 8e6, 0.05), "a mild cut at the loss limit");
        assert!(strained(8e6, 8e6, 0.06), "loss alone");
        assert!(strained(4e6, 8e6, 0.0), "cut under 60%");
    }
}
