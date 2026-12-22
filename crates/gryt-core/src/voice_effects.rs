#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Audio {
    pub volume: f64,
    pub noise_gate: f64,
    pub noise_gate_release_ms: f64,
    pub auto_gain: bool,
    pub auto_gain_target_db: f64,
    pub compressor: bool,
    pub compressor_amount: f64,
}

pub const DEFAULTS: Audio = Audio {
    volume: 100.0,
    noise_gate: 50.0,
    noise_gate_release_ms: 200.0,
    auto_gain: true,
    auto_gain_target_db: -20.0,
    compressor: true,
    compressor_amount: 50.0,
};

pub const MAX_VOLUME_PERCENT: f64 = 200.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effects {
    pub volume: f64,
    pub gate_threshold: f64,
    pub gate_release_ms: f64,
    pub gate_smoothing: f64,
    pub auto_gain: bool,
    pub auto_gain_target_db: f64,
    pub compressor: bool,
    pub compressor_amount: f64,
    pub limiter: bool,
}

pub fn transport_effects(a: &Audio, esports: bool) -> Effects {
    let lean = esports || (!a.auto_gain && !a.compressor);
    Effects {
        volume: a.volume,
        gate_threshold: a.noise_gate,
        gate_release_ms: a.noise_gate_release_ms,
        gate_smoothing: if esports { 0.3 } else { 0.8 },
        auto_gain: a.auto_gain && !lean,
        auto_gain_target_db: a.auto_gain_target_db,
        compressor: a.compressor && !lean,
        compressor_amount: a.compressor_amount,
        limiter: !lean,
    }
}

pub fn effect_values(e: &Effects) -> [f64; 9] {
    let b = |on: bool| if on { 1.0 } else { 0.0 };
    [e.volume, e.gate_threshold, e.gate_release_ms, e.gate_smoothing, b(e.auto_gain), e.auto_gain_target_db, b(e.compressor), e.compressor_amount, b(e.limiter)]
}

// Web zeroes the gate while eSports is on and puts the saved one back after; here the stored gate is never touched.
pub fn sent_values(a: &Audio, esports: bool) -> [f64; 9] {
    let gate = if esports { 0.0 } else { a.noise_gate };
    effect_values(&transport_effects(&Audio { noise_gate: gate, ..*a }, esports))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esports_sends_no_gate_and_leaves_the_saved_one() {
        let a = Audio { noise_gate: 50.0, ..DEFAULTS };
        assert_eq!(sent_values(&a, true)[1], 0.0);
        assert_eq!(sent_values(&a, false), effect_values(&transport_effects(&a, false)));
    }
}
