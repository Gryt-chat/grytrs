//! The server identity pins, in `%APPDATA%/gryt-rs/server-pins.json`, shared by every
//! connection so a key seen at one address is known at the next.

use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::server_pins::Pins;

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("server-pins.json"))
}

static PINS: LazyLock<Arc<Mutex<Pins>>> = LazyLock::new(|| {
    let mut pins: Pins = path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let before = pins.clone();
    pins.clear_withdrawn_blocks_once();
    if pins != before {
        save(&pins);
    }
    Arc::new(Mutex::new(pins))
});

pub fn shared() -> Arc<Mutex<Pins>> {
    PINS.clone()
}

/// A file that can't be written loses the pins at the next launch, which is a first join again.
pub fn save(pins: &Pins) {
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string(pins)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}
