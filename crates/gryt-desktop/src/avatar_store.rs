//! `avatarStore.ts`: the picture this device keeps as your avatar, which All Servers shows,
//! Sync sends and a server with none gets on join.

use std::sync::{Arc, Mutex};

static SHOWN: Mutex<Option<Option<Arc<gpui::Image>>>> = Mutex::new(None);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("avatar"))
}

/// `getStoredAvatar`.
pub fn get() -> Option<Vec<u8>> {
    path().and_then(|p| std::fs::read(p).ok()).filter(|b| !b.is_empty())
}

/// `setAvatarFile`.
pub fn set(bytes: &[u8]) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, bytes);
    }
    *SHOWN.lock().expect("avatar") = None;
}

/// `setAvatarFile(null)`.
pub fn clear() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
    *SHOWN.lock().expect("avatar") = None;
}

/// `avatarDataUrl`, read once per change.
pub fn image() -> Option<Arc<gpui::Image>> {
    SHOWN
        .lock()
        .expect("avatar")
        .get_or_insert_with(|| {
            let bytes = get()?;
            let format = match crate::avatar_change::mime_of(&bytes)? {
                "image/png" => gpui::ImageFormat::Png,
                "image/jpeg" => gpui::ImageFormat::Jpeg,
                "image/gif" => gpui::ImageFormat::Gif,
                _ => gpui::ImageFormat::Webp,
            };
            Some(Arc::new(gpui::Image::from_bytes(format, bytes)))
        })
        .clone()
}
