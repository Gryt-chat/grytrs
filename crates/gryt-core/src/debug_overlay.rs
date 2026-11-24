//! `microphoneDebugOverlay` and `advancedSettings`: the overlay's arithmetic and wording.

pub const ADVANCED_TITLE: &str = "Advanced";
pub const SHOW_ADVANCED: &str = "Show advanced settings";
pub const SHOW_ADVANCED_TEXT: &str = "Reveals diagnostics and internals across every section. They appear in a different colour so you can tell them apart.";
pub const DIAGNOSTICS: &str = "Diagnostics";
pub const SHOW_PEER_LATENCY: &str = "Show peer latency";
pub const SHOW_PEER_LATENCY_TEXT: &str = "Show each person's latency (ping) next to them in the voice view.";
pub const SHOW_MIC_OVERLAY: &str = "Show microphone debug overlay";
pub const SHOW_MIC_OVERLAY_TEXT: &str = "A floating overlay with live microphone information.";
pub const MIC_TITLE: &str = "Microphone Debug";

/// `LatencyPanel`'s rating of the estimated one-way time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    NoData,
    Excellent,
    Good,
    Fair,
    Poor,
}

pub fn rating(estimated_ms: Option<f64>) -> Rating {
    match estimated_ms {
        None => Rating::NoData,
        Some(v) if v < 30.0 => Rating::Excellent,
        Some(v) if v < 80.0 => Rating::Good,
        Some(v) if v < 150.0 => Rating::Fair,
        Some(_) => Rating::Poor,
    }
}

pub fn rating_label(r: Rating) -> &'static str {
    match r {
        Rating::NoData => "No data",
        Rating::Excellent => "Excellent",
        Rating::Good => "Good",
        Rating::Fair => "Fair",
        Rating::Poor => "Poor",
    }
}

/// `modeLabel`.
pub fn latency_mode_label(esports: bool, push_to_talk: bool) -> &'static str {
    match (esports, push_to_talk) {
        (true, _) => "eSports",
        (false, true) => "Push to Talk",
        (false, false) => "Voice Activity",
    }
}
pub const SHOW_VIDEO_OVERLAY: &str = "Show video debug overlay";
pub const SHOW_VIDEO_OVERLAY_TEXT: &str = "A floating overlay with the live video codec, resolution and bitrate.";
pub const VIDEO_TITLE: &str = "Video Debug";

/// `VideoDebugOverlay`'s status line.
pub fn video_status(connected: bool, has_video: bool) -> &'static str {
    match (connected, has_video) {
        (false, _) => "Disconnected",
        (true, true) => "Streaming",
        (true, false) => "No video",
    }
}
pub const VOICE_QUALITY_TEXT: &str = "How much data your voice uses on the new connection. 510 is the most Opus can send, and the default. Turn it down on phone data or weak Wi-Fi. 96 is the lowest that still sounds good.";
/// The voice quality slider's `min`, `max` and `step`, in kbps.
pub const VOICE_QUALITY_RANGE: (u32, u32, u32) = (96, 510, 6);

/// `latencyColor`, on a peer's round trip halved.
pub fn latency_level(rtt_ms: f64) -> Level {
    match rtt_ms / 2.0 {
        ms if ms < 30.0 => Level::Low,
        ms if ms < 80.0 => Level::Warm,
        _ => Level::Hot,
    }
}

/// The badge: the round trip in whole ms, as `Math.round` gives it.
pub fn latency_label(rtt_ms: f64) -> String {
    format!("{}ms", (rtt_ms + 0.5).floor() as i64)
}

pub fn voice_quality_title(kbps: u32) -> String {
    format!("Voice quality: {kbps} kbps")
}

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
    fn the_latency_rating_steps_at_30_80_and_150() {
        assert_eq!(rating(None), Rating::NoData);
        assert_eq!(rating(Some(29.9)), Rating::Excellent);
        assert_eq!(rating(Some(30.0)), Rating::Good);
        assert_eq!(rating(Some(149.0)), Rating::Fair);
        assert_eq!(rating(Some(150.0)), Rating::Poor);
        assert_eq!(latency_mode_label(true, false), "eSports");
        assert_eq!(latency_mode_label(false, true), "Push to Talk");
    }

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

    #[test]
    fn a_peers_badge_is_coloured_by_half_its_round_trip() {
        assert_eq!(latency_level(59.9), Level::Low);
        assert_eq!(latency_level(60.0), Level::Warm);
        assert_eq!(latency_level(159.9), Level::Warm);
        assert_eq!(latency_level(160.0), Level::Hot);
        assert_eq!(latency_label(41.5), "42ms");
        assert_eq!(latency_label(41.49), "41ms");
        assert_eq!(voice_quality_title(510), "Voice quality: 510 kbps");
    }
}
