//! `theme_settings_fixtures.jsonl` is what the client's own `useTheme` does,
//! run under bun with `localStorage`, `matchMedia` and React's hooks stood in
//! for: six stored states read back, then 61 setter calls in a row.

use gryt_core::js::number_to_string;
use gryt_core::theme::settings::ThemeSettings;
use serde_json::Value;
use std::collections::BTreeMap;

fn snap(s: &ThemeSettings) -> BTreeMap<String, String> {
    [
        ("appearancePreference", s.appearance_preference.clone()),
        ("accentColor", s.accent_color.clone()),
        ("grayColor", s.gray_color.clone()),
        ("radius", s.radius.clone()),
        ("emojiSize", number_to_string(s.emoji_size)),
        ("chatFontSize", number_to_string(s.chat_font_size)),
        ("messageStyle", s.message_style.clone()),
        ("ownMessageSide", s.own_message_side.clone()),
        ("uiScale", number_to_string(s.ui_scale)),
        ("resolvedAppearance", s.resolved_appearance().to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

fn want(v: &Value) -> BTreeMap<String, String> {
    v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect()
}

#[test]
fn theme_settings_match_gryt() {
    let mut s = ThemeSettings::load(&|_| None, false);
    let mut counts = [0; 2];
    for line in include_str!("theme_settings_fixtures.jsonl").lines().filter(|l| !l.trim().is_empty()) {
        let f: Value = serde_json::from_str(line).unwrap();
        match f["kind"].as_str().unwrap() {
            "load" => {
                let stored: BTreeMap<String, String> = want(&f["stored"]);
                let loaded = ThemeSettings::load(&|k| stored.get(k).cloned(), f["dark"].as_bool().unwrap());
                assert_eq!(snap(&loaded), want(&f["state"]), "load {}", f["stored"]);
                counts[0] += 1;
            }
            "op" => {
                let op = f["op"].as_str().unwrap();
                let num = || gryt_core::js::string_to_number(f["arg"].as_str().unwrap_or("NaN"));
                let text = || f["arg"].as_str().unwrap().to_string();
                let write = match op {
                    "setEmojiSize" => s.set_emoji_size(num()),
                    "setChatFontSize" => s.set_chat_font_size(num()),
                    "setUiScale" => s.set_ui_scale(num()),
                    "zoomIn" => s.zoom_in(),
                    "zoomOut" => s.zoom_out(),
                    "resetZoom" => s.reset_zoom(),
                    "setAppearancePreference" => s.set_appearance_preference(&text()),
                    "setAccentColor" => s.set_accent_color(&text()),
                    "setGrayColor" => s.set_gray_color(&text()),
                    "setRadius" => s.set_radius(&text()),
                    "setMessageStyle" => s.set_message_style(&text()),
                    "setOwnMessageSide" => s.set_own_message_side(&text()),
                    other => panic!("unknown op {other}"),
                };
                let writes = f["writes"].as_array().unwrap();
                assert_eq!(writes.len(), 1, "{op}");
                assert_eq!((write.0, write.1.as_str()), (writes[0][0].as_str().unwrap(), writes[0][1].as_str().unwrap()), "{op} {}", f["arg"]);
                assert_eq!(snap(&s), want(&f["state"]), "{op} {}", f["arg"]);
                counts[1] += 1;
            }
            other => panic!("unknown row {other}"),
        }
    }
    assert_eq!(counts, [6, 61]);
}
