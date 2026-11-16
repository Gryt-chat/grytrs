//! `@gryt/voice`'s `transportEffects` and the client's `effectValues`: the
//! audio settings as the native voice helper's nine effect numbers.

/// The settings the helper's effects come from, as `useAudioSettings` keeps them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Audio {
    /// Percent, 100 unchanged, up to `MAX_VOLUME_PERCENT`.
    pub volume: f64,
    /// Percent of the meter, 0 for no gate.
    pub noise_gate: f64,
    pub noise_gate_release_ms: f64,
    pub auto_gain: bool,
    pub auto_gain_target_db: f64,
    pub compressor: bool,
    pub compressor_amount: f64,
}

/// `AUDIO_DEFAULTS`.
pub const DEFAULTS: Audio = Audio {
    volume: 50.0,
    noise_gate: 1.0,
    noise_gate_release_ms: 200.0,
    auto_gain: false,
    auto_gain_target_db: -20.0,
    compressor: true,
    compressor_amount: 50.0,
};

pub const MAX_VOLUME_PERCENT: f64 = 200.0;

/// `gv_effect_settings`, in its order.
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

/// `transportEffects`. With neither stage on, or in eSports, the path is lean: no limiter either.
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

/// `effectValues`: what follows `effects` on the line the helper reads.
pub fn effect_values(e: &Effects) -> [f64; 9] {
    let b = |on: bool| if on { 1.0 } else { 0.0 };
    [e.volume, e.gate_threshold, e.gate_release_ms, e.gate_smoothing, b(e.auto_gain), e.auto_gain_target_db, b(e.compressor), e.compressor_amount, b(e.limiter)]
}
