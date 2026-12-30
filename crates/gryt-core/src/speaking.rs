pub const VOLUME_FLOOR_DB: f32 = -55.0;

pub const VOLUME_CEIL_DB: f32 = -12.0;

pub const HALO_MAX_SCALE: f32 = 1.32;

pub fn volume_to_level(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    ((db - VOLUME_FLOOR_DB) / (VOLUME_CEIL_DB - VOLUME_FLOOR_DB)).clamp(0.0, 1.0)
}

pub fn smooth(current: f32, level: f32) -> f32 {
    let rate = if level > current { 0.45 } else { 0.1 };
    current + (level - current) * rate
}

pub fn ease(current: f32, level: f32, dt: f32) -> f32 {
    let rate: f32 = if level > current { 0.45 } else { 0.1 };
    current + (level - current) * (1.0 - (1.0 - rate).powf(dt * 60.0))
}

pub const TALK_ON: f32 = 0.25;
pub const TALK_OFF: f32 = 0.15;
pub const TALK_HOLD_MS: i64 = 300;

// On above TALK_ON, off only after TALK_HOLD_MS under TALK_OFF, so the ring doesn't blink between syllables.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Talk {
    on: bool,
    quiet_since: Option<i64>,
    seen: i64,
}

impl Talk {
    pub fn step(&mut self, level: f32, now: i64) -> bool {
        if now - self.seen > 1000 {
            (self.on, self.quiet_since) = (level > TALK_ON, None);
        }
        self.seen = now;
        if level > TALK_ON {
            (self.on, self.quiet_since) = (true, None);
        } else if level >= TALK_OFF {
            self.quiet_since = None;
        } else if self.on && now - *self.quiet_since.get_or_insert(now) >= TALK_HOLD_MS {
            (self.on, self.quiet_since) = (false, None);
        }
        self.on
    }

    pub fn ends_at(&self) -> Option<i64> {
        self.quiet_since.filter(|_| self.on).map(|q| q + TALK_HOLD_MS)
    }
}

pub fn halo_scale(level: f32) -> f32 {
    1.0 + level * (HALO_MAX_SCALE - 1.0)
}

pub fn halo_opacity(level: f32) -> f32 {
    0.18 + level * 0.42
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_nonsense_are_at_rest() {
        assert_eq!(volume_to_level(f32::NEG_INFINITY), 0.0);
        assert_eq!(volume_to_level(f32::NAN), 0.0);
        assert_eq!(volume_to_level(-100.0), 0.0);
    }

    #[test]
    fn the_floor_and_the_ceiling_are_the_ends() {
        assert_eq!(volume_to_level(VOLUME_FLOOR_DB), 0.0);
        assert_eq!(volume_to_level(VOLUME_CEIL_DB), 1.0);
        assert_eq!(volume_to_level(0.0), 1.0);
    }

    #[test]
    fn normal_speech_is_most_of_the_way_up() {
        let level = volume_to_level(-20.0);
        assert!((level - 35.0 / 43.0).abs() < 1e-6, "{level}");
        assert!(level > 0.8, "{level}");
    }

    #[test]
    fn it_rises_four_times_faster_than_it_falls() {
        assert!((smooth(0.0, 1.0) - 0.45).abs() < 1e-6);
        assert!((smooth(1.0, 0.0) - 0.9).abs() < 1e-6);
        assert!((smooth(0.5, 0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn talking_holds_through_a_dip_and_ends_after_the_hold() {
        let mut t = Talk::default();
        assert!(!t.step(0.2, 10_000));
        assert!(t.step(0.3, 10_050));
        assert!(t.step(0.2, 10_100), "between the two lines it stays on");
        assert!(t.step(0.1, 10_150), "a dip under the line is held");
        assert_eq!(t.ends_at(), Some(10_150 + TALK_HOLD_MS));
        assert!(t.step(0.3, 10_300), "a word inside the hold keeps it on");
        assert!(t.step(0.1, 10_350));
        assert!(t.step(0.1, 10_350 + TALK_HOLD_MS - 1));
        assert!(!t.step(0.1, 10_350 + TALK_HOLD_MS));
        assert_eq!(t.ends_at(), None);
    }

    #[test]
    fn a_stale_talk_starts_over_from_the_level() {
        let mut t = Talk::default();
        assert!(t.step(0.5, 1_000));
        assert!(!t.step(0.0, 5_000), "not drawn for a while, so no hold to finish");
    }

    #[test]
    fn the_disc_never_disappears_and_never_doubles() {
        assert!((halo_scale(0.0) - 1.0).abs() < 1e-6);
        assert!((halo_scale(1.0) - HALO_MAX_SCALE).abs() < 1e-6);
        assert!((halo_opacity(0.0) - 0.18).abs() < 1e-6);
        assert!((halo_opacity(1.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn the_halo_eases_the_same_at_any_frame_rate() {
        assert!((ease(0.0, 1.0, 1.0 / 60.0) - smooth(0.0, 1.0)).abs() < 1e-6);
        for (up, down) in [(1.0, 0.0), (0.0, 1.0)] {
            let at = |hz: u32| (0..hz / 4).fold(up, |v, _| ease(v, down, 1.0 / hz as f32));
            assert!((at(60) - at(240)).abs() < 1e-3);
        }
    }
}
