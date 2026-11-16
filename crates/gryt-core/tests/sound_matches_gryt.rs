//! `sound_fixtures.json` is what the client's own `soundPresets.ts` and
//! `audioVolume.ts` give, in Gryt's dev Electron through a dynamic import over
//! CDP: both preset lists, 200 stored settings resolved, and 300 slider and gain
//! values, a zero and a negative max among them. JSON writes NaN as null.

use gryt_core::sound::{gain_to_slider, preset_id_of, resolve_sound, slider_to_gain, slider_to_output_gain, Sound, MESSAGE_SOUNDS, RINGTONES};
use serde_json::Value;

fn same(got: f64, want: &Value) -> bool {
    match want.as_f64() {
        None => got.is_nan(),
        // `-0` and `0` are one number to JSON.
        Some(w) => got == w,
    }
}

#[test]
fn sounds_match_gryt() {
    let f: Value = serde_json::from_str(include_str!("sound_fixtures.json")).unwrap();
    let pairs = |v: &Value| -> Vec<(String, String)> { serde_json::from_value(v.clone()).unwrap() };
    let ours = |l: &[(&str, &str)]| -> Vec<(String, String)> { l.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() };
    assert_eq!(ours(&MESSAGE_SOUNDS), pairs(&f["labels"]["message"]));
    assert_eq!(ours(&RINGTONES), pairs(&f["labels"]["ring"]));

    for r in f["resolves"].as_array().unwrap() {
        let list: &[(&str, &str)] = if r["which"] == "message" { &MESSAGE_SOUNDS } else { &RINGTONES };
        let value = r["value"].as_str();
        assert_eq!(preset_id_of(value), r["presetId"].as_str(), "presetIdOf {value:?}");
        let want = match r["out"].get("preset").and_then(Value::as_str) {
            Some(id) => Sound::Preset(list.iter().find(|(p, _)| *p == id).unwrap().0),
            None => Sound::File(r["out"]["file"].as_str().unwrap().to_string()),
        };
        assert_eq!(resolve_sound(value, list), want, "resolveSound {value:?}");
    }

    for v in f["volumes"].as_array().unwrap() {
        let (max, slider, gain) = (v["max"].as_f64().unwrap(), v["slider"].as_f64().unwrap(), v["gain"].as_f64().unwrap());
        assert!(same(slider_to_gain(slider, max), &v["toGain"]), "sliderToGain {slider} {max}");
        assert!(same(gain_to_slider(gain, max), &v["toSlider"]), "gainToSlider {gain} {max}");
        assert!(same(slider_to_output_gain(slider), &v["output"]), "sliderToOutputGain {slider}");
    }
}
