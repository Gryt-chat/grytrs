use gryt_core::lang::{Msg, tr};
use gryt_core::trf;
use gryt_core::dm_theme_art::{app_theme, APP_PREFIX};
use gryt_core::theme::create::{create_gryt_theme, with_readable_text, Appearance, TOKENS};
use gryt_core::theme::document::{encode_gryt_theme, gryt_theme, theme_hues, theme_to_options, GrytTheme};
use gryt_core::theme::editor::{hue_slot, HUE_GROUPS, HUE_LABELS, NEUTRAL_LABELS, SURFACE_KEYS, TEXT_KEYS};
use gryt_core::theme::picker::{hex_to_hsv, hsv_to_hex};
use gryt_core::theme::presets::{by_collection, preset};
use gryt_core::theme::saved::{new_id, SavedThemes, THEMES_KEY};
use gryt_core::theme::share::import_theme;
use gryt_session::storage::Storage;
use serde_json::{json, Value};

const GENERATOR: &str = "https://ui.gryt.chat/theme/generator";
const SWATCHES: [&str; 5] = ["accent", "secondary", "success", "warning", "danger"];

pub fn saved(store: Option<&dyn Storage>) -> SavedThemes {
    let raw = store.and_then(|s| s.get(THEMES_KEY).ok().flatten()).map(|b| String::from_utf8_lossy(&b).into_owned());
    SavedThemes::load(raw.as_deref(), None)
}

fn keep(store: Option<&dyn Storage>, themes: &SavedThemes) -> Result<(), String> {
    store.ok_or(tr("Nowhere to keep it on this device."))?.put(THEMES_KEY, themes.storage().0.as_bytes())
}

pub fn colours(theme: &GrytTheme, appearance: Appearance) -> Value {
    let vars = create_gryt_theme(&theme_to_options(theme, appearance));
    let kebab = |k: &str| k.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['-', c.to_ascii_lowercase()] } else { vec![c] }).collect::<String>();
    // The accent for words: the plain one is too pale to read on a light surface.
    let words = ("accentText".to_string(), json!(with_readable_text(&vars).get("--gryt-accent-11")));
    TOKENS.iter().map(|(k, _)| (k.to_string(), json!(vars.get(&format!("--gryt-{}", kebab(k)))))).chain([words]).collect::<serde_json::Map<_, _>>().into()
}

pub fn presets(store: Option<&dyn Storage>) -> Value {
    let collections: Vec<Value> = by_collection()
        .into_iter()
        .map(|(name, note, list)| {
            let themes: Vec<Value> = list.iter().map(|p| json!({ "id": format!("preset:{}", p.id), "name": p.name, "note": p.note, "source": p.source, "accent": p.theme.hue.get("accent") })).collect();
            json!({ "name": tr(name), "note": tr(note), "themes": themes })
        })
        .collect();
    let yours: Vec<Value> = saved(store)
        .themes
        .iter()
        .map(|t| json!({ "id": t.id, "name": t.name, "note": tr("Imported"), "accent": t.theme.hue.get("accent"), "link": format!("{GENERATOR}?{}", gryt_core::js::search_string(&encode_gryt_theme(&t.theme, None))) }))
        .collect();
    json!({ "type": "theme_presets", "collections": collections, "yours": yours })
}

pub fn read(command: &Value) -> Value {
    match import_theme(command["input"].as_str().unwrap_or_default()) {
        Ok((theme, _)) => json!({ "type": "theme_read", "name": theme.name.as_deref().unwrap_or(tr("Imported theme")), "swatches": SWATCHES.iter().map(|k| theme.hue.get(*k)).collect::<Vec<_>>() }),
        Err(e) => json!({ "type": "theme_read", "error": e }),
    }
}

fn add(themes: &mut SavedThemes, name: &str, theme: &GrytTheme) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    themes.save(new_id(now.as_millis() as u64, f64::from(now.subsec_nanos()) / 1e9), name, theme, now.as_millis() as f64)
}

pub fn save(store: Option<&dyn Storage>, command: &Value) -> Value {
    let Ok((theme, _)) = import_theme(command["input"].as_str().unwrap_or_default()) else { return json!({ "type": "theme_saved", "error": tr("No theme in that.") }) };
    let mut themes = saved(store);
    let id = add(&mut themes, command["name"].as_str().unwrap_or_default(), &theme);
    match keep(store, &themes) {
        Ok(()) => json!({ "type": "theme_saved", "id": id }),
        Err(e) => json!({ "type": "theme_saved", "error": trf!("Couldn't save the theme: {why}", why = e) }),
    }
}

