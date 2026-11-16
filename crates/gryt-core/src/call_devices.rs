//! `MicMenu` and `HeadsetMenu`: the call bar's two device menus. The engine names its devices,
//! so a device's name stands in for the browser's `deviceId`.

pub const MICROPHONE: &str = "Microphone";
pub const SPEAKER: &str = "Speaker";
pub const DEFAULT: &str = "Default";
pub const NOISE_SUPPRESSION: &str = "Noise suppression";
pub const OPEN_AUDIO_SETTINGS: &str = "Open audio settings";
pub const MUTED_LINE: &str = "You\u{2019}re muted, so nothing is sent. The bar still shows your mic works.";
pub const NEW: &str = "new";
pub const MIC_OPTIONS: &str = "Microphone options";
pub const SPEAKER_OPTIONS: &str = "Speaker options";

/// Which devices weren't there the last time the menu opened. None on the first open, as
/// `MicMenu` marks nothing new until it has something to compare with.
pub fn fresh(before: Option<&[String]>, now: &[String]) -> Vec<String> {
    match before {
        Some(before) => now.iter().filter(|d| !before.contains(d)).cloned().collect(),
        None => Vec::new(),
    }
}

/// `MicLevel`'s bar from the engine's mic level in dBFS: the RMS times four, capped at 1.
pub fn level(mic_db: f32) -> f32 {
    if !mic_db.is_finite() {
        return 0.0;
    }
    (10f32.powf(mic_db / 20.0) * 4.0).clamp(0.0, 1.0)
}

/// The microphone shown as picked: the stored one, or the first there is.
pub fn mic_value<'a>(stored: Option<&'a str>, devices: &'a [String]) -> Option<&'a str> {
    stored.filter(|s| !s.is_empty()).or_else(|| devices.first().map(String::as_str))
}

/// `HeadsetMenu`'s options: Default, then every device.
pub fn speaker_options(devices: &[String]) -> Vec<(String, Option<String>)> {
    std::iter::once((DEFAULT.to_string(), None)).chain(devices.iter().map(|d| (d.clone(), Some(d.clone())))).collect()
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
        assert_eq!(mic_value(None, &list), Some("Mic A"));
        assert_eq!(mic_value(Some(""), &list), Some("Mic A"));
        assert_eq!(mic_value(Some("Mic B"), &list), Some("Mic B"));
        let opts = speaker_options(&list);
        assert_eq!(opts[0], ("Default".to_string(), None));
        assert_eq!(opts.len(), 3);
    }
}
