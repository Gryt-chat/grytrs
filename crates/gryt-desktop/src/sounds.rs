//! `useVoiceSounds`: the connect and disconnect sounds, at the volume the user store keeps for each.

const CONNECT: &[u8] = include_bytes!("../assets/sounds/connect.mp3");
const DISCONNECT: &[u8] = include_bytes!("../assets/sounds/disconnect.mp3");

#[derive(Clone, Copy)]
pub enum Voice {
    Connect,
    Disconnect,
}

// shortcut: plays Gryt's bundled sound and ignores `customConnectSoundFile`; read the custom file once Sound settings can set one.
pub fn voice(which: Voice) {
    let (enabled, volume, bytes) = match which {
        Voice::Connect => ("connectSoundEnabled", "connectSoundVolume", CONNECT),
        Voice::Disconnect => ("disconnectSoundEnabled", "disconnectSoundVolume", DISCONNECT),
    };
    let store = crate::user_store_file::read();
    if !store.get(enabled, serde_json::json!(true)).as_bool().unwrap_or(true) {
        return;
    }
    let slider = store.get(volume, serde_json::json!(30)).as_f64().unwrap_or(30.0);
    play(bytes, gryt_core::sound::slider_to_gain(slider, 100.0) as f32);
}

/// AppKit decodes the mp3 itself. A sound stops when it's dropped, so each is held until it ends.
#[cfg(target_os = "macos")]
fn play(bytes: &'static [u8], gain: f32) {
    use objc2::rc::Retained;
    use objc2::AllocAnyThread;
    use objc2_app_kit::NSSound;
    thread_local! {
        static PLAYING: std::cell::RefCell<Vec<Retained<NSSound>>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let data = objc2_foundation::NSData::with_bytes(bytes);
    let Some(sound) = NSSound::initWithData(NSSound::alloc(), &data) else { return };
    sound.setVolume(gain);
    sound.play();
    PLAYING.with(|p| {
        let mut p = p.borrow_mut();
        p.retain(|s| s.isPlaying());
        p.push(sound);
    });
}

// shortcut: silent here until Windows' player lands.
#[cfg(not(target_os = "macos"))]
fn play(_bytes: &'static [u8], _gain: f32) {}
