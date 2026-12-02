pub const CENTRED: (f64, f64) = (0.5, 0.5);
pub const MIN_CONFIDENCE: f64 = 0.5;
pub const MIN_SAMPLES: usize = 3;
pub const SAMPLE_COUNT: usize = 10;
pub const SAMPLE_INTERVAL_MS: u64 = 180;
pub const WARMUP_MS: u64 = 300;
pub const FOLLOW_MS: u64 = 5000;
pub const REPUBLISH_MS: u64 = 15000;
pub const FOLLOW_DEADZONE: f64 = 0.06;
pub const LIVE_EVERY_MS: u64 = 200;
pub const LIVE_WINDOW: usize = 3;
pub const LIVE_DEADZONE: f64 = 0.01;
pub const TUNING: Tuning = Tuning { strength: 1.0, deadzone: LIVE_DEADZONE, speed: 90.0, damping: 1.0 };

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuning {
    pub strength: f64,
    pub deadzone: f64,
    pub speed: f64,
    pub damping: f64,
}

impl Tuning {
    pub fn aim(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let s = self.strength.clamp(0.0, 1.0);
        (0.5 + (x - 0.5) * s, 0.5 + (y - 0.5) * s)
    }

    pub fn glide(&self) -> crate::spring::Preset {
        let stiffness = self.speed.max(1.0);
        crate::spring::Preset { stiffness, damping: 2.0 * stiffness.sqrt() * self.damping.max(0.05), mass: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub x: f64,
    pub y: f64,
    pub score: f64,
}

pub fn combine(samples: &[Sample]) -> Option<(f64, f64)> {
    let usable: Vec<&Sample> = samples
        .iter()
        .filter(|s| s.score >= MIN_CONFIDENCE && (0.0..=1.0).contains(&s.x) && (0.0..=1.0).contains(&s.y))
        .collect();
    if usable.len() < MIN_SAMPLES {
        return None;
    }
    Some((median(usable.iter().map(|s| s.x).collect()), median(usable.iter().map(|s| s.y).collect())))
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 { values[mid] } else { (values[mid - 1] + values[mid]) / 2.0 }
}

// Framing is the face's centre. Electron still reads it as CSS object-position, which never reaches the edge.
pub fn crop_start(centre: f64, visible: f64) -> f64 {
    let visible = visible.clamp(0.0, 1.0);
    (centre - visible / 2.0).clamp(0.0, 1.0 - visible)
}

pub fn moved(found: (f64, f64), now: (f64, f64)) -> bool {
    (found.0 - now.0).hypot(found.1 - now.1) >= FOLLOW_DEADZONE
}

#[derive(Debug, Clone, Default)]
pub struct Follow {
    recent: std::collections::VecDeque<(f64, f64)>,
    sent: Option<(f64, f64)>,
}

impl Follow {
    pub fn seen(&mut self, sample: Option<Sample>, deadzone: f64) -> Option<(f64, f64)> {
        let s = sample.filter(|s| s.score >= MIN_CONFIDENCE && (0.0..=1.0).contains(&s.x) && (0.0..=1.0).contains(&s.y))?;
        if self.recent.len() == LIVE_WINDOW {
            self.recent.pop_front();
        }
        self.recent.push_back((s.x, s.y));
        if self.recent.len() < MIN_SAMPLES {
            return None;
        }
        let at = (median(self.recent.iter().map(|p| p.0).collect()), median(self.recent.iter().map(|p| p.1).collect()));
        if self.sent.is_some_and(|was| (at.0 - was.0).hypot(at.1 - was.1) < deadzone) {
            return None;
        }
        self.sent = Some(at);
        Some(at)
    }

    pub fn current(&self) -> Option<(f64, f64)> {
        self.sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64, y: f64, score: f64) -> Sample {
        Sample { x, y, score }
    }

    #[test]
    fn too_few_faces_is_no_answer() {
        assert_eq!(combine(&[s(0.3, 0.4, 0.9), s(0.3, 0.4, 0.9)]), None);
        assert_eq!(combine(&[s(0.3, 0.4, 0.9), s(0.3, 0.4, 0.9), s(0.3, 0.4, 0.4)]), None);
        assert_eq!(combine(&[s(0.3, 0.4, 0.9), s(0.3, 0.4, 0.9), s(1.2, 0.4, 0.9)]), None);
    }

    #[test]
    fn the_answer_is_the_median_each_way() {
        assert_eq!(combine(&[s(0.2, 0.1, 0.9), s(0.4, 0.9, 0.9), s(0.3, 0.5, 0.9)]), Some((0.3, 0.5)));
        assert_eq!(combine(&[s(0.2, 0.2, 0.9), s(0.4, 0.4, 0.9), s(0.3, 0.3, 0.9), s(0.5, 0.5, 0.9)]), Some((0.35, 0.35)));
    }

    #[test]
    fn small_moves_stay_put() {
        assert!(!moved((0.52, 0.53), CENTRED));
        assert!(moved((0.56, 0.5), CENTRED));
    }

    #[test]
    fn following_waits_for_three_faces_then_moves_past_the_deadzone() {
        let mut f = Follow::default();
        assert_eq!(f.seen(Some(s(0.3, 0.4, 0.9)), LIVE_DEADZONE), None);
        assert_eq!(f.seen(None, LIVE_DEADZONE), None);
        assert_eq!(f.seen(Some(s(0.3, 0.4, 0.9)), LIVE_DEADZONE), None);
        assert_eq!(f.seen(Some(s(0.3, 0.4, 0.9)), LIVE_DEADZONE), Some((0.3, 0.4)));
        assert_eq!(f.seen(Some(s(0.305, 0.4, 0.9)), LIVE_DEADZONE), None);
        for _ in 0..3 {
            f.seen(Some(s(0.6, 0.4, 0.9)), LIVE_DEADZONE);
        }
        assert_eq!(f.current(), Some((0.6, 0.4)));
    }

    #[test]
    fn half_strength_aims_halfway_and_critical_damping_does_not_overshoot() {
        let t = Tuning { strength: 0.5, ..TUNING };
        assert_eq!(t.aim((0.1, 0.9)), (0.3, 0.7));
        let mut x = crate::spring::Spring::new(0.0, TUNING.glide());
        x.set_target(100.0);
        for _ in 0..240 {
            x.step(1.0 / 120.0);
            assert!(x.value <= 100.0 + 1e-9);
        }
        assert!(x.is_settled());
    }

    #[test]
    fn the_crop_centres_on_the_face_until_it_meets_the_edge() {
        assert!((crop_start(0.33, 0.5625) - 0.04875).abs() < 1e-9);
        assert_eq!(crop_start(0.1, 0.5625), 0.0);
        assert!((crop_start(0.95, 0.5625) - 0.4375).abs() < 1e-9);
        assert_eq!(crop_start(0.7, 1.0), 0.0);
    }

    #[test]
    fn one_stray_detection_does_not_move_the_crop() {
        let mut f = Follow::default();
        for _ in 0..5 {
            f.seen(Some(s(0.5, 0.5, 0.9)), LIVE_DEADZONE);
        }
        assert_eq!(f.seen(Some(s(0.9, 0.1, 0.9)), LIVE_DEADZONE), None);
        assert_eq!(f.current(), Some((0.5, 0.5)));
    }
}
