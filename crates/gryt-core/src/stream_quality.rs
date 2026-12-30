use crate::trf;
use crate::lang::{Msg, msg, tr};

pub const CAMERA_FPS_OPTIONS: [f64; 6] = [5.0, 10.0, 15.0, 24.0, 30.0, 60.0];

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
    pub hint: Msg,
    pub name: Option<Msg>,
}

pub const SCREEN_PRESETS: [Preset; 3] = [
    Preset { quality: "native", fps: 30.0, hint: msg("Sharpest text"), name: Some(msg("Sharp text")) },
    Preset { quality: "1080p", fps: 60.0, hint: msg("Smoothest motion"), name: Some(msg("Smooth")) },
    Preset { quality: "720p", fps: 30.0, hint: msg("Uses less data"), name: Some(msg("Less data")) },
];

pub const CAMERA_PRESETS: [Preset; 3] = [
    Preset { quality: "native", fps: 30.0, hint: msg("Sharp"), name: None },
    Preset { quality: "720p", fps: 30.0, hint: msg("Normal"), name: None },
    Preset { quality: "360p", fps: 15.0, hint: msg("Saves data"), name: None },
];

pub fn screen_share_target(quality: &str, fps: f64) -> (u32, u32) {
    let height = quality_box(quality).map_or(u32::MAX, |(_, h)| h);
    let kbps = estimate_bitrate(quality, fps).filter(|b| b.is_finite()).map_or(0, |b| (b / 1000.0) as u32);
    (height, kbps)
}

pub const SCREEN_FPS: [u32; 5] = [30, 60, 90, 120, 240];
pub const EXPERIMENTAL_SCREEN_FPS: [u32; 2] = [144, 165];

pub const SCREEN_BITRATES_MBPS: [u32; 11] = [0, 1, 2, 4, 6, 8, 10, 15, 20, 30, 50];

pub fn quality_label(quality: &str) -> String {
    match (quality, quality_box(quality)) {
        ("native", _) => tr("Native (the window's own size)").into(),
        ("4k", Some((w, h))) => format!("4K ({w}\u{d7}{h})"),
        (q, Some((w, h))) => format!("{q} ({w}\u{d7}{h})"),
        (q, None) => q.into(),
    }
}

pub fn known_quality(quality: &str) -> Option<&'static str> {
    QUALITIES.iter().find(|(q, _, _)| *q == quality).map(|(q, _, _)| *q)
}

pub fn share_kbps(quality: &str, fps: f64, gaming_mode: bool, max_bitrate_bps: f64) -> u32 {
    if max_bitrate_bps <= 0.0 && quality_box(quality).is_none() {
        return 0;
    }
    let s = screen_send_settings(&ScreenOptions { quality, fps, gaming_mode, codec: Some("h264"), max_bitrate: max_bitrate_bps, scalability_mode: "L1T1", native_h264: true });
    (s.max_bitrate / 1000.0) as u32
}

pub const SHARE_QUALITY_BY_APP: &str = "gryt:shareQualityByApp";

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

pub fn remembered_preset(stored: Option<&str>, key: &str) -> Option<String> {
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(stored?).ok()?;
    map.get(key)?.as_str().map(str::to_string)
}

pub fn remember_preset(stored: Option<&str>, key: &str, preset: &str) -> String {
    let mut map: serde_json::Map<String, serde_json::Value> = stored.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
    map.insert(key.to_string(), serde_json::Value::String(preset.to_string()));
    serde_json::Value::Object(map).to_string()
}

pub const CUSTOM_KEY: &str = "custom";

pub fn camera_quality_order() -> impl Iterator<Item = &'static str> {
    QUALITIES.iter().map(|(q, _, _)| *q)
}

