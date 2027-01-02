use crate::lang::{msg, Msg};

pub const ADVANCED_TITLE: &str = "Advanced";
pub const SHOW_ADVANCED: &str = "Show advanced settings";
pub const SHOW_ADVANCED_TEXT: crate::lang::Msg = crate::lang::msg("Reveals diagnostics and internals across every section. They appear in a different colour so you can tell them apart.");
pub const DIAGNOSTICS: &str = "Diagnostics";
pub const SHOW_PEER_LATENCY: &str = "Show peer latency";
pub const SHOW_PEER_LATENCY_TEXT: &str = "Show each person's latency (ping) next to them in the voice view.";
pub const SHOW_MIC_OVERLAY: &str = "Show microphone debug overlay";
pub const SHOW_MIC_OVERLAY_TEXT: &str = "A floating overlay with live microphone information.";
pub const MIC_TITLE: &str = "Microphone Debug";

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
pub const SHOW_BROWSER_OVERLAY: Msg = msg("Show shared browser debug overlay");
pub const SHOW_BROWSER_OVERLAY_TEXT: Msg = msg("A floating overlay with what the server draws and sends, and what arrives here.");
pub const DRAW_BROWSER_PAGES: Msg = msg("Draw shared pages in Gryt");
pub const DRAW_BROWSER_PAGES_TEXT: Msg = msg("Sharp text at any size, and a tab each. Turn it off to get a video of the page instead, if one looks wrong.");
pub const PAGE_ENGINE: Msg = msg("Lay out shared pages in Gryt");
pub const PAGE_ENGINE_TEXT: Msg = msg("Our own page engine. It's new, and some pages still look wrong or react in the wrong place.");
pub const BROWSER_TITLE: &str = "Browser Debug";

// Where the picture is held up, from the server's figures and what arrives here. In the order the picture takes.
pub fn browser_holdup(drawn: u32, sent: u32, encode_ms: f64, most: u32, shown: Option<f64>) -> &'static str {
    let short = |has: f64, of: f64| of >= 5.0 && has < of * 0.85;
    match () {
        _ if short(f64::from(sent), f64::from(drawn.min(most))) && encode_ms * f64::from(drawn) > 800.0 => "the server's encoder can't keep up",
        _ if short(f64::from(sent), f64::from(drawn)) && drawn > most => "fewer pictures on purpose, for the bitrate or the quality setting",
        _ if short(f64::from(sent), f64::from(drawn)) => "the server drops pictures before sending",
        _ if shown.is_some_and(|s| short(s, f64::from(sent))) => "pictures are lost or late on the way here",
        _ => "nothing, every picture the page draws gets here",
    }
}

pub fn video_status(connected: bool, has_video: bool) -> &'static str {
    match (connected, has_video) {
        (false, _) => "Disconnected",
        (true, true) => "Streaming",
        (true, false) => "No video",
    }
}
pub const VOICE_QUALITY_TEXT: &str = "How much data your voice uses on the new connection. 510 is the most Opus can send, and the default. Turn it down on phone data or weak Wi-Fi. 96 is the lowest that still sounds good.";
pub const VOICE_QUALITY_RANGE: (u32, u32, u32) = (96, 510, 6);

pub fn latency_level(rtt_ms: f64) -> Level {
    match rtt_ms / 2.0 {
        ms if ms < 30.0 => Level::Low,
        ms if ms < 80.0 => Level::Warm,
        _ => Level::Hot,
    }
}

pub fn latency_label(rtt_ms: f64) -> String {
    format!("{}ms", (rtt_ms + 0.5).floor() as i64)
}

pub fn voice_quality_title(kbps: u32) -> String {
    format!("Voice quality: {kbps} kbps")
}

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

pub fn db(volume: f64) -> String {
    if volume > 0.0 { format!("{:.1} dB", 20.0 * (volume / 100.0).log10()) } else { "-\u{221e} dB".into() }
}

pub fn ms(v: Option<f64>) -> String {
    v.map_or_else(|| "\u{2014}".into(), |v| format!("{v:.1} ms"))
}

pub fn whole_ms(v: Option<f64>) -> String {
    v.map_or_else(|| "\u{2014}".into(), |v| format!("{} ms", v.round()))
}

pub fn transmitting(volume: f64, gate: f64, muted: bool, deafened: bool) -> bool {
    volume > gate && !muted && !deafened
}

pub fn yes_no(on: bool) -> &'static str {
    if on { "Yes" } else { "No" }
}

pub fn status(active: bool, label: &str) -> String {
    format!("{} - {label}", if active { "Active" } else { "Inactive" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_holdup_is_named_where_it_starts() {
        assert!(browser_holdup(60, 30, 28.0, 60, Some(30.0)).contains("encoder"));
        assert!(browser_holdup(60, 27, 6.0, 27, Some(27.0)).contains("on purpose"));
        assert!(browser_holdup(60, 30, 6.0, 60, Some(30.0)).contains("drops"));
        assert!(browser_holdup(60, 60, 6.0, 60, Some(31.0)).contains("on the way"));
        assert!(browser_holdup(24, 24, 6.0, 60, Some(24.0)).contains("nothing"));
    }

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
