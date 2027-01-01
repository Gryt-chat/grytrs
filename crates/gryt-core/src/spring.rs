#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
}

const fn preset(stiffness: f64, damping: f64) -> Preset {
    Preset { stiffness, damping, mass: 1.0 }
}

pub const PANEL: Preset = preset(380.0, 34.0);
pub const SNAPPY: Preset = preset(520.0, 34.0);
pub const LIST: Preset = preset(350.0, 30.0);
pub const BOUNCY: Preset = preset(500.0, 25.0);
pub const QUICK: Preset = preset(1400.0, 75.0);
pub const SLIDER: Preset = preset(900.0, 60.0);
pub const LEVEL: Preset = preset(1600.0, 80.0);
pub const CALL: Preset = preset(300.0, 30.0);
pub const CALL_LANDING: Preset = preset(300.0, 34.641016151377546);

static REDUCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_reduced(on: bool) {
    REDUCED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCED.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f64,
    pub velocity: f64,
    pub target: f64,
    pub preset: Preset,
    rest: (f64, f64),
}

impl Spring {
    pub fn new(value: f64, preset: Preset) -> Self {
        Self { value, velocity: 0.0, target: value, preset, rest: rest_for(0.0) }
    }

    pub fn set_target(&mut self, target: f64) {
        if target != self.target {
            self.target = target;
            self.rest = rest_for(target - self.value);
        }
    }

    pub fn at(&self, dt: f64) -> (f64, f64) {
        if self.is_settled() || reduced() {
            return (self.target, 0.0);
        }
        let (d, v) = solve(self.value - self.target, self.velocity, self.preset, dt.max(0.0));
        if d.abs() < self.rest.0 && v.abs() < self.rest.1 { (self.target, 0.0) } else { (self.target + d, v) }
    }

    pub fn step(&mut self, dt: f64) -> bool {
        (self.value, self.velocity) = self.at(dt);
        !self.is_settled()
    }

    pub fn is_settled(&self) -> bool {
        self.value == self.target && self.velocity == 0.0
    }

    pub fn carry(&mut self, speed: f64) {
        let gap = self.target - self.value;
        let most = (self.preset.stiffness / self.preset.mass).sqrt() * gap.abs();
        self.velocity = if speed * gap > 0.0 { speed.clamp(-most, most) } else { 0.0 };
    }

    pub fn step_landing(&mut self, dt: f64) -> bool {
        let side = self.value - self.target;
        self.step(dt);
        if side * (self.value - self.target) < 0.0 {
            self.value = self.target;
            self.velocity = 0.0;
        }
        !self.is_settled()
    }
}

fn rest_for(distance: f64) -> (f64, f64) {
    if distance.abs() < 5.0 { (0.005, 0.01) } else { (0.5, 2.0) }
}

