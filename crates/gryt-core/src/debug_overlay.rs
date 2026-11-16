//! `microphoneDebugOverlay` and `advancedSettings`: the overlay's arithmetic and wording.

pub const ADVANCED_TITLE: &str = "Advanced";
pub const SHOW_ADVANCED: &str = "Show advanced settings";
pub const SHOW_ADVANCED_TEXT: &str = "Reveals diagnostics and internals across every section. They appear in a different colour so you can tell them apart.";
pub const DIAGNOSTICS: &str = "Diagnostics";
pub const SHOW_MIC_OVERLAY: &str = "Show microphone debug overlay";
pub const SHOW_MIC_OVERLAY_TEXT: &str = "A floating overlay with live microphone information.";
pub const MIC_TITLE: &str = "Microphone Debug";

/// `volumeColour`: red over 80, amber over 50, green below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    Warm,
    Hot,
}

pub fn volume_level(volume: f64) -> Level {
    if volume > 80.0 {
        Level::Hot
    } else if volume > 50.0 {
        Level::Warm
    } else {
        Level::Low
    }
}

/// `20 * log10(v / 100)`, and `-∞` at silence.
pub fn db(volume: f64) -> String {
    if volume > 0.0 { format!("{:.1} dB", 20.0 * (volume / 100.0).log10()) } else { "-\u{221e} dB".into() }
}

/// What the overlay shows for a number it may not have.
pub fn ms(v: Option<f64>) -> String {
    v.map_or_else(|| "\u{2014}".into(), |v| format!("{v:.1} ms"))
}

pub fn whole_ms(v: Option<f64>) -> String {
    v.map_or_else(|| "\u{2014}".into(), |v| format!("{} ms", v.round()))
}

/// `rawVol > noiseGate && !isMuted && !isDeafened`.
pub fn transmitting(volume: f64, gate: f64, muted: bool, deafened: bool) -> bool {
    volume > gate && !muted && !deafened
}

pub fn yes_no(on: bool) -> &'static str {
    if on { "Yes" } else { "No" }
}

/// The header's right side: `Active - label` or `Inactive - label`.
pub fn status(active: bool, label: &str) -> String {
    format!("{} - {label}", if active { "Active" } else { "Inactive" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_reads_as_grytss_does() {
        assert_eq!(volume_level(81.0), Level::Hot);
        assert_eq!(volume_level(80.0), Level::Warm);
        assert_eq!(volume_level(50.0), Level::Low);
        assert_eq!(db(100.0), "0.0 dB");
        assert_eq!(db(10.0), "-20.0 dB");
        assert_eq!(db(0.0), "-\u{221e} dB");
        assert_eq!(ms(None), "\u{2014}");
        assert_eq!(ms(Some(12.34)), "12.3 ms");
        assert_eq!(whole_ms(Some(12.5)), "13 ms");
        assert!(transmitting(30.0, 20.0, false, false));
        assert!(!transmitting(30.0, 20.0, true, false));
        assert!(!transmitting(10.0, 20.0, false, false));
        assert_eq!(status(true, "running"), "Active - running");
    }
}
