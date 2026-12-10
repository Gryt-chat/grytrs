use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UserStore(pub Map<String, Value>);

impl UserStore {
    pub fn from_json(text: &str) -> Self {
        match serde_json::from_str(text) {
            Ok(Value::Object(m)) => Self(m),
            _ => Self::default(),
        }
    }

    pub fn to_json(&self) -> String {
        Value::Object(self.0.clone()).to_string()
    }

    pub fn get(&self, key: &str, fallback: Value) -> Value {
        self.0.get(key).cloned().unwrap_or(fallback)
    }

    pub fn set(&mut self, key: &str, value: Value) {
        self.0.insert(key.to_string(), value);
    }
}

pub fn audio_defaults() -> Map<String, Value> {
    let v = json!({
        "outputDeviceID": "", "micVolume": 50, "outputVolume": 100, "noiseGate": 50, "noiseGateRelease": 200,
        "rnnoiseEnabled": true, "autoGainEnabled": false, "autoGainTargetDb": -20, "compressorEnabled": true,
        "compressorAmount": 50, "voiceBitrateKbps": 510, "eSportsModeEnabled": false, "inputMode": "voice_activity",
        "pushToTalkKey": "", "pushToMuteKey": "", "muteHotkey": "", "deafenHotkey": "", "disconnectHotkey": "",
        "connectSoundEnabled": true, "disconnectSoundEnabled": true, "connectSoundVolume": 60, "disconnectSoundVolume": 60,
        "customConnectSoundFile": null, "customDisconnectSoundFile": null, "messageSoundEnabled": true, "messageSoundVolume": 60,
        "customMessageSoundFile": null, "ringtoneEnabled": true, "ringtoneVolume": 40, "customRingtoneFile": null,
        "notificationBadgeEnabled": true, "desktopNotificationsEnabled": true,
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

pub fn load_audio(store: &UserStore) -> Map<String, Value> {
    let mut out = Map::new();
    let mic = store.get("micID", Value::Null);
    let mic = match mic.as_str() {
        Some(s) if s != "undefined" && !s.trim().is_empty() => Value::from(s),
        _ => Value::Null,
    };
    out.insert("micID".into(), mic);
    for (key, fallback) in audio_defaults() {
        out.insert(key.clone(), store.get(&key, fallback));
    }
    out
}

pub fn audio_effects(audio: &Map<String, Value>) -> crate::voice_effects::Audio {
    let d = crate::voice_effects::DEFAULTS;
    let num = |k: &str, or: f64| audio.get(k).and_then(Value::as_f64).unwrap_or(or);
    let flag = |k: &str, or: bool| audio.get(k).and_then(Value::as_bool).unwrap_or(or);
    crate::voice_effects::Audio {
        volume: num("micVolume", d.volume),
        noise_gate: num("noiseGate", d.noise_gate),
        noise_gate_release_ms: num("noiseGateRelease", d.noise_gate_release_ms),
        auto_gain: flag("autoGainEnabled", d.auto_gain),
        auto_gain_target_db: num("autoGainTargetDb", d.auto_gain_target_db),
        compressor: flag("compressorEnabled", d.compressor),
        compressor_amount: num("compressorAmount", d.compressor_amount),
    }
}

pub fn voice_bitrate_kbps(audio: &Map<String, Value>) -> u32 {
    audio.get("voiceBitrateKbps").and_then(Value::as_f64).map_or(510, |v| v.max(0.0).round() as u32)
}

pub const USER_VOLUMES: &str = "userVolumes";
pub const USER_VOLUME_DEFAULT: u32 = 100;
pub const USER_VOLUME_MAX: u32 = 200;

pub fn user_volumes(store: &UserStore) -> std::collections::BTreeMap<String, u32> {
    let Some(Value::Object(all)) = store.0.get(USER_VOLUMES) else { return Default::default() };
    all.iter().filter_map(|(id, v)| Some((id.clone(), v.as_f64()?.clamp(0.0, f64::from(USER_VOLUME_MAX)).round() as u32))).collect()
}

pub fn set_user_volume(store: &mut UserStore, server_user_id: &str, percent: Option<u32>) {
    let mut all = match store.0.remove(USER_VOLUMES) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    match percent {
        Some(p) => {
            all.insert(server_user_id.to_string(), json!(p.min(USER_VOLUME_MAX)));
        }
        None => {
            all.remove(server_user_id);
        }
    }
    store.set(USER_VOLUMES, Value::Object(all));
}

pub fn user_volume_gain(volumes: &std::collections::BTreeMap<String, u32>, server_user_id: &str) -> f32 {
    volumes.get(server_user_id).copied().unwrap_or(USER_VOLUME_DEFAULT) as f32 / 100.0
}

pub fn save_audio_effects(store: &mut UserStore, a: &crate::voice_effects::Audio) {
    store.set("micVolume", json!(a.volume));
    store.set("noiseGate", json!(a.noise_gate));
    store.set("noiseGateRelease", json!(a.noise_gate_release_ms));
    store.set("autoGainEnabled", json!(a.auto_gain));
    store.set("autoGainTargetDb", json!(a.auto_gain_target_db));
    store.set("compressorEnabled", json!(a.compressor));
    store.set("compressorAmount", json!(a.compressor_amount));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_settings_round_trip_through_the_store() {
        let mut store = UserStore::default();
        let a = crate::voice_effects::Audio { volume: 80.0, noise_gate: 12.0, noise_gate_release_ms: 500.0, auto_gain: true, auto_gain_target_db: -12.0, compressor: false, compressor_amount: 20.0 };
        save_audio_effects(&mut store, &a);
        let back = UserStore::from_json(&store.to_json());
        assert_eq!(audio_effects(&load_audio(&back)), a);
        assert_eq!(audio_effects(&load_audio(&UserStore::default())), crate::voice_effects::DEFAULTS);
        assert_eq!(UserStore::from_json("not json"), UserStore::default());
    }

    #[test]
    fn per_person_volumes_are_one_map_keyed_by_server_user_id() {
        let mut store = UserStore::default();
        assert!(user_volumes(&store).is_empty());
        assert_eq!(user_volume_gain(&user_volumes(&store), "user_a"), 1.0);
        set_user_volume(&mut store, "user_a", Some(150));
        set_user_volume(&mut store, "user_b", Some(100));
        set_user_volume(&mut store, "user_c", Some(900));
        let back = UserStore::from_json(&store.to_json());
        assert_eq!(back.get(USER_VOLUMES, Value::Null), json!({ "user_a": 150, "user_b": 100, "user_c": 200 }));
        let v = user_volumes(&back);
        assert_eq!(user_volume_gain(&v, "user_a"), 1.5);
        assert_eq!(user_volume_gain(&v, "user_b"), 1.0);
        assert_eq!(user_volume_gain(&v, "user_c"), 2.0);
        set_user_volume(&mut store, "user_a", None);
        assert_eq!(store.get(USER_VOLUMES, Value::Null), json!({ "user_b": 100, "user_c": 200 }));
        store.set(USER_VOLUMES, json!({ "user_d": -5, "user_e": "loud", "user_f": 49.6 }));
        assert_eq!(user_volumes(&store).into_iter().collect::<Vec<_>>(), vec![("user_d".to_string(), 0), ("user_f".to_string(), 50)]);
        store.set(USER_VOLUMES, json!("broken"));
        set_user_volume(&mut store, "user_g", Some(0));
        assert_eq!(store.get(USER_VOLUMES, Value::Null), json!({ "user_g": 0 }));
    }

    #[test]
    fn voice_quality_starts_at_510_and_keeps_what_was_stored() {
        let mut store = UserStore::default();
        assert_eq!(voice_bitrate_kbps(&load_audio(&store)), 510);
        store.set("voiceBitrateKbps", json!(96));
        assert_eq!(voice_bitrate_kbps(&load_audio(&store)), 96);
        store.set("voiceBitrateKbps", json!("fast"));
        assert_eq!(voice_bitrate_kbps(&load_audio(&store)), 510);
    }
}
