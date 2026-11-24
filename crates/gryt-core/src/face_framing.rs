//! `faceFraming` and `useVideoFraming`'s numbers: where a face sits in a camera, as fractions of
//! width and height, and when a new look is trusted enough to move everyone's crop.

pub const CENTRED: (f64, f64) = (0.5, 0.5);
/// Below this a detection isn't trusted to move anyone's crop.
pub const MIN_CONFIDENCE: f64 = 0.5;
/// How many of a look's frames must find a face before the crop may move.
pub const MIN_SAMPLES: usize = 3;
pub const SAMPLE_COUNT: usize = 10;
pub const SAMPLE_INTERVAL_MS: u64 = 180;
/// Cameras open dark and settle over the first few hundred milliseconds.
pub const WARMUP_MS: u64 = 300;
pub const FOLLOW_MS: u64 = 5000;
/// Sent again this often, unchanged, so whoever joins late doesn't see a centred crop.
pub const REPUBLISH_MS: u64 = 15000;
/// Below this the crop stays put, so breathing and small shifts don't make the tile drift.
pub const FOLLOW_DEADZONE: f64 = 0.06;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub x: f64,
    pub y: f64,
    pub score: f64,
}

/// `combineSamples`: the median of the frames that found a face, or None if too few did.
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

/// Whether a follow-up look moved far enough to send.
pub fn moved(found: (f64, f64), now: (f64, f64)) -> bool {
    (found.0 - now.0).hypot(found.1 - now.1) >= FOLLOW_DEADZONE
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
}