pub fn delete(store: Option<&dyn Storage>, command: &Value) -> Value {
    let mut themes = saved(store);
    themes.delete(command["id"].as_str().unwrap_or_default());
    match keep(store, &themes) {
        Ok(()) => presets(store),
        Err(e) => json!({ "type": "error", "message": trf!("Couldn't delete the theme: {why}", why = e) }),
    }
}

fn lookup(yours: &SavedThemes, id: Option<&str>) -> Option<(GrytTheme, String)> {
    match id.filter(|id| *id != "preset:gryt") {
        None => Some((gryt_theme().clone(), "Gryt".into())),
        Some(id) if id.starts_with(APP_PREFIX) => {
            crate::dm_theme::load();
            // Gryt's own colours until the index that has this theme is here. Saying it's gone would make the app forget it.
            Some(app_theme(id).map_or_else(|| (gryt_theme().clone(), "Gryt".into()), |a| (a.theme.clone(), a.theme.name.clone().unwrap_or_default())))
        }
        Some(id) => match id.strip_prefix("preset:") {
            Some(p) => preset(p).map(|p| (p.theme.clone(), p.name.to_string())),
            None => yours.themes.iter().find(|t| t.id == id).map(|t| (t.theme.clone(), t.name.clone())),
        },
    }
}

pub fn resolve(store: Option<&dyn Storage>, command: &Value) -> Value {
    let id = command["id"].as_str().filter(|id| *id != "preset:gryt");
    let Some((theme, _)) = lookup(&saved(store), id) else { return json!({ "type": "theme", "id": id, "error": tr("That theme isn't here any more.") }) };
    let chat = crate::dm_theme::of_app(id);
    let side = |key: &str, a: Appearance| {
        let mut all = colours(&theme, a);
        if let (Some(all), Some(over)) = (all.as_object_mut(), chat[key]["tokens"].as_object()) {
            all.extend(over.clone());
        }
        all
    };
    json!({ "type": "theme", "id": id, "dark": side("dark", Appearance::Dark), "light": side("light", Appearance::Light), "chat": chat })
}

fn appearance(command: &Value) -> Appearance {
    if command["appearance"] == "light" { Appearance::Light } else { Appearance::Dark }
}

fn editor_view(id: Option<&str>, name: &str, theme: &GrytTheme, a: Appearance) -> Value {
    let label = |table: &[(&str, Msg)], key: &str| table.iter().find(|(k, _)| *k == key).map_or(key.to_string(), |(_, l)| tr(*l).to_string());
    let neutrals = if a == Appearance::Light { &theme.light } else { &theme.dark };
    let neutral = |title: &str, keys: &[&str]| json!({ "title": title, "rows": keys.iter().map(|k| json!({ "kind": "neutral", "key": k, "label": label(&NEUTRAL_LABELS, k), "value": neutrals.get(*k) })).collect::<Vec<_>>() });
    let hues = theme_hues(theme, a);
    let mut groups = vec![neutral(tr("Surfaces"), &SURFACE_KEYS), neutral(tr("Text"), &TEXT_KEYS)];
    groups.extend(HUE_GROUPS.iter().map(|(title, keys, _)| json!({ "title": tr(*title), "rows": keys.iter().map(|k| json!({ "kind": "hue", "key": k, "label": label(&HUE_LABELS, k), "value": hues.get(*k) })).collect::<Vec<_>>() })));
    json!({ "type": "theme_editor", "id": id, "name": name, "appearance": if a == Appearance::Light { "light" } else { "dark" }, "groups": groups })
}

pub fn editor(store: Option<&dyn Storage>, command: &Value) -> Value {
    let id = command["id"].as_str();
    let yours = saved(store);
    let (theme, name) = lookup(&yours, id).unwrap_or_else(|| (gryt_theme().clone(), "Gryt".into()));
    let custom = id.filter(|id| yours.themes.iter().any(|t| t.id == *id));
    editor_view(custom, &name, &theme, appearance(command))
}

