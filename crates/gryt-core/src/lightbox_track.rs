//! `react-motion-lightbox`'s `track.ts` and `crop.ts`, with time passed in: the strip of
//! pictures that is dragged, flicked and glided, and the sums around it.

/// The space between two pictures on the track.
pub const GAP: f64 = 48.0;
/// `EASE_GLIDE`: `cubic-bezier(0.65, 0, 0.35, 1)`.
const GLIDE: [f64; 4] = [0.65, 0.0, 0.35, 1.0];
const GLIDE_MS: f64 = 560.0;

/// `cropOf`: the part of a `width`×`height` picture a box of `aspect` shows, zoomed in `zoom` times
/// on `focus` and kept inside it, as `[left, top, width, height]` fractions.
pub fn crop_of(width: f64, height: f64, focus: (f64, f64), zoom: f64, aspect: f64) -> [f64; 4] {
    let (width, height, zoom) = (width.max(1e-9), height.max(1e-9), zoom.max(1e-9));
    let wide = width / height > aspect;
    let w = (if wide { aspect * height / width } else { 1.0 }) / zoom;
    let h = (if wide { 1.0 } else { width / (aspect * height) }) / zoom;
    let clamp = |at: f64, size: f64| (at - size / 2.0).max(0.0).min(1.0 - size);
    [clamp(focus.0, w), clamp(focus.1, h), w, h]
}

/// `sizeOf`: as big as the box allows at the picture's shape, and never past its own size once known.
pub fn fit(box_w: f64, box_h: f64, width: f64, height: f64, known: bool) -> (f64, f64) {
    let ratio = width / height.max(1e-9);
    let w = box_w.min(box_h * ratio).min(if known { width } else { f64::INFINITY }).round();
    (w, (w / ratio).round())
}

/// The track's two stops from slide `i`: how far left the next one is, and right the previous.
pub fn offsets(widths: &[f64], i: usize) -> (f64, f64) {
    let n = widths.len().max(1);
    let w = |j: usize| widths.get(j % n).copied().unwrap_or(0.0);
    let half = w(i) / 2.0 + GAP;
    (half + w(i + 1) / 2.0, half + w(i + n - 1) / 2.0)
}

fn bezier(b: [f64; 4], t: f64) -> f64 {
    let at = |a: f64, c: f64, s: f64| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * c + s * s * s;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if at(b[0], b[2], mid) < t { lo = mid } else { hi = mid }
    }
    at(b[1], b[3], (lo + hi) / 2.0)
}

/// motion's spring with mass 1, `d0` from its target and moving at `v0`: where it is `t` seconds
/// in, how fast it moves, and whether it has settled.
pub fn spring(d0: f64, v0: f64, stiffness: f64, damping: f64, t: f64) -> (f64, f64, bool) {
    let w = stiffness.sqrt();
    let zeta = damping / (2.0 * w);
    let (d, v) = if zeta < 1.0 {
        let wd = w * (1.0 - zeta * zeta).sqrt();
        let (a, b) = (d0, (v0 + zeta * w * d0) / wd);
        let e = (-zeta * w * t).exp();
        let (c, s) = ((wd * t).cos(), (wd * t).sin());
        (e * (a * c + b * s), e * ((b * wd - a * zeta * w) * c - (a * wd + b * zeta * w) * s))
    } else {
        // Critical: the two springs used here sit at or just past it.
        let b = v0 + w * d0;
        let e = (-w * t).exp();
        (e * (d0 + b * t), e * (b - w * (d0 + b * t)))
    };
    (d, v, d.abs() < 0.5 && v.abs() < 10.0)
}

#[derive(Debug, Clone, Copy)]
enum Anim {
    /// One eased glide to `to`.
    Glide { from: f64, to: f64, start: f64, ms: f64 },
    /// A flick or a let-go: a spring to `to` that starts at `v0`.
    Spring { from: f64, to: f64, v0: f64, start: f64, stiffness: f64, damping: f64 },
    /// `strip`: past several slides on one glide, `steps` long.
    Strip { dir: i8, steps: usize, passed: usize, start: f64, ms: f64 },
}

