use std::sync::Mutex;

use gryt_core::last_view::{last_view_from, last_view_value, LastView};

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("last-view.json"))
}

static WRITTEN: Mutex<Option<LastView>> = Mutex::new(None);

pub fn read() -> Option<LastView> {
    let text = std::fs::read_to_string(path()?).ok()?;
    let view = last_view_from(&serde_json::from_str(&text).ok()?)?;
    *WRITTEN.lock().expect("last view") = Some(view.clone());
    Some(view)
}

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
