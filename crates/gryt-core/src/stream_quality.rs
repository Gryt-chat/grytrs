//! `streamQuality.ts` with the tables it reads from `@gryt/voice`: the in-call
//! screen and camera presets, the names and details the menus show, and what a
//! shared window's sender is told. Each preset is a ceiling the allocator may send under.

/// `CAMERA_FPS_OPTIONS`, the only rates `CameraFps` and Settings know.
pub const CAMERA_FPS_OPTIONS: [f64; 6] = [5.0, 10.0, 15.0, 24.0, 30.0, 60.0];

/// `QUALITY_CONSTRAINTS` and `BASE_BITRATES_30FPS` together: the size box and the
/// 30fps bitrate for each quality. Native has neither.
pub const QUALITIES: [(&str, Option<(u32, u32)>, Option<f64>); 17] = [
    ("native", None, None),
    ("4k", Some((3840, 2160)), Some(20_000_000.0)),
    ("1440p", Some((2560, 1440)), Some(12_000_000.0)),
    ("1080p", Some((1920, 1080)), Some(6_000_000.0)),
    ("720p", Some((1280, 720)), Some(3_000_000.0)),
    ("480p", Some((854, 480)), Some(1_500_000.0)),
    ("360p", Some((640, 360)), Some(800_000.0)),
    ("240p", Some((426, 240)), Some(400_000.0)),
    ("144p", Some((256, 144)), Some(150_000.0)),
    ("96p", Some((170, 96)), Some(80_000.0)),
    ("64p", Some((114, 64)), Some(40_000.0)),
    ("48p", Some((85, 48)), Some(25_000.0)),
    ("32p", Some((57, 32)), Some(15_000.0)),
    ("24p", Some((43, 24)), Some(10_000.0)),
    ("16p", Some((28, 16)), Some(5_000.0)),
    ("8p", Some((14, 8)), Some(2_000.0)),
    ("4p", Some((7, 4)), Some(1_000.0)),
];

const MAX_BITRATE: f64 = 50_000_000.0;

pub struct Preset {
    pub quality: &'static str,
    pub fps: f64,
    pub hint: &'static str,
    pub name: Option<&'static str>,
}

pub const SCREEN_PRESETS: [Preset; 3] = [
    Preset { quality: "native", fps: 30.0, hint: "Sharpest text", name: Some("Sharp text") },
    Preset { quality: "1080p", fps: 60.0, hint: "Smoothest motion", name: Some("Smooth") },
    Preset { quality: "720p", fps: 30.0, hint: "Uses less data", name: Some("Less data") },
];

pub const CAMERA_PRESETS: [Preset; 3] = [
    Preset { quality: "native", fps: 30.0, hint: "Sharp", name: None },
    Preset { quality: "720p", fps: 30.0, hint: "Normal", name: None },
    Preset { quality: "360p", fps: 15.0, hint: "Saves data", name: None },
];

/// What a picked preset asks of the native encoder: the height it caps at, and `estimateBitrate`
/// in kbps. Native has neither, so it keeps the source's height and the sender's own floor.
pub fn screen_share_target(quality: &str, fps: f64) -> (u32, u32) {
    let height = quality_box(quality).map_or(u32::MAX, |(_, h)| h);
    let kbps = estimate_bitrate(quality, fps).filter(|b| b.is_finite()).map_or(0, |b| (b / 1000.0) as u32);
    (height, kbps)
}

/// `STANDARD_FPS_OPTIONS` and `EXPERIMENTAL_FPS_OPTIONS`. Past 60 needs native capture, which the desktop has.
pub const SCREEN_FPS: [u32; 4] = [30, 60, 90, 120];
pub const EXPERIMENTAL_SCREEN_FPS: [u32; 3] = [144, 165, 240];

/// `BITRATE_OPTIONS`, in Mbps; 0 is Auto.
pub const SCREEN_BITRATES_MBPS: [u32; 11] = [0, 1, 2, 4, 6, 8, 10, 15, 20, 30, 50];

