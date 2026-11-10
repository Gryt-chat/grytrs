//! `voice_effects_fixtures.jsonl` is `@gryt/voice`'s `transportEffects` and the
//! client's `effectValues`, run in Gryt's dev Electron through a dynamic import over CDP.

use gryt_core::voice_effects::{effect_values, transport_effects, Audio};
use serde_json::Value;

#[test]
fn effects_match_gryt() {
    let mut n = 0;
    for line in include_str!("voice_effects_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        let want: Vec<f64> = f.get("values").or(f.get("pass")).unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let Some(a) = f.get("audio") else {
            // `PASS_THROUGH`: no stage on, nothing changed.
            let pass = Audio { volume: 100.0, noise_gate: 0.0, noise_gate_release_ms: 200.0, auto_gain: false, auto_gain_target_db: -20.0, compressor: false, compressor_amount: 50.0 };
            assert_eq!(effect_values(&transport_effects(&pass, false)).to_vec(), want);
            continue;
        };
        let audio = Audio {
            volume: a["volume"].as_f64().unwrap(),
            noise_gate: a["noiseGate"].as_f64().unwrap(),
            noise_gate_release_ms: a["noiseGateRelease"].as_f64().unwrap(),
            auto_gain: a["autoGain"]["enabled"].as_bool().unwrap(),
            auto_gain_target_db: a["autoGain"]["targetDb"].as_f64().unwrap(),
            compressor: a["compressorEnabled"].as_bool().unwrap(),
            compressor_amount: a["compressorAmount"].as_f64().unwrap(),
        };
        let got = effect_values(&transport_effects(&audio, f["esports"].as_bool().unwrap()));
        assert_eq!(got.to_vec(), want, "{line}");
        n += 1;
    }
    assert_eq!(n, 128);
}
