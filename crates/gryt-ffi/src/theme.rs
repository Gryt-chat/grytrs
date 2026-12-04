use gryt_core::theme::create::{create_gryt_theme, Appearance, TOKENS};
use gryt_core::theme::document::{gryt_theme, theme_to_options, GrytTheme};
use gryt_core::theme::presets::{by_collection, preset};
use serde_json::{json, Value};

fn colours(theme: &GrytTheme, appearance: Appearance) -> Value {
    let vars = create_gryt_theme(&theme_to_options(theme, appearance));
    let kebab = |k: &str| k.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['-', c.to_ascii_lowercase()] } else { vec![c] }).collect::<String>();
    TOKENS.iter().map(|(k, _)| (k.to_string(), json!(vars.get(&format!("--gryt-{}", kebab(k))))) ).collect::<serde_json::Map<_, _>>().into()
}

pub fn presets() -> Value {
    let collections: Vec<Value> = by_collection()
        .into_iter()
        .map(|(name, note, list)| {
            let themes: Vec<Value> = list.iter().map(|p| json!({ "id": format!("preset:{}", p.id), "name": p.name, "note": p.note, "source": p.source, "accent": p.theme.hue.get("accent") })).collect();
            json!({ "name": name, "note": note, "themes": themes })
        })
        .collect();
    json!({ "type": "theme_presets", "collections": collections })
}

pub fn resolve(command: &Value) -> Value {
    let id = command["id"].as_str().filter(|id| *id != "preset:gryt");
    let theme = match id {
        None => Some(gryt_theme()),
        Some(id) => id.strip_prefix("preset:").and_then(preset).map(|p| &p.theme),
    };
    let Some(theme) = theme else { return json!({ "type": "theme", "id": id, "error": "That theme isn't here any more." }) };
    json!({ "type": "theme", "id": id, "dark": colours(theme, Appearance::Dark), "light": colours(theme, Appearance::Light) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gryt_is_the_default_and_a_preset_changes_the_palette() {
        let own = resolve(&json!({}));
        assert_eq!((own["dark"]["bg"].as_str(), own["light"]["bg"].as_str()), (Some("#111318"), Some("#f1f2f7")));
        assert_eq!(own["dark"].as_object().unwrap().len(), TOKENS.len());
        let listed = presets();
        let other = listed["collections"].as_array().unwrap().iter().flat_map(|c| c["themes"].as_array().unwrap()).find(|t| t["id"] != "preset:gryt").unwrap();
        let picked = resolve(&json!({ "id": other["id"] }));
        assert_eq!(picked["dark"]["accent"], other["accent"]);
        assert!(resolve(&json!({ "id": "preset:nope" }))["error"].is_string());
    }
}
