use crate::lang::{Msg, msg, tr};

pub const MICROPHONE: Msg = msg("Microphone");
pub const SPEAKER: Msg = msg("Speaker");
pub const DEFAULT: Msg = msg("Default");
pub const NOISE_SUPPRESSION: Msg = msg("Noise suppression");
pub const OPEN_AUDIO_SETTINGS: Msg = msg("Open audio settings");
pub const MUTED_LINE: Msg = msg("You\u{2019}re muted, so nothing is sent. The bar still shows your mic works.");
pub const NEW: &str = "new";
pub const MIC_OPTIONS: Msg = msg("Microphone options");
pub const SPEAKER_OPTIONS: Msg = msg("Speaker options");

pub fn fresh(before: Option<&[String]>, now: &[String]) -> Vec<String> {
    match before {
        Some(before) => now.iter().filter(|d| !before.contains(d)).cloned().collect(),
        None => Vec::new(),
    }
}

pub fn level(mic_db: f32) -> f32 {
    if !mic_db.is_finite() {
        return 0.0;
    }
    (10f32.powf(mic_db / 20.0) * 4.0).clamp(0.0, 1.0)
}

pub fn chosen(stored: &str) -> &str {
    if stored.is_empty() { tr(DEFAULT) } else { stored }
}

pub fn device_options(devices: &[String]) -> Vec<(String, Option<String>)> {
    std::iter::once((tr(DEFAULT).to_string(), None)).chain(devices.iter().map(|d| (d.clone(), Some(d.clone())))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn only_a_device_that_arrived_since_the_last_open_is_new() {
        let first = names(&["A", "B"]);
        assert!(fresh(None, &first).is_empty());
        assert_eq!(fresh(Some(&first), &names(&["A", "B", "Headset"])), ["Headset"]);
        assert!(fresh(Some(&first), &names(&["A"])).is_empty());
    }

    #[test]
    fn the_level_is_four_times_the_rms() {
        assert_eq!(level(f32::NEG_INFINITY), 0.0);
        assert_eq!(level(0.0), 1.0);
        assert!((level(-20.0) - 0.4).abs() < 1e-6);
        assert!(level(-120.0) < 1e-5);
    }

    #[test]
    fn picks_and_options() {
        let list = names(&["Mic A", "Mic B"]);
        assert_eq!(chosen(""), tr(DEFAULT));
        assert_eq!(chosen("Mic B"), "Mic B");
        let opts = device_options(&list);
        assert_eq!(opts[0], ("Default".to_string(), None));
        assert_eq!(opts.len(), 3);
    }
}
