//! App-wide switches from `useSettings`, read from the per-user store at launch and written
//! back under Gryt's keys whenever one changes.

use std::sync::atomic::{AtomicBool, Ordering};

pub static BLUR_PROFANITY: AtomicBool = AtomicBool::new(true);
pub static AUTO_LOAD_EMBEDS: AtomicBool = AtomicBool::new(false);
pub static MIC_SILENT_DISMISSED: AtomicBool = AtomicBool::new(false);

/// Each switch, its key, and Gryt's default for it.
fn switches() -> [(&'static AtomicBool, &'static str, bool); 9] {
    [
        (&BLUR_PROFANITY, "blurProfanity", true),
        (&AUTO_LOAD_EMBEDS, "autoLoadEmbeds", false),
        (&crate::debug_overlay::SHOW_ADVANCED, "showAdvanced", false),
        (&crate::debug_overlay::SHOW_MIC, "showDebugOverlay", false),
        (&crate::debug_overlay::SHOW_VIDEO, "showVideoDebugOverlay", false),
        (&crate::debug_overlay::SHOW_PEER_LATENCY, "showPeerLatency", true),
        (&crate::add_server::OFFICIAL_HIDDEN, "officialServerHidden", false),
        (&MIC_SILENT_DISMISSED, "micSilentWarningDismissed", false),
        (&crate::appearance::GOOGLE_FONTS, "googleFontsEnabled", false),
    ]
}

/// Once, before the first frame. A stored value that isn't a boolean reads as the default.
pub fn load() {
    let store = crate::user_store_file::read();
    for (flag, key, default) in switches() {
        flag.store(store.get(key, default.into()).as_bool().unwrap_or(default), Ordering::Relaxed);
    }
    let theme = crate::local_store::theme();
    crate::message_style::load(&theme);
    crate::display::load(&theme);
    crate::appearance::refresh();
}

/// Every switch by its key, as it stands now.
pub fn snapshot() -> std::collections::BTreeMap<&'static str, bool> {
    switches().into_iter().map(|(flag, key, _)| (key, flag.load(Ordering::Relaxed))).collect()
}

/// `set` by Gryt's key. False when no switch has that key.
pub fn set_key(key: &str, on: bool) -> bool {
    match switches().into_iter().find(|(_, k, _)| *k == key) {
        Some((flag, ..)) => {
            set(flag, on);
            true
        }
        None => false,
    }
}

pub fn get(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

/// Sets a switch and stores it.
pub fn set(flag: &'static AtomicBool, on: bool) {
    flag.store(on, Ordering::Relaxed);
    if let Some((_, key, _)) = switches().into_iter().find(|(f, ..)| std::ptr::eq(*f, flag)) {
        crate::user_store_file::set(key, on.into());
    }
}
