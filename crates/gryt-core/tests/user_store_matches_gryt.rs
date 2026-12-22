use gryt_core::user_store::{load_audio, UserStore};
use serde_json::Value;

#[test]
fn audio_settings_load_as_gryts_do() {
    let rows: Vec<Value> = serde_json::from_str(include_str!("user_store_fixtures.json")).unwrap();
    assert_eq!(rows.len(), 8);
    for row in rows {
        let store = UserStore(row["cache"].as_object().unwrap().clone());
        let got = Value::Object(load_audio(&store));
        let mut want = row["result"].clone();
        // GrytRS starts the mic at 100, where the TypeScript client starts it at 50. Saved values match.
        if row["cache"].get("micVolume").is_none() {
            want["micVolume"] = 100.into();
        }
        assert_eq!(got, want, "{}", row["cache"]);
    }
}
