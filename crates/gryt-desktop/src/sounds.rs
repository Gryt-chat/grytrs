//! `useVoiceSounds`, the message sound and the ringtone (`notificationSound.ts`), each at the
//! switch, volume and preset the user store keeps for it.

use gryt_core::sound::{resolve_sound, slider_to_gain, Sound, MESSAGE_SOUNDS, RINGTONES};

const CONNECT: &[u8] = include_bytes!("../assets/sounds/connect.mp3");
const DISCONNECT: &[u8] = include_bytes!("../assets/sounds/disconnect.mp3");

fn preset(id: &str) -> &'static [u8] {
    match id {
        "chime" => include_bytes!("../assets/sounds/message-chime.mp3"),
        "soft" => include_bytes!("../assets/sounds/message-soft.mp3"),
        "bright" => include_bytes!("../assets/sounds/message-bright.mp3"),
        "boing" => include_bytes!("../assets/sounds/message-boing.mp3"),
        "scanner" => include_bytes!("../assets/sounds/message-scanner.mp3"),
        "microwave" => include_bytes!("../assets/sounds/message-microwave.mp3"),
        _ => include_bytes!("../assets/sounds/message-click.mp3"),
    }
}

fn ringtone(id: &str) -> &'static [u8] {
    match id {
        "bright" => include_bytes!("../assets/sounds/ring-bright.mp3"),
        "warm" => include_bytes!("../assets/sounds/ring-warm.mp3"),
        "nineties" => include_bytes!("../assets/sounds/ring-nineties.mp3"),
        "desk-phone" => include_bytes!("../assets/sounds/ring-desk-phone.mp3"),
        "old-phone" => include_bytes!("../assets/sounds/ring-old-phone.mp3"),
        _ => include_bytes!("../assets/sounds/ring-classic.mp3"),
    }
}

/// The switch and the volume, or None when it's off.
fn gain(enabled: &str, volume: &str, default_volume: f64) -> Option<f32> {
    let store = crate::user_store_file::read();
    if !store.get(enabled, serde_json::json!(true)).as_bool().unwrap_or(true) {
        return None;
    }
    let slider = store.get(volume, serde_json::json!(default_volume)).as_f64().unwrap_or(default_volume);
    Some(slider_to_gain(slider, 100.0) as f32)
}

/// `resolveSound` over a list. shortcut: an uploaded file plays the list's first; read the file once Sound settings can set one.
fn chosen(key: &str, presets: &[(&'static str, &'static str)]) -> &'static str {
    let store = crate::user_store_file::read();
    let stored = store.get(key, serde_json::Value::Null);
    match resolve_sound(stored.as_str(), presets) {
        Sound::Preset(id) => id,
        Sound::File(_) => presets[0].0,
    }
}

#[derive(Clone, Copy)]
pub enum Voice {
    Connect,
    Disconnect,
}

pub fn voice(which: Voice) {
    let (enabled, volume, bytes) = match which {
        Voice::Connect => ("connectSoundEnabled", "connectSoundVolume", CONNECT),
        Voice::Disconnect => ("disconnectSoundEnabled", "disconnectSoundVolume", DISCONNECT),
    };
    if let Some(gain) = gain(enabled, volume, 30.0) {
        play(bytes, gain);
    }
}

static MESSAGE_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From a session's thread: a message that notifies. It sounds on the next main-thread tick.
pub fn message_arrived() {
    MESSAGE_WAITING.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::wake();
}

/// On the main thread, every tick, the window hidden or not: the waiting message sound, and the
/// ringtone on repeat for as long as somebody is calling.
static TEST_RING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `sound ring` on the debug socket: rings as if somebody were calling, until asked again.
pub fn test_ring() {
    TEST_RING.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
    crate::wake();
}

pub fn tick(ringing: bool) {
    let ringing = ringing || TEST_RING.load(std::sync::atomic::Ordering::Relaxed);
    if MESSAGE_WAITING.swap(false, std::sync::atomic::Ordering::Relaxed) {
        if let Some(gain) = gain("messageSoundEnabled", "messageSoundVolume", 60.0) {
            play(preset(chosen("customMessageSoundFile", &MESSAGE_SOUNDS)), gain);
        }
    }
    RING.with(|r| {
        let mut r = r.borrow_mut();
        match (ringing, r.is_some()) {
            (true, false) => {
                *r = gain("ringtoneEnabled", "ringtoneVolume", 40.0).and_then(|g| start_loop(ringtone(chosen("customRingtoneFile", &RINGTONES)), g));
            }
            (false, true) => *r = None,
            _ => {}
        }
    });
}

thread_local! {
    static RING: std::cell::RefCell<Option<Loop>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2::AllocAnyThread;
    use objc2_app_kit::NSSound;

    thread_local! {
        static PLAYING: std::cell::RefCell<Vec<Retained<NSSound>>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn sound(bytes: &[u8], gain: f32) -> Option<Retained<NSSound>> {
        let data = objc2_foundation::NSData::with_bytes(bytes);
        let sound = NSSound::initWithData(NSSound::alloc(), &data)?;
        sound.setVolume(gain);
        Some(sound)
    }

    /// AppKit decodes the mp3 itself. A sound stops when it's dropped, so each is held until it ends.
    pub fn play(bytes: &'static [u8], gain: f32) {
        let Some(sound) = sound(bytes, gain) else { return };
        sound.play();
        PLAYING.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|s| s.isPlaying());
            p.push(sound);
        });
    }

    pub struct Loop(Retained<NSSound>);

    impl Drop for Loop {
        fn drop(&mut self) {
            self.0.stop();
        }
    }

    pub fn start_loop(bytes: &'static [u8], gain: f32) -> Option<Loop> {
        let sound = sound(bytes, gain)?;
        sound.setLoops(true);
        sound.play();
        Some(Loop(sound))
    }
}

#[cfg(windows)]
#[path = "sounds_windows.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn play(_bytes: &'static [u8], _gain: f32) {}
    pub struct Loop;
    pub fn start_loop(_bytes: &'static [u8], _gain: f32) -> Option<Loop> {
        None
    }
}

use platform::{play, start_loop, Loop};