// Editing a preset forks a "<name> copy" on the first change; a theme already on the phone is written in place.
pub fn edit(store: Option<&dyn Storage>, command: &Value) -> Value {
    let Some(value) = command["value"].as_str().and_then(hex_to_hsv).map(hsv_to_hex) else { return json!({ "type": "error", "message": tr("That isn't a colour.") }) };
    let (a, key) = (appearance(command), command["key"].as_str().unwrap_or_default().to_string());
    let mut themes = saved(store);
    let id = command["id"].as_str();
    let Some((mut theme, name)) = lookup(&themes, id) else { return json!({ "type": "error", "message": tr("That theme isn't here any more.") }) };
    if command["kind"] == "neutral" {
        if a == Appearance::Light { &mut theme.light } else { &mut theme.dark }.insert(key, value);
    } else if hue_slot(&theme, a) == "lightHue" {
        theme.light_hue.get_or_insert_with(Default::default).insert(key, value);
    } else {
        theme.hue.insert(key, value);
    }
    let (id, name) = match themes.themes.iter_mut().find(|t| Some(t.id.as_str()) == id) {
        Some(entry) => {
            entry.theme = GrytTheme { name: Some(entry.name.clone()), ..theme.clone() };
            (entry.id.clone(), name)
        }
        None => {
            let copy = format!("{name} copy");
            (add(&mut themes, &copy, &theme), copy)
        }
    };
    match keep(store, &themes) {
        Ok(()) => json!({ "type": "theme_edited", "editor": editor_view(Some(&id), &name, &theme, a) }),
        Err(e) => json!({ "type": "error", "message": trf!("Couldn't save the colour: {why}", why = e) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gryt_is_the_default_and_a_preset_changes_the_palette() {
        let own = resolve(None, &json!({}));
        assert_eq!((own["dark"]["bg"].as_str(), own["light"]["bg"].as_str()), (Some("#111318"), Some("#f1f2f7")));
        assert_eq!(own["dark"].as_object().unwrap().len(), TOKENS.len() + 1);
        assert_eq!((own["dark"]["accentText"].as_str(), own["light"]["accentText"].as_str()), (Some("#c3c1ff"), Some("#5246a7")));
        let listed = presets(None);
        let other = listed["collections"].as_array().unwrap().iter().flat_map(|c| c["themes"].as_array().unwrap()).find(|t| t["id"] != "preset:gryt").unwrap();
        let picked = resolve(None, &json!({ "id": other["id"] }));
        assert_eq!(picked["dark"]["accent"], other["accent"]);
        assert!(resolve(None, &json!({ "id": "preset:nope" }))["error"].is_string());
    }

    #[test]
    fn a_painted_theme_colours_the_app_and_dresses_its_chats() {
        let own = resolve(None, &json!({ "id": "art:dunes" }));
        assert_eq!((own["chat"]["id"].as_str(), own["chat"]["light"]["art"].as_bool()), (Some("dunes"), Some(true)));
        assert_eq!(own["dark"]["bg"], own["chat"]["dark"]["tokens"]["bg"]);
        assert_eq!(own["dark"].as_object().unwrap().len(), TOKENS.len() + 1);
        assert!(resolve(None, &json!({}))["chat"].is_null());
        let not_yet = resolve(None, &json!({ "id": "art:nope" }));
        assert!(not_yet["error"].is_null() && not_yet["chat"].is_null() && not_yet["id"] == "art:nope");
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

    #[test]
    fn editing_a_preset_forks_a_copy_and_then_writes_into_it() {
        let store = crate::test_store::Memory::default();
        let s: Option<&dyn Storage> = Some(&store);
        let view = editor(s, &json!({ "appearance": "dark" }));
        assert!(view["id"].is_null());
        assert_eq!(view["groups"][0]["rows"][0]["key"], "bg");
        let first = edit(s, &json!({ "appearance": "dark", "kind": "hue", "key": "accent", "value": "#FF0000" }))["editor"].clone();
        let id = first["id"].as_str().unwrap().to_string();
        assert_eq!(first["name"], "Gryt copy");
        let second = edit(s, &json!({ "id": id, "appearance": "light", "kind": "neutral", "key": "bg", "value": "#eeeeee" }))["editor"].clone();
        assert_eq!(second["id"], id.as_str());
        assert_eq!(presets(s)["yours"].as_array().unwrap().len(), 1);
        let used = resolve(s, &json!({ "id": id }));
        assert_eq!((used["dark"]["accent"].as_str(), used["light"]["bg"].as_str()), (Some("#ff0000"), Some("#eeeeee")));
        assert_eq!(edit(s, &json!({ "id": id, "kind": "hue", "key": "accent", "value": "red" }))["type"], "error");
    }
}
