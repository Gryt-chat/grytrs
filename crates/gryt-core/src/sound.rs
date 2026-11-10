//! `soundPresets.ts`, `soundPresetValue.ts` and `audioVolume.ts`: the message
//! sounds and ringtones a setting can name, what a stored setting plays, and the
//! volume sliders' curves.

/// `MESSAGE_SOUNDS`, as id and label. The first is the default, stored as no choice.
pub const MESSAGE_SOUNDS: [(&str, &str); 7] = [
    ("click", "Click"),
    ("chime", "Chime"),
    ("soft", "Soft"),
    ("bright", "Bright"),
    ("boing", "Boing"),
    ("scanner", "Scanner"),
    ("microwave", "Microwave"),
];

/// `RINGTONES`, the same way.
pub const RINGTONES: [(&str, &str); 6] = [
    ("classic", "Classic"),
    ("bright", "Bright"),
    ("warm", "Warm"),
    ("nineties", "Nineties"),
    ("desk-phone", "Desk phone"),
    ("old-phone", "Old phone"),
];

const PREFIX: &str = "preset:";

/// `presetValue`: a preset kept in the same setting as an uploaded file.
pub fn preset_value(id: &str) -> String {
    format!("{PREFIX}{id}")
}

pub fn preset_id_of(value: Option<&str>) -> Option<&str> {
    value?.strip_prefix(PREFIX)
}

/// What a sound setting plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// One of the list's own, by id.
    Preset(&'static str),
    /// An uploaded file's URL, as stored.
    File(String),
}

/// `resolveSound`: an uploaded file, a preset, or the list's first. A preset id the
/// list doesn't know plays the first too.
pub fn resolve_sound(value: Option<&str>, presets: &[(&'static str, &'static str)]) -> Sound {
    let first = Sound::Preset(presets[0].0);
    let Some(value) = value.filter(|v| !v.is_empty()) else { return first };
    match preset_id_of(Some(value)) {
        None => Sound::File(value.to_string()),
        Some(id) => presets.iter().find(|(p, _)| *p == id).map_or(first, |(p, _)| Sound::Preset(p)),
    }
}

/// `Math.max(lo, Math.min(hi, v))`: a NaN anywhere comes out NaN, and a `hi` under `lo` is fine.
fn js_clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_nan() || lo.is_nan() || hi.is_nan() {
        return f64::NAN;
    }
    v.min(hi).max(lo)
}

/// `sliderToGain`: a cubic, since hearing is roughly logarithmic, keeping 0 at 0 and the top at `max / 100`.
pub fn slider_to_gain(slider_percent: f64, max: f64) -> f64 {
    let t = js_clamp(slider_percent / max, 0.0, 1.0);
    t * t * t * (max / 100.0)
}

/// `gainToSlider`, its inverse, rounded to a whole step.
pub fn gain_to_slider(gain: f64, max: f64) -> f64 {
    let scale = max / 100.0;
    if scale == 0.0 {
        return 0.0;
    }
    js_clamp(crate::js::round((gain / scale).cbrt() * max), 0.0, max)
}

/// The volume sliders' top: 200% is twice the amplitude.
pub const MAX_VOLUME_PERCENT: f64 = 200.0;

/// `sliderToOutputGain`: linear on purpose, so 100% is unity.
pub fn slider_to_output_gain(slider_percent: f64) -> f64 {
    js_clamp(slider_percent, 0.0, MAX_VOLUME_PERCENT) / 100.0
}
