pub const MESSAGE_SOUNDS: [(&str, &str); 7] = [
    ("click", "Click"),
    ("chime", "Chime"),
    ("soft", "Soft"),
    ("bright", "Bright"),
    ("boing", "Boing"),
    ("scanner", "Scanner"),
    ("microwave", "Microwave"),
];

pub const RINGTONES: [(&str, &str); 6] = [
    ("classic", "Classic"),
    ("bright", "Bright"),
    ("warm", "Warm"),
    ("nineties", "Nineties"),
    ("desk-phone", "Desk phone"),
    ("old-phone", "Old phone"),
];

pub const VOICE_INSTRUMENTS: [(&str, &str); 24] = [
    ("marimba", "Marimba"),
    ("grand-piano", "Grand piano"),
    ("bright-piano", "Bright piano"),
    ("upright-piano", "Upright piano"),
    ("celesta", "Celesta"),
    ("music-box", "Music box"),
    ("vibraphone", "Vibraphone"),
    ("xylophone", "Xylophone"),
    ("kalimba", "Kalimba"),
    ("woodblock", "Woodblock"),
    ("harp", "Harp"),
    ("electric-guitar", "Electric guitar"),
    ("fiddle", "Fiddle"),
    ("accordion", "Accordion"),
    ("harmonica", "Harmonica"),
    ("flute", "Flute"),
    ("pan-flute", "Pan flute"),
    ("recorder", "Recorder"),
    ("ocarina", "Ocarina"),
    ("bottle", "Bottle"),
    ("clarinet", "Clarinet"),
    ("soprano-sax", "Soprano sax"),
    ("tuba", "Tuba"),
    ("space-voice", "Space voice"),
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