pub fn estimate_bitrate(quality: &str, fps: f64) -> Option<f64> {
    match QUALITIES.iter().find(|(q, _, _)| *q == quality) {
        Some((_, _, None)) => None,
        Some((_, _, Some(base))) => Some(crate::js::round(base * (fps / 30.0).powf(0.7)).min(MAX_BITRATE)),
        None => Some(f64::NAN),
    }
}

pub fn screen_preset_name(quality: &str, fps: f64) -> String {
    let name = SCREEN_PRESETS.iter().find(|p| p.quality == quality && p.fps == fps).and_then(|p| p.name).map_or(tr("Your default"), tr);
    format!("{name} \u{b7} {}", crate::js::number_to_string(fps))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub width: f64,
    pub height: f64,
    pub fps: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Capabilities {
    pub ceiling: Option<Mode>,
    pub live: Option<Mode>,
}

pub fn native_fps(caps: &Capabilities) -> f64 {
    let max = caps.ceiling.or(caps.live).map_or(0.0, |m| m.fps);
    if max == 0.0 || max.is_nan() {
        return 30.0;
    }
    CAMERA_FPS_OPTIONS.iter().copied().filter(|f| *f <= max + 0.5).last().unwrap_or(CAMERA_FPS_OPTIONS[0])
}

pub fn native_detail(caps: &Capabilities, is_live: bool) -> Option<String> {
    use crate::js::{number_to_string as n, round};
    if let (true, Some(live)) = (is_live, caps.live) {
        return Some(trf!("{width}\u{d7}{height}, {fps} fps", width = n(live.width), height = n(live.height), fps = n(round(live.fps))));
    }
    let size = caps.ceiling.or(caps.live)?;
    Some(trf!("{width}\u{d7}{height}, {fps} fps", width = n(size.width), height = n(size.height), fps = n(native_fps(caps))))
}

pub fn preset_detail(quality: &str, fps: f64) -> String {
    trf!("{size}, {fps} fps", size = if quality == "native" { tr("full") } else { quality }, fps = crate::js::number_to_string(fps))
}

pub fn preset_key(quality: &str, fps: f64) -> String {
    format!("{quality}@{}", crate::js::number_to_string(fps))
}

pub fn quality_box(quality: &str) -> Option<(u32, u32)> {
    QUALITIES.iter().find(|(q, _, _)| *q == quality).and_then(|(_, b, _)| *b)
}

pub struct ScreenOptions<'a> {
    pub quality: &'a str,
    pub fps: f64,
    pub gaming_mode: bool,
    pub codec: Option<&'a str>,
    pub max_bitrate: f64,
    pub scalability_mode: &'a str,
    pub native_h264: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SendSettings {
    pub max_bitrate: f64,
    pub max_framerate: f64,
    pub max_size: Option<(u32, u32)>,
    pub degradation_preference: &'static str,
    pub scalability_mode: Option<String>,
    pub follow_demand: bool,
}

pub fn screen_send_settings(o: &ScreenOptions) -> SendSettings {
    let bitrate = if o.max_bitrate > 0.0 {
        Some(o.max_bitrate)
    } else {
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

pub fn share_kbps_floor(width: u32, height: u32, fps: u32) -> u32 {
    (width as u64 * height as u64 * fps as u64 * 6 / 100 / 1000) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareChoice {
    pub height: u32,
    pub fps: u32,
}

// A server's video limit, from server_info.video_max. The SFU stops a track for 30 s when it runs well past max_kbps.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMax {
    pub max_height: u32,
    pub max_fps: u32,
    pub max_kbps: u32,
}

impl VideoMax {
    // max_kbps carries 1.25 of headroom, and @gryt/voice aims below it too.
    pub fn kbps(&self) -> u32 {
        self.max_kbps * 4 / 5
    }
}

pub fn send_kbps(kbps: u32, (width, height): (u32, u32), fps: u32, max: Option<VideoMax>) -> u32 {
    kbps.max(share_kbps_floor(width, height, fps)).min(max.map_or(u32::MAX, |m| m.kbps()))
}

pub const SHARE_MIN_HEIGHT: u32 = 144;
const SHARE_HEIGHTS: [u32; 6] = [360, 480, 720, 1080, 1440, 2160];
const SHARE_RATES: [u32; 7] = [15, 30, 60, 120, 144, 165, 240];

pub fn share_heights(max_height: u32, current: u32) -> Vec<u32> {
    let mut out: Vec<u32> = SHARE_HEIGHTS.into_iter().filter(|h| *h < max_height).collect();
    if current != 0 && !out.contains(&current) {
        out.push(current);
        out.sort_unstable();
    }
    out.push(0);
    out
}

pub fn share_rates(max_fps: u32, current: u32) -> Vec<u32> {
    let mut out: Vec<u32> = SHARE_RATES.into_iter().filter(|f| *f <= max_fps).collect();
    if !out.contains(&current) {
        out.push(current);
        out.sort_unstable();
    }
    out
}

fn table_name(height: u32) -> Option<&'static str> {
    QUALITIES.iter().find(|(_, b, _)| b.is_some_and(|(_, h)| h == height)).map(|(q, _, _)| *q)
}

fn base_bitrate(height: u32) -> f64 {
    let rows: Vec<(f64, f64)> = QUALITIES.iter().filter_map(|(_, b, base)| Some((f64::from(b.as_ref()?.1), (*base)?))).collect();
    let h = f64::from(height.max(1));
    let (top_h, top_b) = rows[0];
    if h >= top_h {
        return top_b * (h / top_h).powi(2);
    }
    let below = rows.iter().position(|(rh, _)| *rh <= h).unwrap_or(rows.len() - 1);
    let ((hi_h, hi_b), (lo_h, lo_b)) = (rows[below.max(1) - 1], rows[below.max(1)]);
    let t = (h / lo_h).ln() / (hi_h / lo_h).ln();
    (lo_b.ln() + t * (hi_b.ln() - lo_b.ln())).exp()
}

impl ShareChoice {
    pub fn of(quality: &str, fps: f64) -> ShareChoice {
        ShareChoice { height: quality_box(quality).map_or(0, |(_, h)| h), fps: fps.round().max(1.0) as u32 }
    }

    pub fn key(&self) -> String {
        let quality = if self.height == 0 { "native".to_string() } else { table_name(self.height).map_or_else(|| format!("{}p", self.height), str::to_string) };
        format!("{quality}@{}", self.fps)
    }

    pub fn parse(key: &str) -> Option<ShareChoice> {
        let (quality, fps) = key.split_once('@')?;
        let height = match quality {
            "native" => 0,
            q => quality_box(q).map(|(_, h)| h).or_else(|| q.strip_suffix('p')?.parse().ok().filter(|h| *h > 0))?,
        };
        Some(ShareChoice { height, fps: fps.parse::<f64>().ok()?.round().max(1.0) as u32 })
    }

    pub fn clamped(self, max_height: u32, max_fps: u32) -> ShareChoice {
        let height = if self.height == 0 { 0 } else { self.height.clamp(SHARE_MIN_HEIGHT.min(max_height), max_height.max(1)) };
        ShareChoice { height, fps: self.fps.clamp(1, max_fps.max(1)) }
    }

    pub fn preset_name(&self) -> Option<&'static str> {
        SCREEN_PRESETS.iter().find(|p| ShareChoice::of(p.quality, p.fps) == *self).and_then(|p| p.name).map(tr)
    }

    pub fn name(&self) -> String {
        if let Some(p) = SCREEN_PRESETS.iter().find(|p| ShareChoice::of(p.quality, p.fps) == *self) {
            return screen_preset_name(p.quality, p.fps);
        }
        format!("{} \u{b7} {}", if self.height == 0 { tr("Native").into() } else { format!("{}p", self.height) }, self.fps)
    }

    pub fn cap(&self) -> u32 {
        if self.height == 0 { u32::MAX } else { self.height }
    }

    pub fn kbps(&self, gaming_mode: bool, max_bitrate_bps: f64) -> u32 {
        let fps = f64::from(self.fps);
        if self.height == 0 {
            return share_kbps("native", fps, gaming_mode, max_bitrate_bps);
        }
        if let Some(q) = table_name(self.height) {
            return share_kbps(q, fps, gaming_mode, max_bitrate_bps);
        }
        let est = crate::js::round(base_bitrate(self.height) * (fps / 30.0).powf(0.7)).min(MAX_BITRATE);
        let bps = if max_bitrate_bps > 0.0 { max_bitrate_bps } else if gaming_mode { crate::js::round(est * 1.5).min(MAX_BITRATE) } else { est };
        (bps / 1000.0) as u32
    }
}

pub fn bitrate_label(kbps: f32) -> String {
    if kbps >= 1000.0 { format!("{:.1} Mbit/s", kbps / 1000.0) } else { format!("{} kbit/s", kbps.round() as u32) }
}

pub fn best_mode(modes: &[(u32, u32, f64)], fit: Option<(u32, u32)>, fps: u32) -> Option<usize> {
    let largest = modes.iter().fold((0, 0), |(w, h), m| (w.max(m.0), h.max(m.1)));
    let (iw, ih) = (f64::from(fit.unwrap_or(largest).0), f64::from(fit.unwrap_or(largest).1));
    let fits = |m: &(u32, u32, f64)| fit.is_none_or(|(w, h)| m.0 <= w && m.1 <= h);
    let any_fit = modes.iter().any(fits);
    let away = |v: f64, ideal: f64| if v == ideal { 0.0 } else { (v - ideal).abs() / v.max(ideal) };
    let fitness = |m: &(u32, u32, f64)| away(f64::from(m.0), iw) + away(f64::from(m.1), ih) + if m.2 + 0.5 >= f64::from(fps) { 0.0 } else { away(m.2, f64::from(fps)) };
    (0..modes.len()).filter(|&i| !any_fit || fits(&modes[i])).min_by(|&a, &b| {
        let (ma, mb) = (&modes[a], &modes[b]);
        let area = |m: &(u32, u32, f64)| u64::from(m.0) * u64::from(m.1);
        fitness(ma).total_cmp(&fitness(mb)).then(area(mb).cmp(&area(ma))).then(mb.2.total_cmp(&ma.2))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_limit_holds_what_a_share_sends() {
        let info: crate::protocol::ServerInfo = serde_json::from_str(r#"{"video_max":{"maxHeight":1080,"maxFps":60,"maxKbps":12184}}"#).unwrap();
        let max = info.video_max;
        assert_eq!(send_kbps(50_000, (2560, 1440), 240, max), 9747);
        assert_eq!(send_kbps(0, (1920, 1080), 60, max), 7464, "the floor for a small share stays");
        assert_eq!(send_kbps(50_000, (2560, 1440), 240, None), 53084);
        let none: crate::protocol::ServerInfo = serde_json::from_str(r#"{"video_max":null}"#).unwrap();
        assert_eq!(none.video_max, None);
    }

    #[test]
    fn chromes_fitness_distance_picks_the_mode() {
        let modes = [(640, 480, 60.0), (1280, 720, 30.0), (1920, 1080, 30.0), (1920, 1080, 59.94), (3840, 2160, 30.0)];
        assert_eq!(best_mode(&modes, Some((1280, 720)), 60), Some(1), "720p at 30 over 480p at 60");
        assert_eq!(best_mode(&modes, Some((1920, 1080)), 60), Some(3), "the same size at the rate wins");
        assert_eq!(best_mode(&[(1920, 1080, 5.0), (1280, 720, 30.0)], Some((1920, 1080)), 30), Some(1), "1080p at 5 is further from 30 than 720p is from 1080p");
        assert_eq!(best_mode(&modes, None, 60), Some(4), "native asks for the largest size");
        assert_eq!(best_mode(&modes, Some((854, 480)), 30), Some(0));
        assert_eq!(best_mode(&modes, Some((320, 180)), 30), Some(0), "nothing fits, so the nearest, scaled down");
        assert_eq!(best_mode(&[(1280, 720, 15.0)], None, 60), Some(0), "too slow is still a camera");
        assert_eq!(best_mode(&[], None, 30), None);
    }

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
    fn a_share_offers_sizes_under_the_source_and_rates_up_to_the_display() {
        assert_eq!(share_heights(1080, 1080), vec![360, 480, 720, 1080, 0]);
        assert_eq!(share_heights(901, 0), vec![360, 480, 720, 0], "native covers the window's own height");
        assert_eq!(share_heights(1440, 1234), vec![360, 480, 720, 1080, 1234, 0]);
        assert_eq!(share_rates(144, 60), vec![15, 30, 60, 120, 144]);
        assert_eq!(share_rates(60, 75), vec![15, 30, 60, 75]);
    }

    #[test]
    fn the_share_floor_rises_past_60_fps_only() {
        assert!(share_kbps_floor(1920, 1080, 60) < 8000);
        assert_eq!(share_kbps_floor(1920, 1080, 120), 14929);
        assert_eq!(share_kbps_floor(1920, 1080, 240), 29859);
    }

    #[test]
    fn a_choice_keeps_the_stored_keys_presets_use() {
        for key in ["native@30", "1080p@60", "720p@30", "4k@120", "1234p@75"] {
            assert_eq!(ShareChoice::parse(key).unwrap().key(), key);
        }
        assert_eq!(ShareChoice::parse("native@29.97"), Some(ShareChoice { height: 0, fps: 30 }));
        assert_eq!(ShareChoice::parse("wide@30"), None);
        assert_eq!(ShareChoice::of("1080p", 60.0).name(), "Smooth \u{b7} 60");
        assert_eq!(ShareChoice { height: 1234, fps: 240 }.name(), "1234p \u{b7} 240");
    }

    #[test]
    fn a_choice_is_held_to_the_source_and_the_display() {
        let c = ShareChoice { height: 4000, fps: 500 }.clamped(1080, 120);
        assert_eq!(c, ShareChoice { height: 1080, fps: 120 });
        assert_eq!(ShareChoice { height: 0, fps: 30 }.clamped(1080, 120).cap(), u32::MAX);
        assert_eq!(ShareChoice { height: 10, fps: 0 }.clamped(1080, 120), ShareChoice { height: 144, fps: 1 });
    }

    #[test]
    fn the_bitrate_follows_any_height() {
        for (q, h) in [("1080p", 1080), ("720p", 720), ("1440p", 1440)] {
            assert_eq!(ShareChoice { height: h, fps: 60 }.kbps(true, 0.0), share_kbps(q, 60.0, true, 0.0));
        }
        let (a, b, c) = (1080, 1260, 1440);
        let kbps = |h| ShareChoice { height: h, fps: 60 }.kbps(false, 0.0);
        assert!(kbps(a) < kbps(b) && kbps(b) < kbps(c));
        assert!(ShareChoice { height: 1260, fps: 240 }.kbps(true, 0.0) > ShareChoice { height: 1260, fps: 60 }.kbps(true, 0.0));
        assert_eq!(ShareChoice { height: 1260, fps: 60 }.kbps(true, 8_000_000.0), 8000);
        assert_eq!(ShareChoice { height: 0, fps: 240 }.kbps(true, 0.0), 0);
    }

    #[test]
    fn bitrates_switch_to_megabits_at_a_thousand() {
        assert_eq!(bitrate_label(850.4), "850 kbit/s");
        assert_eq!(bitrate_label(19_300.0), "19.3 Mbit/s");
    }
}