/// `QUALITY_OPTIONS`' labels: the quality and the box it caps at.
pub fn quality_label(quality: &str) -> String {
    match (quality, quality_box(quality)) {
        ("native", _) => "Native (the window's own size)".into(),
        ("4k", Some((w, h))) => format!("4K ({w}\u{d7}{h})"),
        (q, Some((w, h))) => format!("{q} ({w}\u{d7}{h})"),
        (q, None) => q.into(),
    }
}

/// The quality as the table spells it, for keeping in a preset.
pub fn known_quality(quality: &str) -> Option<&'static str> {
    QUALITIES.iter().find(|(q, _, _)| *q == quality).map(|(q, _, _)| *q)
}

/// What the native encoder is asked for, in kbps: Bitrate when it's set, otherwise `screenSendSettings`'
/// estimate with gaming mode's half again. Native has no estimate, so 0 leaves it to the sender's floor.
pub fn share_kbps(quality: &str, fps: f64, gaming_mode: bool, max_bitrate_bps: f64) -> u32 {
    if max_bitrate_bps <= 0.0 && quality_box(quality).is_none() {
        return 0;
    }
    let s = screen_send_settings(&ScreenOptions { quality, fps, gaming_mode, codec: Some("h264"), max_bitrate: max_bitrate_bps, scalability_mode: "L1T1", native_h264: true });
    (s.max_bitrate / 1000.0) as u32
}

/// `shareQualityByApp`'s local storage key.
pub const SHARE_QUALITY_BY_APP: &str = "gryt:shareQualityByApp";

/// `appKey`: an FNV-1a hash of the app's icon over its UTF-16 units, or the window's name where
/// the OS gives no icon.
pub fn share_app_key(app_icon: &str, name: &str) -> String {
    if app_icon.is_empty() {
        return format!("name:{name}");
    }
    let mut h: u32 = 0x811c_9dc5;
    for unit in app_icon.encode_utf16() {
        h = (h ^ u32::from(unit)).wrapping_mul(0x0100_0193);
    }
    let mut digits = Vec::new();
    loop {
        digits.push(std::char::from_digit(h % 36, 36).unwrap_or('0'));
        h /= 36;
        if h == 0 {
            break;
        }
    }
    format!("icon:{}", digits.iter().rev().collect::<String>())
}

/// `rememberedPreset`, read out of the stored object. Anything unreadable remembers nothing.
pub fn remembered_preset(stored: Option<&str>, key: &str) -> Option<String> {
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(stored?).ok()?;
    map.get(key)?.as_str().map(str::to_string)
}

/// `rememberPreset`: the stored object with this app's preset set, as the JSON to store.
pub fn remember_preset(stored: Option<&str>, key: &str, preset: &str) -> String {
    let mut map: serde_json::Map<String, serde_json::Value> = stored.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    map.insert(key.to_string(), serde_json::Value::String(preset.to_string()));
    serde_json::Value::Object(map).to_string()
}

/// The value the Custom row carries, which is not a `quality@fps` pair.
pub const CUSTOM_KEY: &str = "custom";

/// Every size the capture can be pinned to, widest first, as the Custom row lists them.
pub fn camera_quality_order() -> impl Iterator<Item = &'static str> {
    QUALITIES.iter().map(|(q, _, _)| *q)
}

/// `estimateBitrate`: the 30fps figure scaled by `(fps / 30)^0.7`, capped at 50 Mbps.
/// None for native; NaN for a quality the table doesn't have, as `undefined * x` is.
pub fn estimate_bitrate(quality: &str, fps: f64) -> Option<f64> {
    match QUALITIES.iter().find(|(q, _, _)| *q == quality) {
        Some((_, _, None)) => None,
        Some((_, _, Some(base))) => Some(crate::js::round(base * (fps / 30.0).powf(0.7)).min(MAX_BITRATE)),
        None => Some(f64::NAN),
    }
}

/// `screenPresetName`: "Smooth · 60", or "Your default · 45" for a pair no preset is.
pub fn screen_preset_name(quality: &str, fps: f64) -> String {
    let name = SCREEN_PRESETS.iter().find(|p| p.quality == quality && p.fps == fps).and_then(|p| p.name).unwrap_or("Your default");
    format!("{name} \u{b7} {}", crate::js::number_to_string(fps))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub width: f64,
    pub height: f64,
    pub fps: f64,
}