fn solve(d0: f64, v0: f64, p: Preset, t: f64) -> (f64, f64) {
    let w = (p.stiffness / p.mass).sqrt();
    let zeta = p.damping / (2.0 * (p.stiffness * p.mass).sqrt());
    if (zeta - 1.0).abs() < 1e-9 {
        let b = v0 + w * d0;
        let e = (-w * t).exp();
        return (e * (d0 + b * t), e * (b - w * (d0 + b * t)));
    }
    if zeta < 1.0 {
        let wd = w * (1.0 - zeta * zeta).sqrt();
        let (a, b) = (d0, (v0 + zeta * w * d0) / wd);
        let e = (-zeta * w * t).exp();
        let (c, s) = ((wd * t).cos(), (wd * t).sin());
        return (e * (a * c + b * s), e * ((b * wd - a * zeta * w) * c - (a * wd + b * zeta * w) * s));
    }
    let r = w * (zeta * zeta - 1.0).sqrt();
    let (r1, r2) = (-zeta * w + r, -zeta * w - r);
    let c2 = (v0 - r1 * d0) / (r2 - r1);
    let c1 = d0 - c2;
    let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
    (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: f64 = 0.5;

    fn run(preset: Preset, gaps: impl Iterator<Item = f64>, until: f64) -> Vec<(f64, f64)> {
        let mut s = Spring::new(0.0, preset);
        s.set_target(300.0);
        let (mut t, mut out) = (0.0, vec![]);
        for dt in gaps {
            if t >= until {
                break;
            }
            s.step(dt);
            t += dt;
            out.push((t, s.value));
        }
        out
    }

    fn exact(preset: Preset, t: f64) -> f64 {
        let mut s = Spring::new(0.0, preset);
        s.set_target(300.0);
        s.at(t).0
    }

    #[test]
    fn every_refresh_rate_and_uneven_gaps_trace_the_same_curve() {
        for preset in [PANEL, SNAPPY, LIST, BOUNCY, QUICK, SLIDER, LEVEL, CALL, CALL_LANDING] {
            for hz in [60.0, 120.0, 144.0, 240.0] {
                for (t, v) in run(preset, std::iter::repeat(1.0 / hz), 1.0) {
                    assert!((v - exact(preset, t)).abs() < REST, "{hz} Hz at {t}");
                }
            }
            let uneven = [0.004, 0.016, 0.0042, 0.033, 0.007, 0.1, 0.0041].into_iter().cycle();
            for (t, v) in run(preset, uneven, 1.0) {
                assert!((v - exact(preset, t)).abs() < REST, "uneven at {t}");
            }
        }
    }

    #[test]
    fn a_release_never_passes_where_it_lands() {
        let releases = [(1500.0, 1516.0, 8000.0), (452.0, 464.0, 8000.0), (1173.0, 1516.0, 8000.0), (100.0, 0.0, -8000.0), (800.0, 0.0, -3000.0), (600.0, 464.0, -8000.0)];
        for (from, to, speed) in releases {
            for hz in [60.0, 144.0, 240.0] {
                let mut s = Spring::new(from, CALL_LANDING);
                s.set_target(to);
                s.carry(speed);
                let mut t = 0.0;
                while t < 3.0 && s.step_landing(1.0 / hz) {
                    let past = (to - s.value) * (from - to).signum();
                    assert!(past <= 2.0, "{from} to {to} at {speed} px/s, {hz} Hz: {}", s.value);
                    t += 1.0 / hz;
                }
                assert!(s.is_settled(), "{from} to {to} at {hz} Hz");
            }
        }
    }

    #[test]
    fn a_landing_eases_in_without_ever_crossing_its_target() {
        for (from, to, speed) in [(316.0, 464.0, 2000.0), (1173.0, 1516.0, 8000.0), (200.0, 0.0, 0.0)] {
            let mut s = Spring::new(from, CALL_LANDING);
            s.set_target(to);
            s.carry(speed);
            for _ in 0..720 {
                let (value, _) = s.at(1.0 / 240.0);
                assert!((to - value) * (from - to).signum() <= 1e-6, "{from} to {to}: {value}");
                s.step(1.0 / 240.0);
            }
        }
    }

    #[test]
    fn a_release_only_keeps_speed_toward_where_it_lands_and_no_more_than_the_gap_allows() {
        let mut s = Spring::new(436.0, CALL);
        s.set_target(464.0);
        s.carry(-500.0);
        assert_eq!(s.velocity, 0.0);
        s.carry(8000.0);
        assert!((s.velocity - 300f64.sqrt() * 28.0).abs() < 1e-9);
        s.carry(100.0);
        assert_eq!(s.velocity, 100.0);
    }

    #[test]
    fn it_settles_on_the_target() {
        for preset in [PANEL, SNAPPY, LIST, BOUNCY, QUICK, SLIDER, LEVEL, CALL, CALL_LANDING] {
            let mut s = Spring::new(0.0, preset);
            s.set_target(1.0);
            let mut frames = 0;
            while s.step(1.0 / 240.0) {
                frames += 1;
                assert!(frames < 240 * 3, "{preset:?} still moving after 3s");
            }
            assert_eq!((s.value, s.velocity), (1.0, 0.0));
        }
    }

    #[test]
    fn critically_damped_never_overshoots() {
        let critical = Preset { stiffness: 400.0, damping: 40.0, mass: 1.0 };
        for p in [critical, QUICK, SLIDER, LEVEL, Preset { stiffness: 200.0, damping: 60.0, mass: 2.0 }] {
            let mut s = Spring::new(0.0, p);
            s.set_target(100.0);
            while s.step(1.0 / 144.0) {
                assert!(s.value <= 100.0, "{p:?} went past to {}", s.value);
            }
        }
        let mut s = Spring::new(0.0, BOUNCY);
        s.set_target(100.0);
        let mut peak = 0.0f64;
        while s.step(1.0 / 144.0) {
            peak = peak.max(s.value);
        }
        assert!(peak > 100.0, "the bouncy one does bounce");
    }

    #[test]
    fn a_long_frame_lands_without_overshoot() {
        for p in [SLIDER, LEVEL] {
            let mut s = Spring::new(0.0, p);
            s.set_target(1.0);
            s.step(0.05);
            let early = s.value;
            s.step(0.5);
            assert!(early > 0.0 && s.value >= early && s.value <= 1.0, "{p:?} at {}", s.value);
            s.set_target(0.0);
            s.step(5.0);
            assert_eq!((s.value, s.velocity), (0.0, 0.0));
        }
    }

    #[test]
    fn a_new_target_keeps_the_velocity() {
        let mut s = Spring::new(0.0, PANEL);
        s.set_target(1.0);
        s.step(0.05);
        let v = s.velocity;
        assert!(v > 0.0);
        s.set_target(0.0);
        assert_eq!(s.velocity, v);
        s.step(1.0 / 120.0);
        assert!(s.value > 0.0 && s.velocity < v, "it carries on before turning back");
    }

    #[test]
    fn a_release_velocity_carries_it_past_its_target() {
        let mut s = Spring::new(0.0, PANEL);
        s.velocity = 3000.0;
        assert!(!s.is_settled());
        s.step(0.03);
        assert!(s.value > 30.0, "flung out at {}", s.value);
        while s.step(1.0 / 60.0) {}
        assert_eq!(s.value, 0.0);
    }
}
