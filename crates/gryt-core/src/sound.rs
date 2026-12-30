use crate::lang::{Msg, msg};
pub const MESSAGE_SOUNDS: [(&str, Msg); 7] = [
    ("click", msg("Click")),
    ("chime", msg("Chime")),
    ("soft", msg("Soft")),
    ("bright", msg("Bright")),
    ("boing", msg("Boing")),
    ("scanner", msg("Scanner")),
    ("microwave", msg("Microwave")),
];

pub const RINGTONES: [(&str, Msg); 6] = [
    ("classic", msg("Classic")),
    ("bright", msg("Bright")),
    ("warm", msg("Warm")),
    ("nineties", msg("Nineties")),
    ("desk-phone", msg("Desk phone")),
    ("old-phone", msg("Old phone")),
];

pub const VOICE_INSTRUMENTS: [(&str, Msg); 24] = [
    ("marimba", msg("Marimba")),
    ("grand-piano", msg("Grand piano")),
    ("bright-piano", msg("Bright piano")),
    ("upright-piano", msg("Upright piano")),
    ("celesta", msg("Celesta")),
    ("music-box", msg("Music box")),
    ("vibraphone", msg("Vibraphone")),
    ("xylophone", msg("Xylophone")),
    ("kalimba", msg("Kalimba")),
    ("woodblock", msg("Woodblock")),
    ("harp", msg("Harp")),
    ("electric-guitar", msg("Electric guitar")),
    ("fiddle", msg("Fiddle")),
    ("accordion", msg("Accordion")),
    ("harmonica", msg("Harmonica")),
    ("flute", msg("Flute")),
    ("pan-flute", msg("Pan flute")),
    ("recorder", msg("Recorder")),
    ("ocarina", msg("Ocarina")),
    ("bottle", msg("Bottle")),
    ("clarinet", msg("Clarinet")),
    ("soprano-sax", msg("Soprano sax")),
    ("tuba", msg("Tuba")),
    ("space-voice", msg("Space voice")),
];

const PREFIX: &str = "preset:";

pub fn preset_value(id: &str) -> String {
    format!("{PREFIX}{id}")
}

pub fn preset_id_of(value: Option<&str>) -> Option<&str> {
    value?.strip_prefix(PREFIX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    Preset(&'static str),
    File(String),
}

pub fn resolve_sound(value: Option<&str>, presets: &[(&'static str, &'static str)]) -> Sound {
    let first = Sound::Preset(presets[0].0);
    let Some(value) = value.filter(|v| !v.is_empty()) else { return first };
    match preset_id_of(Some(value)) {
        None => Sound::File(value.to_string()),
        Some(id) => presets.iter().find(|(p, _)| *p == id).map_or(first, |(p, _)| Sound::Preset(p)),
    }
}

fn js_clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v.is_nan() || lo.is_nan() || hi.is_nan() {
        return f64::NAN;
    }
    v.min(hi).max(lo)
}

pub fn slider_to_gain(slider_percent: f64, max: f64) -> f64 {
    let t = js_clamp(slider_percent / max, 0.0, 1.0);
    t * t * t * (max / 100.0)
}

pub fn gain_to_slider(gain: f64, max: f64) -> f64 {
    let scale = max / 100.0;
    if scale == 0.0 {
        return 0.0;
    }
    js_clamp(crate::js::round((gain / scale).cbrt() * max), 0.0, max)
}

pub const MAX_VOLUME_PERCENT: f64 = 200.0;

pub fn slider_to_output_gain(slider_percent: f64) -> f64 {
    js_clamp(slider_percent, 0.0, MAX_VOLUME_PERCENT) / 100.0
}
