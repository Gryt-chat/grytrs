use std::sync::atomic::{AtomicBool, Ordering};

pub static BLUR_PROFANITY: AtomicBool = AtomicBool::new(true);
pub static AUTO_LOAD_EMBEDS: AtomicBool = AtomicBool::new(false);
pub static MIC_SILENT_DISMISSED: AtomicBool = AtomicBool::new(false);
pub static EXCLUSIVE_AUDIO: AtomicBool = AtomicBool::new(false);
pub static EXCLUSIVE_MIC: AtomicBool = AtomicBool::new(false);

// The helper's mask: 1 the output, 2 the mic.
pub fn exclusive_mask() -> u8 {
    u8::from(EXCLUSIVE_AUDIO.load(Ordering::Relaxed)) | u8::from(EXCLUSIVE_MIC.load(Ordering::Relaxed)) << 1
}
pub static SHOW_DM_THEMES: AtomicBool = AtomicBool::new(true);
static USER_VOLUMES: std::sync::Mutex<std::collections::BTreeMap<String, u32>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

pub fn user_volumes() -> std::collections::BTreeMap<String, u32> {
    USER_VOLUMES.lock().expect("user volumes").clone()
}

pub fn user_volume(server_user_id: &str) -> u32 {
    USER_VOLUMES.lock().expect("user volumes").get(server_user_id).copied().unwrap_or(gryt_core::user_store::USER_VOLUME_DEFAULT)
}

pub fn set_user_volume(server_user_id: &str, percent: Option<u32>) {
    *USER_VOLUMES.lock().expect("user volumes") = crate::user_store_file::set_user_volume(server_user_id, percent);
}

fn switches() -> [(&'static AtomicBool, &'static str, bool); 17] {
    [
        (&BLUR_PROFANITY, "blurProfanity", true),
        (&AUTO_LOAD_EMBEDS, "autoLoadEmbeds", false),
        (&crate::debug_overlay::SHOW_ADVANCED, "showAdvanced", false),
        (&crate::debug_overlay::SHOW_MIC, "showDebugOverlay", false),
        (&crate::debug_overlay::SHOW_VIDEO, "showVideoDebugOverlay", false),
        (&crate::debug_overlay::SHOW_BROWSER, "showBrowserDebugOverlay", false),
        (&crate::cursors::HIDDEN, "hideBrowserCursors", false),
        (&crate::drawn_page::ON, "drawBrowserPages", true),
        (&crate::page_engine::ON, "pageEngine", false),
        (&crate::debug_overlay::SHOW_PEER_LATENCY, "showPeerLatency", true),
        (&crate::add_server::OFFICIAL_HIDDEN, "officialServerHidden", false),
        (&MIC_SILENT_DISMISSED, "micSilentWarningDismissed", false),
        (&crate::appearance::GOOGLE_FONTS, "googleFontsEnabled", false),
        (&EXCLUSIVE_AUDIO, "exclusiveAudio", false),
        (&EXCLUSIVE_MIC, "exclusiveMic", false),
        (&SHOW_DM_THEMES, "showConversationThemes", true),
        (&crate::smiley_prefs::ON, "smileyConversion", true),
    ]
}

pub fn load() {
    let store = crate::user_store_file::read();
    for (flag, key, default) in switches() {
        flag.store(store.get(key, default.into()).as_bool().unwrap_or(default), Ordering::Relaxed);
    }
    crate::emoji_pack::load(store.get("emojiStyle", "gryt".into()).as_str());
    crate::smiley_prefs::load(&store);
    *USER_VOLUMES.lock().expect("user volumes") = gryt_core::user_store::user_volumes(&store);
    crate::tile_picker::load(&store);
    let theme = crate::local_store::theme();
    crate::message_style::load(&theme);
    crate::display::load(&theme);
    crate::appearance::refresh();
}

pub fn snapshot() -> std::collections::BTreeMap<&'static str, bool> {
    switches().into_iter().map(|(flag, key, _)| (key, flag.load(Ordering::Relaxed))).collect()
}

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

pub fn set(flag: &'static AtomicBool, on: bool) {
    flag.store(on, Ordering::Relaxed);
    if let Some((_, key, _)) = switches().into_iter().find(|(f, ..)| std::ptr::eq(*f, flag)) {
        crate::user_store_file::set(key, on.into());
    }
}
