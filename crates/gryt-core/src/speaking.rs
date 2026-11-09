//! `packages/voice`'s `audio/utils/speaking.ts`, and `SpeakingHalo.tsx` over
//! it: how loud somebody is, as a number between 0 and 1, and what the disc
//! behind their avatar does with it.
//!
//! This port had its own curve — `(db + 60) / 60` — which is not Gryt's. The
//! floor and the ceiling are both different, so every halo in this client
//! was a different size from the real one at the same volume.
//! `findings/speaking-halo.md` has the arithmetic.

/// Quietest level the ring reacts to. Below this it sits at rest.
pub const VOLUME_FLOOR_DB: f32 = -55.0;

/// Where the ring reaches full size. Normal speech sits a little under this.
pub const VOLUME_CEIL_DB: f32 = -12.0;

/// How much bigger than the avatar the halo gets at full volume.
pub const HALO_MAX_SCALE: f32 = 1.32;

/// dBFS to a 0–1 ring size. Linear in dB rather than amplitude, which spends
/// its range on sounds too quiet to see and then saturates.
pub fn volume_to_level(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    ((db - VOLUME_FLOOR_DB) / (VOLUME_CEIL_DB - VOLUME_FLOOR_DB)).clamp(0.0, 1.0)
}

/// `SpeakingHalo`'s per-frame step. Quick to rise and slow to fall, so a
/// syllable shows and the gap between two does not.
pub fn smooth(current: f32, level: f32) -> f32 {
    let rate = if level > current { 0.45 } else { 0.1 };
    current + (level - current) * rate
}

/// `transform: scale(...)` on the disc.
pub fn halo_scale(level: f32) -> f32 {
    1.0 + level * (HALO_MAX_SCALE - 1.0)
}

/// `opacity` on the disc: never off, so the disc is part of the avatar
/// rather than something that appears.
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
        // Louder than the ceiling is still full rather than over.
        assert_eq!(volume_to_level(0.0), 1.0);
    }

    #[test]
    fn normal_speech_is_most_of_the_way_up() {
        // -20 dBFS is ordinary talking. The old `(db + 60) / 60` put it at
        // 0.67; Gryt's own curve puts it at 0.81.
        let level = volume_to_level(-20.0);
        assert!((level - 35.0 / 43.0).abs() < 1e-6, "{level}");
        assert!(level > 0.8, "{level}");
    }

    #[test]
    fn it_rises_four_times_faster_than_it_falls() {
        // One frame from rest towards full.
        assert!((smooth(0.0, 1.0) - 0.45).abs() < 1e-6);
        // One frame from full back towards rest.
        assert!((smooth(1.0, 0.0) - 0.9).abs() < 1e-6);
        // Already there: nothing moves.
        assert!((smooth(0.5, 0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_disc_never_disappears_and_never_doubles() {
        assert!((halo_scale(0.0) - 1.0).abs() < 1e-6);
        assert!((halo_scale(1.0) - HALO_MAX_SCALE).abs() < 1e-6);
        assert!((halo_opacity(0.0) - 0.18).abs() < 1e-6);
        assert!((halo_opacity(1.0) - 0.6).abs() < 1e-6);
    }
}
