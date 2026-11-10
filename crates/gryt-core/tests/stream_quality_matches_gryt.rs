//! `stream_quality_fixtures.jsonl` is what the client's own `streamQuality.ts` and
//! `@gryt/voice`'s `estimateBitrate` give for 300 cases, run in Gryt's dev Electron
//! through a dynamic import over CDP: every quality and one it doesn't know,
//! odd frame rates, camera capabilities with and without a live track, and each codec.
//! JSON writes NaN as null, so `bogus`, the unknown quality, is checked for NaN by name.

use gryt_core::stream_quality::{
    estimate_bitrate, native_detail, native_fps, preset_detail, preset_key, quality_box, screen_preset_name, screen_send_settings, Capabilities, Mode,
    ScreenOptions,
};
use serde_json::Value;

fn mode(v: &Value) -> Option<Mode> {
    Some(Mode { width: v.get("width")?.as_f64()?, height: v["height"].as_f64()?, fps: v["fps"].as_f64()? })
}

fn size(v: &Value, w: &str, h: &str) -> Option<(u32, u32)> {
    Some((v.get(w)?.as_u64()? as u32, v.get(h)?.as_u64()? as u32))
}

#[test]
fn stream_quality_matches_gryt() {
    let mut n = 0;
    for line in include_str!("stream_quality_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let (quality, fps) = (f["quality"].as_str().unwrap(), f["fps"].as_f64().unwrap());
        let bitrate = estimate_bitrate(quality, fps);
        if quality == "bogus" {
            assert!(bitrate.is_some_and(f64::is_nan), "estimateBitrate {quality}");
        } else {
            assert_eq!(bitrate, f["bitrate"].as_f64(), "estimateBitrate {quality} {fps}");
        }
        assert_eq!(screen_preset_name(quality, fps), f["name"].as_str().unwrap());
        let caps = Capabilities { ceiling: mode(&f["caps"]["ceiling"]), live: mode(&f["caps"]["live"]) };
        assert_eq!(native_fps(&caps), f["nativeFps"].as_f64().unwrap(), "nativeFps {line}");
        assert_eq!(native_detail(&caps, f["isLive"].as_bool().unwrap()).as_deref(), f["nativeDetail"].as_str(), "nativeDetail {line}");
        assert_eq!(preset_detail(quality, fps), f["detail"].as_str().unwrap());
        assert_eq!(preset_key(quality, fps), f["key"].as_str().unwrap());
        assert_eq!(quality_box(quality), size(&f["box"], "maxWidth", "maxHeight"), "qualityBox {quality}");

        let o = &f["o"];
        let send = screen_send_settings(&ScreenOptions {
            quality,
            fps,
            gaming_mode: o["gamingMode"].as_bool().unwrap(),
            codec: o.get("codec").and_then(Value::as_str),
            max_bitrate: o["maxBitrate"].as_f64().unwrap(),
            scalability_mode: o["scalabilityMode"].as_str().unwrap(),
            native_h264: o["nativeH264"].as_bool().unwrap(),
        });
        let want = &f["send"];
        if want["maxBitrateNaN"].as_bool().unwrap() {
            assert!(send.max_bitrate.is_nan(), "maxBitrate NaN {line}");
        } else {
            assert_eq!(send.max_bitrate, want["maxBitrate"].as_f64().unwrap(), "maxBitrate {line}");
        }
        assert_eq!(send.max_framerate, want["maxFramerate"].as_f64().unwrap());
        assert_eq!(send.max_size, size(&want["maxSize"], "width", "height"), "maxSize {line}");
        assert_eq!(send.degradation_preference, want["degradationPreference"].as_str().unwrap());
        assert_eq!(send.scalability_mode.as_deref(), want.get("scalabilityMode").and_then(Value::as_str), "scalabilityMode {line}");
        assert_eq!(send.follow_demand, want["followDemand"].as_bool().unwrap());
        n += 1;
    }
    assert_eq!(n, 300);
}