/// `CameraCapabilities`: the device's three separate maxima, and what the open track produces.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Capabilities {
    pub ceiling: Option<Mode>,
    pub live: Option<Mode>,
}

/// `nativeFps`: the fastest known rate the camera reaches, with half a frame of slack,
/// because a Cam Link reports 59.94017791748047 (GRYT-1956).
pub fn native_fps(caps: &Capabilities) -> f64 {
    let max = caps.ceiling.or(caps.live).map_or(0.0, |m| m.fps);
    if max == 0.0 || max.is_nan() {
        return 30.0;
    }
    CAMERA_FPS_OPTIONS.iter().copied().filter(|f| *f <= max + 0.5).last().unwrap_or(CAMERA_FPS_OPTIONS[0])
}

/// `nativeDetail`: what Native opened at once it's live, otherwise what it will ask for.
pub fn native_detail(caps: &Capabilities, is_live: bool) -> Option<String> {
    use crate::js::{number_to_string as n, round};
    if let (true, Some(live)) = (is_live, caps.live) {
        return Some(format!("{}\u{d7}{}, {} fps", n(live.width), n(live.height), n(round(live.fps))));
    }
    let size = caps.ceiling.or(caps.live)?;
    Some(format!("{}\u{d7}{}, {} fps", n(size.width), n(size.height), n(native_fps(caps))))
}

/// `presetDetail`: "full, 30 fps" under a camera preset's name.
pub fn preset_detail(quality: &str, fps: f64) -> String {
    format!("{}, {} fps", if quality == "native" { "full" } else { quality }, crate::js::number_to_string(fps))
}

pub fn preset_key(quality: &str, fps: f64) -> String {
    format!("{quality}@{}", crate::js::number_to_string(fps))
}

/// `qualityBox`: the size a quality caps at, as width and height, or None for native.
pub fn quality_box(quality: &str) -> Option<(u32, u32)> {
    QUALITIES.iter().find(|(q, _, _)| *q == quality).and_then(|(_, b, _)| *b)
}

pub struct ScreenOptions<'a> {
    pub quality: &'a str,
    pub fps: f64,
    pub gaming_mode: bool,
    pub codec: Option<&'a str>,
    /// Zero or less leaves it to the estimate.
    pub max_bitrate: f64,
    pub scalability_mode: &'a str,
    /// Frames the native encoder made skip past the encoder, so viewers can't size them (GRYT-1436).
    pub native_h264: bool,
}

/// `VideoSendSettings`. `priority` is always "high" for a screen.
#[derive(Debug, Clone, PartialEq)]
pub struct SendSettings {
    pub max_bitrate: f64,
    pub max_framerate: f64,
    pub max_size: Option<(u32, u32)>,
    pub degradation_preference: &'static str,
    pub scalability_mode: Option<String>,
    pub follow_demand: bool,
}

/// `screenSendSettings`: what each shared window's sender is told.
pub fn screen_send_settings(o: &ScreenOptions) -> SendSettings {
    let bitrate = if o.max_bitrate > 0.0 {
        Some(o.max_bitrate)
    } else {
        // `bitrate && gamingMode`: a NaN or zero estimate isn't truthy, so it isn't raised.
        estimate_bitrate(o.quality, o.fps).map(|b| {
            if o.gaming_mode && b != 0.0 && !b.is_nan() { crate::js::round(b * 1.5).min(MAX_BITRATE) } else { b }
        })
    };
    let h264 = o.codec.is_none_or(|c| c.is_empty() || c == "h264" || c == "auto");
    SendSettings {
        max_bitrate: bitrate.unwrap_or(MAX_BITRATE),
        max_framerate: o.fps,
        max_size: quality_box(o.quality),
        degradation_preference: if o.gaming_mode { "maintain-framerate" } else { "maintain-resolution" },
        scalability_mode: (!h264 && o.scalability_mode != "L1T1").then(|| o.scalability_mode.to_string()),
        follow_demand: !o.native_h264,
    }
}

