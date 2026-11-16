//! `cardPresets.ts`'s store: `card-presets.json` in the port's data folder, and the banners
//! beside it in `card-presets/`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gryt_core::card_presets::{Preset, Presets, StoredBanner};
use gryt_core::card_style::CardStyle;

fn base() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))?;
    Some(PathBuf::from(base).join("gryt-rs"))
}

fn banner_path(file: &str) -> Option<PathBuf> {
    Some(base()?.join("card-presets").join(file))
}

static HELD: Mutex<Option<Presets>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Presets) -> T) -> T {
    let mut held = HELD.lock().expect("card presets");
    let presets = held.get_or_insert_with(|| {
        let text = base().and_then(|b| std::fs::read_to_string(b.join("card-presets.json")).ok());
        text.and_then(|t| serde_json::from_str(&t).ok()).map(|v| Presets::from_json(&v)).unwrap_or_default()
    });
    f(presets)
}

/// The list, then any kept banner nothing points at any more. A failed write only costs the
/// presets, as in Gryt.
fn write(presets: &Presets) {
    let Some(base) = base() else { return };
    let _ = std::fs::create_dir_all(base.join("card-presets"));
    let _ = std::fs::write(base.join("card-presets.json"), presets.to_json().to_string());
    let used = presets.files();
    for entry in std::fs::read_dir(base.join("card-presets")).into_iter().flatten().flatten() {
        if !used.iter().any(|f| entry.file_name().to_str() == Some(*f)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn list() -> Vec<Preset> {
    with(|p| p.list.clone())
}

fn same_file(a: &StoredBanner, b: &StoredBanner) -> bool {
    let read = |s: &StoredBanner| banner_path(&s.file).and_then(|p| std::fs::read(p).ok());
    a.file == b.file || matches!((read(a), read(b)), (Some(x), Some(y)) if x == y)
}

/// `saveCardPreset`: `banner` is what the Save sent, None when it didn't touch the banner.
pub fn save(style: &CardStyle, banner: Option<Option<(&[u8], &'static str)>>) {
    let stored = banner.map(|b| {
        b.and_then(|(bytes, mime)| {
            let file = format!("{}.{}", gryt_core::card_presets::new_id(), mime.rsplit('/').next().unwrap_or("bin"));
            let path = banner_path(&file)?;
            let _ = std::fs::create_dir_all(path.parent()?);
            std::fs::write(path, bytes).ok()?;
            Some(StoredBanner { file, mime: mime.to_string() })
        })
    });
    with(|p| {
        p.save(style, stored, gryt_core::card_presets::new_id(), crate::now_ms(), &same_file);
        write(p);
    });
}

pub fn forget(id: &str) {
    with(|p| {
        p.forget(id);
        write(p);
    });
}

pub fn bytes(banner: &StoredBanner) -> Option<Vec<u8>> {
    std::fs::read(banner_path(&banner.file)?).ok()
}

/// The kept banner decoded once, under the key `banner` holds it by.
pub fn picture(banner: &StoredBanner) -> Option<(String, Arc<image::RgbaImage>)> {
    let key = format!("preset:{}", banner.file);
    if let Some(p) = crate::banner::held(&key) {
        return Some((key, p));
    }
    let picture = image::load_from_memory(&bytes(banner)?).ok()?.into_rgba8();
    crate::banner::put(&key, picture);
    Some((key.clone(), crate::banner::held(&key)?))
}