/// `useTrack`: which slide is in the middle and where the strip sits. `x` is the strip's offset
/// from that slide's own place; each move ends by renumbering so `x` comes back to 0.
#[derive(Debug, Clone)]
pub struct Track {
    pub n: usize,
    pub index: usize,
    pub x: f64,
    anim: Option<Anim>,
    /// The move's direction while a glide or flick is under way, or 0 for a spring back.
    dir: i8,
    heading: Option<usize>,
    queued: Option<usize>,
    base: f64,
    rebased: bool,
    /// Reduced motion: moves switch straight away.
    pub still: bool,
}

impl Track {
    pub fn new(n: usize, start: usize) -> Self {
        Track { n: n.max(1), index: start.min(n.saturating_sub(1)), x: 0.0, anim: None, dir: 0, heading: None, queued: None, base: 0.0, rebased: false, still: false }
    }

    pub fn many(&self) -> bool {
        self.n > 1
    }

    pub fn moving(&self) -> bool {
        self.anim.is_some()
    }

    fn step(&self, i: usize, dir: i8) -> usize {
        if dir > 0 { (i + 1) % self.n } else { (i + self.n - 1) % self.n }
    }

    /// `moveOn`: the next or previous slide becomes the middle one, and `x` shifts by the stop so
    /// nothing moves on screen.
    fn move_on(&mut self, dir: i8, offsets: &dyn Fn(usize) -> (f64, f64)) {
        let (next, prev) = offsets(self.index);
        self.x += if dir > 0 { next } else { -prev };
        self.base += if dir > 0 { next } else { -prev };
        self.index = self.step(self.index, dir);
    }

    fn settle(&mut self, dir: i8, velocity: Option<f64>, now: f64, offsets: &dyn Fn(usize) -> (f64, f64)) {
        let (next, prev) = offsets(self.index);
        let to = if dir > 0 { -next } else { prev };
        self.dir = dir;
        self.heading = Some(self.step(self.index, dir));
        self.anim = Some(match velocity {
            None => Anim::Glide { from: self.x, to, start: now, ms: GLIDE_MS },
            Some(v0) => Anim::Spring { from: self.x, to, v0, start: now, stiffness: 260.0, damping: 34.0 },
        });
    }

    /// `show`: to slide `to` the short way round, queued if a move is under way.
    pub fn show(&mut self, to: usize, now: f64, offsets: &dyn Fn(usize) -> (f64, f64)) {
        if !self.many() {
            return;
        }
        if self.still {
            return self.jump(to);
        }
        if self.anim.is_some() && self.dir != 0 {
            self.queued = Some(to);
            return;
        }
        if to == self.index {
            return;
        }
        let ahead = (to + self.n - self.index) % self.n;
        let behind = (self.index + self.n - to) % self.n;
        let dir = if ahead <= behind { 1 } else { -1 };
        let steps = ahead.min(behind);
        if steps == 1 {
            self.settle(dir, None, now, offsets);
        } else {
            self.dir = dir;
            self.heading = Some(to);
            self.anim = Some(Anim::Strip { dir, steps, passed: 0, start: now, ms: (560.0 + 100.0 * (steps - 1) as f64).min(1400.0) });
        }
    }

    /// `go`: one on from wherever it's already going.
    pub fn go(&mut self, step: i8, now: f64, offsets: &dyn Fn(usize) -> (f64, f64)) {
        let from = self.queued.or(self.heading).unwrap_or(self.index);
        self.show(self.step(from, step), now, offsets);
    }

    pub fn jump(&mut self, to: usize) {
        self.anim = None;
        self.dir = 0;
        self.heading = None;
        self.queued = None;
        self.x = 0.0;
        self.index = to % self.n;
    }

