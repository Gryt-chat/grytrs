use std::collections::BTreeMap;

use gryt_core::theme::settings::ThemeSettings;

pub fn config_base() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))
}

fn path() -> Option<std::path::PathBuf> {
    let base = config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("local-storage.json"))
}

fn read() -> BTreeMap<String, String> {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn set_item(key: &str, value: String) {
    let mut all = read();
    all.insert(key.to_string(), value);
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string(&all)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}

pub fn contact_prefs() -> gryt_core::contact_prefs::Stored {
    use gryt_core::contact_prefs as cp;
    cp::parse_stored(&get_item(cp::STORAGE_KEY).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
}

pub fn save_contact_prefs(stored: &gryt_core::contact_prefs::Stored) {
    use gryt_core::contact_prefs as cp;
    set_item(cp::STORAGE_KEY, cp::to_json(stored).to_string());
}

pub fn remove_item(key: &str) {
    let mut all = read();
    if all.remove(key).is_some() {
        if let (Some(p), Ok(text)) = (path(), serde_json::to_string(&all)) {
            let _ = std::fs::write(p, text);
        }
    }
}

pub fn get_item(key: &str) -> Option<String> {
    read().remove(key)
}

pub fn theme() -> ThemeSettings {
    theme_with(true)
}

pub fn theme_with(system_dark: bool) -> ThemeSettings {
    let all = read();
    ThemeSettings::load(&|k| all.get(k).cloned(), system_dark)
}

pub fn save(write: impl FnOnce(&mut ThemeSettings) -> (&'static str, String)) {
    let (key, value) = write(&mut theme());
    set_item(key, value);
}
