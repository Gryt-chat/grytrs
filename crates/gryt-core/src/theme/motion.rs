//! `@gryt/theme`'s `motion.ts`: the motion system as numbers. The curves are
//! a solved damped spring, interpolated between samples.

/// A damped spring at ζ = 0.5591: 12% past the target, settling without a second swing.
pub const SPRING_SAMPLES: [f64; 27] = [
    0.0, 0.1217, 0.3812, 0.6579, 0.883, 1.0304, 1.1034, 1.12, 1.1025, 1.0705, 1.0376, 1.0115, 0.9949, 0.987, 0.9857, 0.9881,
    0.992, 0.9959, 0.9989, 1.0008, 1.0016, 1.0017, 1.0014, 1.0009, 1.0004, 1.0001, 1.0,
];

/// The same spring critically damped, for things that travel inside bounds.
pub const SPRING_TIGHT_SAMPLES: [f64; 27] = [
    0.0, 0.0496, 0.1585, 0.2869, 0.4135, 0.5279, 0.6263, 0.7079, 0.7741, 0.8268, 0.8681, 0.9002, 0.9249, 0.9437, 0.958,
    0.9688, 0.9768, 0.9829, 0.9874, 0.9907, 0.9932, 0.995, 0.9963, 0.9973, 0.9981, 0.9986, 1.0,
];

/// `grytDurations`, in milliseconds, in the order Gryt lists them. Each curve is
/// shaped for its length, so a duration can't change without its curve.
pub const DURATIONS: [(&str, f64); 5] = [("spring", 500.0), ("springSoft", 700.0), ("springSlow", 900.0), ("fast", 150.0), ("sweep", 1400.0)];

/// `grytScaleSteps`: how far a control scales on hover and on press.
pub const SCALE_STEPS: [(&str, f64, f64); 8] = [
    ("button", 1.03, 0.96),
    ("iconButton", 1.06, 0.94),
    ("checkbox", 1.08, 0.92),
    ("radio", 1.08, 0.92),
    ("switch", 1.05, 0.95),
    ("toggle", 1.06, 0.94),
    ("toast", 1.04, 0.96),
    ("sliderThumb", 1.12, 0.94),
];

/// How far a drawer or sheet hangs past its edge, so the spring shows no seam.
pub const DRAWER_BLEED: f64 = 64.0;

/// `sampleCurve`: the curve at `t`, interpolated linearly as CSS `linear()` does.
pub fn sample_curve(samples: &[f64], t: f64) -> f64 {
    let Some((&first, _)) = samples.split_first() else { return t };
    if t <= 0.0 {
        return first;
    }
    if t >= 1.0 {
        return samples[samples.len() - 1];
    }
    let span = (samples.len() - 1) as f64 * t;
    let index = span.floor() as usize;
    let rest = span - index as f64;
    let from = samples.get(index).copied().unwrap_or(t);
    let to = samples.get(index + 1).copied().unwrap_or(from);
    from + (to - from) * rest
}

/// `cubic-bezier(x1, y1, x2, y2)` at time `t`: x solved for `t`, then y read off.
pub fn bezier_at(b: [f64; 4], t: f64) -> f64 {
    let [x1, y1, x2, y2] = b;
    let at = |a: f64, c: f64, s: f64| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * c + s * s * s;
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if at(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    at(y1, y2, (lo + hi) / 2.0)
}

/// What `--ease-spring` is under a motion setting, at time `t`.
pub fn ease(curve: super::create::Curve, t: f64) -> f64 {
    use super::create::Curve;
    match curve {
        Curve::Spring => sample_curve(&SPRING_SAMPLES, t),
        Curve::Smooth => sample_curve(&SPRING_TIGHT_SAMPLES, t),
        Curve::Linear => t.clamp(0.0, 1.0),
        Curve::Bezier(b) => bezier_at(b, t.clamp(0.0, 1.0)),
    }
}

#[cfg(test)]
mod ease_tests {
    use super::*;
    use crate::theme::create::Curve;

    #[test]
    fn the_curves_start_and_end_where_they_should() {
        assert!((bezier_at([0.0, 0.0, 1.0, 1.0], 0.5) - 0.5).abs() < 1e-6);
        let ease_in_out = [0.42, 0.0, 0.58, 1.0];
        assert!((bezier_at(ease_in_out, 0.3) + bezier_at(ease_in_out, 0.7) - 1.0).abs() < 1e-6);
        assert!(bezier_at([0.22, 1.0, 0.36, 1.0], 0.5) > 0.9);
        for c in [Curve::Spring, Curve::Smooth, Curve::Linear, Curve::Bezier([0.22, 1.0, 0.36, 1.0])] {
            assert!(ease(c, 0.0).abs() < 1e-6, "{c:?}");
            assert!((ease(c, 1.0) - 1.0).abs() < 1e-3, "{c:?}");
        }
        assert!((1..100).any(|i| ease(Curve::Spring, i as f64 / 100.0) > 1.0), "the spring passes its target");
        assert!((1..100).all(|i| ease(Curve::Smooth, i as f64 / 100.0) <= 1.0 + 1e-9), "the tight one doesn't");
    }
}