    /// `panStart`: a press stops whatever was moving, where it was.
    pub fn pan_start(&mut self) {
        if !self.many() {
            return;
        }
        self.anim = None;
        self.dir = 0;
        self.heading = None;
        self.queued = None;
        self.base = self.x;
        self.rebased = false;
    }

    /// `pan`: dragged `offset_x` from the press. Past a neighbour's stop it becomes the middle.
    pub fn pan(&mut self, offset_x: f64, offsets: &dyn Fn(usize) -> (f64, f64)) {
        if !self.many() {
            return;
        }
        let (next, prev) = offsets(self.index);
        let at = self.base + offset_x;
        self.x = at;
        if !self.rebased && at <= -next {
            self.rebased = true;
            self.move_on(1, offsets);
        } else if !self.rebased && at >= prev {
            self.rebased = true;
            self.move_on(-1, offsets);
        }
    }

    /// `panEnd`: let go at `velocity_x` px/s. It coasts a quarter second and settles on the stop
    /// nearest where that would land.
    pub fn pan_end(&mut self, velocity_x: f64, now: f64, offsets: &dyn Fn(usize) -> (f64, f64)) {
        if !self.many() {
            return;
        }
        let (next, prev) = offsets(self.index);
        if self.still {
            match () {
                _ if self.x < -next / 3.0 => self.jump(self.step(self.index, 1)),
                _ if self.x > prev / 3.0 => self.jump(self.step(self.index, -1)),
                _ => self.x = 0.0,
            }
            return;
        }
        let coast = self.x + velocity_x * 0.25;
        let stops = [(1i8, -next), (0, 0.0), (-1, prev)];
        let (dir, _) = stops.into_iter().fold((0i8, f64::INFINITY), |best, (d, at)| if (at - coast).abs() < best.1 { (d, (at - coast).abs()) } else { best });
        if dir == 0 {
            self.dir = 0;
            self.anim = Some(Anim::Spring { from: self.x, to: 0.0, v0: velocity_x, start: now, stiffness: 400.0, damping: 40.0 });
        } else {
            self.settle(dir, Some(velocity_x), now, offsets);
        }
    }

    /// Moves `x` on to `now`, finishing a move when it lands. True while it's still moving.
    pub fn tick(&mut self, now: f64, offsets: &dyn Fn(usize) -> (f64, f64)) -> bool {
        let Some(anim) = self.anim else { return false };
        let done = match anim {
            Anim::Glide { from, to, start, ms } => {
                let t = ((now - start) / ms).clamp(0.0, 1.0);
                self.x = from + (to - from) * bezier(GLIDE, t);
                t >= 1.0
            }
            Anim::Spring { from, to, v0, start, stiffness, damping } => {
                let (d, _, rest) = spring(from - to, v0, stiffness, damping, (now - start) / 1000.0);
                self.x = if rest { to } else { to + d };
                rest
            }
            Anim::Strip { dir, steps, mut passed, start, ms } => {
                let p = steps as f64 * bezier(GLIDE, ((now - start) / ms).clamp(0.0, 1.0));
                while (p.floor() as usize) > passed && passed < steps - 1 {
                    passed += 1;
                    self.index = self.step(self.index, dir);
                }
                let (next, prev) = offsets(self.index);
                self.x = -f64::from(dir) * (p - passed as f64) * if dir > 0 { next } else { prev };
                self.anim = Some(Anim::Strip { dir, steps, passed, start, ms });
                p >= steps as f64
            }
        };
        if done {
            self.anim = None;
            let dir = self.dir;
            self.dir = 0;
            self.heading = None;
            if dir != 0 {
                self.move_on(dir, offsets);
                self.x = 0.0;
            }
            if let Some(to) = self.queued.take() {
                self.show(to, now, offsets);
            }
        }
        self.anim.is_some()
    }
}

