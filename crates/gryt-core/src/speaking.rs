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
