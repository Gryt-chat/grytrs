use gryt_core::theme::create::{create_gryt_theme, Appearance, TOKENS};
use gryt_core::theme::document::{encode_gryt_theme, gryt_theme, theme_to_options, GrytTheme};
use gryt_core::theme::presets::{by_collection, preset};
use gryt_core::theme::saved::{new_id, SavedThemes, THEMES_KEY};
use gryt_core::theme::share::import_theme;
use gryt_session::storage::Storage;
use serde_json::{json, Value};

const GENERATOR: &str = "https://ui.gryt.chat/theme/generator";
const SWATCHES: [&str; 5] = ["accent", "secondary", "success", "warning", "danger"];

fn saved(store: Option<&dyn Storage>) -> SavedThemes {
    let raw = store.and_then(|s| s.get(THEMES_KEY).ok().flatten()).map(|b| String::from_utf8_lossy(&b).into_owned());
    SavedThemes::load(raw.as_deref(), None)
}

fn keep(store: Option<&dyn Storage>, themes: &SavedThemes) -> Result<(), String> {
    store.ok_or("Nowhere to keep it on this device.")?.put(THEMES_KEY, themes.storage().0.as_bytes())
}

fn colours(theme: &GrytTheme, appearance: Appearance) -> Value {
    let vars = create_gryt_theme(&theme_to_options(theme, appearance));
    let kebab = |k: &str| k.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['-', c.to_ascii_lowercase()] } else { vec![c] }).collect::<String>();
    TOKENS.iter().map(|(k, _)| (k.to_string(), json!(vars.get(&format!("--gryt-{}", kebab(k))))) ).collect::<serde_json::Map<_, _>>().into()
}

pub fn presets(store: Option<&dyn Storage>) -> Value {
    let collections: Vec<Value> = by_collection()
        .into_iter()
        .map(|(name, note, list)| {
            let themes: Vec<Value> = list.iter().map(|p| json!({ "id": format!("preset:{}", p.id), "name": p.name, "note": p.note, "source": p.source, "accent": p.theme.hue.get("accent") })).collect();
            json!({ "name": name, "note": note, "themes": themes })
        })
        .collect();
    let yours: Vec<Value> = saved(store)
        .themes
        .iter()
        .map(|t| json!({ "id": t.id, "name": t.name, "note": "Imported", "accent": t.theme.hue.get("accent"), "link": format!("{GENERATOR}?{}", gryt_core::js::search_string(&encode_gryt_theme(&t.theme, None))) }))
        .collect();
    json!({ "type": "theme_presets", "collections": collections, "yours": yours })
}

pub fn read(command: &Value) -> Value {
    match import_theme(command["input"].as_str().unwrap_or_default()) {
        Ok((theme, _)) => json!({ "type": "theme_read", "name": theme.name.as_deref().unwrap_or("Imported theme"), "swatches": SWATCHES.iter().map(|k| theme.hue.get(*k)).collect::<Vec<_>>() }),
        Err(e) => json!({ "type": "theme_read", "error": e }),
    }
}

pub fn save(store: Option<&dyn Storage>, command: &Value) -> Value {
    let Ok((theme, _)) = import_theme(command["input"].as_str().unwrap_or_default()) else { return json!({ "type": "theme_saved", "error": "No theme in that." }) };
    let mut themes = saved(store);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let id = themes.save(new_id(now.as_millis() as u64, f64::from(now.subsec_nanos()) / 1e9), command["name"].as_str().unwrap_or_default(), &theme, now.as_millis() as f64);
    match keep(store, &themes) {
        Ok(()) => json!({ "type": "theme_saved", "id": id }),
        Err(e) => json!({ "type": "theme_saved", "error": format!("Couldn't save the theme: {e}") }),
    }
}

pub fn delete(store: Option<&dyn Storage>, command: &Value) -> Value {
    let mut themes = saved(store);
    themes.delete(command["id"].as_str().unwrap_or_default());
    match keep(store, &themes) {
        Ok(()) => presets(store),
        Err(e) => json!({ "type": "error", "message": format!("Couldn't delete the theme: {e}") }),
    }
}

pub fn resolve(store: Option<&dyn Storage>, command: &Value) -> Value {
    let id = command["id"].as_str().filter(|id| *id != "preset:gryt");
    let yours = saved(store);
    let theme = match id {
        None => Some(gryt_theme()),
        Some(id) => match id.strip_prefix("preset:") {
            Some(p) => preset(p).map(|p| &p.theme),
            None => yours.themes.iter().find(|t| t.id == id).map(|t| &t.theme),
        },
    };
    let Some(theme) = theme else { return json!({ "type": "theme", "id": id, "error": "That theme isn't here any more." }) };
    json!({ "type": "theme", "id": id, "dark": colours(theme, Appearance::Dark), "light": colours(theme, Appearance::Light) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gryt_is_the_default_and_a_preset_changes_the_palette() {
        let own = resolve(None, &json!({}));
        assert_eq!((own["dark"]["bg"].as_str(), own["light"]["bg"].as_str()), (Some("#111318"), Some("#f1f2f7")));
        assert_eq!(own["dark"].as_object().unwrap().len(), TOKENS.len());
        let listed = presets(None);
        let other = listed["collections"].as_array().unwrap().iter().flat_map(|c| c["themes"].as_array().unwrap()).find(|t| t["id"] != "preset:gryt").unwrap();
        let picked = resolve(None, &json!({ "id": other["id"] }));
        assert_eq!(picked["dark"]["accent"], other["accent"]);
        assert!(resolve(None, &json!({ "id": "preset:nope" }))["error"].is_string());
    }

    #[test]
    fn an_imported_link_is_kept_listed_used_and_deleted() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let link = "https://ui.gryt.chat/theme/generator?accent=ff0000";
        assert_eq!(read(&json!({ "input": link }))["swatches"][0], "#ff0000");
        assert!(read(&json!({ "input": "nonsense" }))["error"].is_string());
        let id = save(s, &json!({ "input": link, "name": "Red" }))["id"].as_str().unwrap().to_string();
        let yours = presets(s)["yours"].clone();
        assert_eq!((yours[0]["name"].as_str(), yours[0]["accent"].as_str()), (Some("Red"), Some("#ff0000")));
        assert!(yours[0]["link"].as_str().unwrap().contains("accent=ff0000"));
        assert_eq!(resolve(s, &json!({ "id": id }))["dark"]["accent"], "#ff0000");
        assert_eq!(delete(s, &json!({ "id": id }))["yours"].as_array().unwrap().len(), 0);
        assert!(resolve(s, &json!({ "id": id }))["error"].is_string());
    }
}