/// `maxZoom`'s default, and how far a click zooms.
pub const MAX_ZOOM: f64 = 8.0;
pub const CLICK_ZOOM: f64 = 2.5;
/// Pull this far, or let go this fast, and it closes.
pub const DISMISS: f64 = 120.0;
pub const DISMISS_SPEED: f64 = 800.0;
/// The arrow keys' pan while zoomed in.
pub const KEY_PAN: f64 = 80.0;

/// `clampPan`: a `w`×`h` picture at `s` inside a `bw`×`bh` box can't be panned past its edges.
pub fn clamp_pan(s: f64, x: f64, y: f64, (w, h): (f64, f64), (bw, bh): (f64, f64)) -> (f64, f64) {
    let mx = ((w * s - bw) / 2.0).max(0.0);
    let my = ((h * s - bh) / 2.0).max(0.0);
    (x.clamp(-mx, mx), y.clamp(-my, my))
}

/// `zoomAround`: the pan that keeps the point `(px, py)` from the box's centre still while the
/// zoom goes from `s0` (panned `x`, `y`) to `s`. Clamp it after.
pub fn zoom_around(s0: f64, (x, y): (f64, f64), s: f64, (px, py): (f64, f64)) -> (f64, f64) {
    let (qx, qy) = ((px - x) / s0, (py - y) / s0);
    (px - qx * s, py - qy * s)
}

/// The Ctrl+wheel zoom for a browser-style `delta_y`.
pub fn wheel_zoom(s: f64, delta_y: f64) -> f64 {
    (s * (-delta_y * 0.0025).exp()).clamp(1.0, MAX_ZOOM)
}

/// `wheelSwipe`: sideways scrolling, or Shift and the wheel, drags the track, and it's let go
/// 120ms after the last event. Deltas are the browser's: positive is right and down.
#[derive(Debug, Default, Clone)]
pub struct WheelSwipe {
    offset: f64,
    active: bool,
    last: f64,
    velocity: f64,
}

impl WheelSwipe {
    /// Takes the event when it's sideways, and says so.
    pub fn wheel(&mut self, dx: f64, dy: f64, shift: bool, now: f64, track: &mut Track, offsets: &dyn Fn(usize) -> (f64, f64)) -> bool {
        let dx = if dx != 0.0 { dx } else if shift { dy } else { 0.0 };
        if !track.many() || dx == 0.0 || dx.abs() <= if shift { 0.0 } else { dy.abs() } {
            return false;
        }
        if !self.active {
            *self = WheelSwipe { active: true, ..Default::default() };
            track.pan_start();
        } else if now > self.last {
            self.velocity = -dx / (now - self.last) * 1000.0;
        }
        self.last = now;
        self.offset -= dx;
        track.pan(self.offset, offsets);
        true
    }