/// The tile pill's `resolutionLabel`: the usual name for a height. A window share is rarely exact, so 1032 reads as 1080p.
pub fn resolution_label(height: u32) -> String {
    match height {
        h if h >= 2000 => "4K".into(),
        h if h >= 1300 => "1440p".into(),
        h if h >= 1000 => "1080p".into(),
        h if h >= 650 => "720p".into(),
        h if h >= 420 => "480p".into(),
        h => format!("{h}p"),
    }
}

/// The least a screen share sends, in kbit/s: 0.06 bits per pixel per frame. Low-latency rate control drops
/// frames rather than overshoot, and a fast pan at 1080p240 dropped below 24 Mbps; at 60 fps this stays under 8.
pub fn share_kbps_floor(width: u32, height: u32, fps: u32) -> u32 {
    (width as u64 * height as u64 * fps as u64 * 6 / 100 / 1000) as u32
}

/// `qualityDetails`' bitrate: kbit/s under a megabit, Mbit/s to one place above.
pub fn bitrate_label(kbps: f32) -> String {
    if kbps >= 1000.0 { format!("{:.1} Mbit/s", kbps / 1000.0) } else { format!("{} kbit/s", kbps.round() as u32) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_share_settings_read_as_gryts() {
        assert_eq!(quality_label("native"), "Native (the window's own size)");
        assert_eq!(quality_label("4k"), "4K (3840\u{d7}2160)");
        assert_eq!(quality_label("720p"), "720p (1280\u{d7}720)");
        assert_eq!(known_quality("1080p"), Some("1080p"));
        assert_eq!(known_quality("nope"), None);
        assert_eq!(share_kbps("native", 30.0, true, 0.0), 0);
        assert_eq!(share_kbps("720p", 30.0, false, 0.0), 3000);
        assert_eq!(share_kbps("720p", 30.0, true, 0.0), 4500);
        assert_eq!(share_kbps("native", 60.0, true, 8_000_000.0), 8000);
    }

    #[test]
    fn a_preset_asks_for_its_height_and_estimate() {
        assert_eq!(screen_share_target("native", 30.0), (u32::MAX, 0));
        assert_eq!(screen_share_target("720p", 30.0), (720, 3000));
        assert_eq!(screen_share_target("1080p", 60.0), (1080, 9747));
    }

    #[test]
    fn an_app_key_matches_the_web_clients() {
        assert_eq!(share_app_key("", "long"), "name:long");
        assert_eq!(share_app_key("data:image/png;base64,AAAA", "x"), "icon:3ks6to");
        assert_eq!(share_app_key("é漢", "y"), "icon:y7zclu");
    }

    #[test]
    fn a_remembered_preset_survives_others_and_junk() {
        let stored = remember_preset(None, "name:long", "1080p@60");
        let stored = remember_preset(Some(&stored), "name:other", "720p@30");
        assert_eq!(remembered_preset(Some(&stored), "name:long").as_deref(), Some("1080p@60"));
        assert_eq!(remembered_preset(Some("not json"), "name:long"), None);
        assert_eq!(remember_preset(Some("not json"), "a", "b"), r#"{"a":"b"}"#);
    }

    #[test]
    fn heights_take_the_usual_names() {
        assert_eq!(resolution_label(2160), "4K");
        assert_eq!(resolution_label(1440), "1440p");
        assert_eq!(resolution_label(1032), "1080p");
        assert_eq!(resolution_label(720), "720p");
        assert_eq!(resolution_label(480), "480p");
        assert_eq!(resolution_label(360), "360p");
    }

    #[test]
    fn the_share_floor_rises_past_60_fps_only() {
        assert!(share_kbps_floor(1920, 1080, 60) < 8000);
        assert_eq!(share_kbps_floor(1920, 1080, 120), 14929);
        assert_eq!(share_kbps_floor(1920, 1080, 240), 29859);
    }

    #[test]
    fn bitrates_switch_to_megabits_at_a_thousand() {
        assert_eq!(bitrate_label(850.4), "850 kbit/s");
        assert_eq!(bitrate_label(19_300.0), "19.3 Mbit/s");
    }
}
