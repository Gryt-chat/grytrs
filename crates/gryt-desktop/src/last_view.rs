//! `lastView.ts`'s store for `useRememberView`: what was on screen, in one JSON
//! file in the port's data folder, so the next launch opens there.

use std::sync::Mutex;

use gryt_core::last_view::{last_view_from, last_view_value, LastView};

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("last-view.json"))
}

/// What was written last, so a frame that changes nothing writes nothing.
static WRITTEN: Mutex<Option<LastView>> = Mutex::new(None);

/// `readLastView`: anything unreadable is nothing, and the rail's top server opens.
pub fn read() -> Option<LastView> {
    let text = std::fs::read_to_string(path()?).ok()?;
    let view = last_view_from(&serde_json::from_str(&text).ok()?)?;
    *WRITTEN.lock().expect("last view") = Some(view.clone());
    Some(view)
}

/// `writeLastView`. A full or blocked disk opens the top of the rail next time, and nothing else.
pub fn write(view: LastView) {
    let mut written = WRITTEN.lock().expect("last view");
    if written.as_ref() == Some(&view) {
        return;
    }
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, last_view_value(&view).to_string());
    }
    *written = Some(view);
}