    /// Lets go once the events stop. True while it's still holding the track.
    pub fn tick(&mut self, now: f64, track: &mut Track, offsets: &dyn Fn(usize) -> (f64, f64)) -> bool {
        if self.active && now - self.last >= 120.0 {
            self.active = false;
            track.pan_end(self.velocity, now, offsets);
        }
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn even(_: usize) -> (f64, f64) {
        (1000.0, 1000.0)
    }

    fn run(t: &mut Track, from: f64, to: f64) {
        let mut now = from;
        while now <= to {
            t.tick(now, &even);
            now += 16.0;
        }
    }

    #[test]
    fn crops_and_fits_as_the_package_does() {
        assert_eq!(crop_of(2000.0, 1000.0, (0.5, 0.5), 1.0, 1.0), [0.25, 0.0, 0.5, 1.0]);
        assert_eq!(crop_of(2000.0, 1000.0, (0.0, 0.5), 1.0, 1.0)[0], 0.0);
        assert_eq!(fit(800.0, 600.0, 4000.0, 2000.0, true), (800.0, 400.0));
        assert_eq!(fit(800.0, 600.0, 200.0, 100.0, true), (200.0, 100.0));
        assert_eq!(offsets(&[600.0, 400.0, 200.0], 0), (300.0 + 48.0 + 200.0, 300.0 + 48.0 + 100.0));
    }

    #[test]
    fn glides_wraps_and_queues() {
        let mut t = Track::new(3, 0);
        t.go(1, 0.0, &even);
        t.go(1, 10.0, &even);
        run(&mut t, 0.0, 600.0);
        assert_eq!(t.index, 1);
        run(&mut t, 600.0, 1300.0);
        assert_eq!((t.index, t.x), (2, 0.0));
        t.go(-1, 2000.0, &even);
        t.go(-1, 2000.0, &even);
        t.go(-1, 2000.0, &even);
        run(&mut t, 2000.0, 4000.0);
        assert_eq!(t.index, 2, "three back round three slides lands where it began");
        t.show(0, 5000.0, &even);
        run(&mut t, 5000.0, 6000.0);
        assert_eq!((t.index, t.x), (0, 0.0));
    }

    #[test]
    fn a_drag_rebases_and_a_flick_carries_on() {
        let mut t = Track::new(5, 2);
        t.pan_start();
        t.pan(-1100.0, &even);
        assert_eq!(t.index, 3, "past the next stop it's the middle one");
        assert_eq!(t.x, -100.0);
        t.pan_end(0.0, 0.0, &even);
        run(&mut t, 0.0, 2000.0);
        assert_eq!((t.index, t.x), (3, 0.0));
        t.pan_start();
        t.pan(-300.0, &even);
        t.pan_end(-3000.0, 3000.0, &even);
        run(&mut t, 3000.0, 5000.0);
        assert_eq!((t.index, t.x), (4, 0.0), "a quick flick goes on");
        t.pan_start();
        t.pan(200.0, &even);
        t.pan_end(0.0, 6000.0, &even);
        run(&mut t, 6000.0, 8000.0);
        assert_eq!((t.index, t.x), (4, 0.0), "a short drag springs back");
    }

    #[test]
    fn zooms_around_a_point_and_stays_inside() {
        assert_eq!(clamp_pan(1.0, 50.0, 0.0, (400.0, 300.0), (800.0, 600.0)), (0.0, 0.0));
        assert_eq!(clamp_pan(2.0, 500.0, -500.0, (400.0, 300.0), (400.0, 300.0)), (200.0, -150.0));
        // The point 100px right of centre stays put going from 1x to 2.5x.
        let (x, _) = zoom_around(1.0, (0.0, 0.0), 2.5, (100.0, 0.0));
        assert!((x - (100.0 - 100.0 * 2.5)).abs() < 1e-9);
        assert_eq!(wheel_zoom(1.0, 1000.0), 1.0);
        assert!(wheel_zoom(1.0, -100.0) > 1.0);
    }

    #[test]
    fn sideways_scroll_drags_the_track() {
        let mut t = Track::new(3, 0);
        let mut w = WheelSwipe::default();
        assert!(!w.wheel(0.0, 40.0, false, 0.0, &mut t, &even), "up and down isn't a swipe");
        for i in 0..20 {
            assert!(w.wheel(60.0, 2.0, false, f64::from(i) * 16.0, &mut t, &even));
        }
        assert_eq!(t.index, 1, "1200px sideways passed the next stop");
        assert!(!w.tick(500.0, &mut t, &even));
        run(&mut t, 500.0, 2500.0);
        assert_eq!(t.x, 0.0);
    }

    #[test]
    fn springs_start_at_their_velocity() {
        let (d, v, _) = spring(-100.0, 500.0, 260.0, 34.0, 0.0);
        assert!((d + 100.0).abs() < 1e-9 && (v - 500.0).abs() < 1e-6);
        assert!(spring(-100.0, 0.0, 400.0, 40.0, 2.0).2);
    }
}
