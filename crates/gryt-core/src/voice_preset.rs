//! The client's `voicePreset.ts`: each preset is a setting of the three
//! processing switches, eSports mode is its own, and anything else is Custom.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoicePreset {
    Quality,
    LowLatency,
    Esports,
    Custom,
}

impl VoicePreset {
    pub fn id(self) -> &'static str {
        match self {
            VoicePreset::Quality => "quality",
            VoicePreset::LowLatency => "low_latency",
            VoicePreset::Esports => "esports",
            VoicePreset::Custom => "custom",
        }
    }
}

/// rnnoise, auto gain and the compressor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switches {
    pub rnnoise: bool,
    pub auto_gain: bool,
    pub compressor: bool,
}

pub const QUALITY: Switches = Switches { rnnoise: true, auto_gain: false, compressor: true };
pub const LOW_LATENCY: Switches = Switches { rnnoise: false, auto_gain: false, compressor: false };
/// Low latency also takes the direct path: no gate, and the microphone's own volume.
pub const LOW_LATENCY_GATE: f64 = 0.0;
pub const LOW_LATENCY_VOLUME: f64 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetInputs {
    pub switches: Switches,
    pub esports: bool,
    pub noise_gate: f64,
    pub mic_volume: f64,
    pub push_to_talk: bool,
}

/// `presetOf`.
pub fn preset_of(s: &PresetInputs) -> VoicePreset {
    if s.esports {
        return VoicePreset::Esports;
    }
    if s.switches == QUALITY {
        return VoicePreset::Quality;
    }
    let gate_off = s.push_to_talk || s.noise_gate == LOW_LATENCY_GATE;
    if s.switches == LOW_LATENCY && gate_off && s.mic_volume == LOW_LATENCY_VOLUME {
        return VoicePreset::LowLatency;
    }
    VoicePreset::Custom
}
