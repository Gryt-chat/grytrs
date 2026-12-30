use gryt_core::sound::{resolve_sound, slider_to_gain, Sound, MESSAGE_SOUNDS, RINGTONES, VOICE_INSTRUMENTS};

const CONNECT: &[u8] = include_bytes!("../assets/sounds/connect.mp3");
const DISCONNECT: &[u8] = include_bytes!("../assets/sounds/disconnect.mp3");
const PEER_JOIN: &[u8] = include_bytes!("../assets/sounds/peer-join.mp3");
const PEER_LEAVE: &[u8] = include_bytes!("../assets/sounds/peer-leave.mp3");
const VOICE_FAILED: &[u8] = include_bytes!("../assets/sounds/voice-failed.mp3");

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

macro_rules! voice_files {
    ($id:literal) => {
        [
            include_bytes!(concat!("../assets/sounds/voice/", $id, "/connect.mp3")),
            include_bytes!(concat!("../assets/sounds/voice/", $id, "/disconnect.mp3")),
            include_bytes!(concat!("../assets/sounds/voice/", $id, "/peer-join.mp3")),
            include_bytes!(concat!("../assets/sounds/voice/", $id, "/peer-leave.mp3")),
            include_bytes!(concat!("../assets/sounds/voice/", $id, "/voice-failed.mp3")),
        ]
    };
}

// Connect, disconnect, peer join, peer leave and failed, in that order. Marimba is the default.
fn instrument(id: &str) -> [&'static [u8]; 5] {
    match id {
        "grand-piano" => voice_files!("grand-piano"),
        "bright-piano" => voice_files!("bright-piano"),
        "upright-piano" => voice_files!("upright-piano"),
        "celesta" => voice_files!("celesta"),
        "music-box" => voice_files!("music-box"),
        "vibraphone" => voice_files!("vibraphone"),
        "xylophone" => voice_files!("xylophone"),
        "kalimba" => voice_files!("kalimba"),
        "woodblock" => voice_files!("woodblock"),
        "harp" => voice_files!("harp"),
        "electric-guitar" => voice_files!("electric-guitar"),
        "fiddle" => voice_files!("fiddle"),
        "accordion" => voice_files!("accordion"),
        "harmonica" => voice_files!("harmonica"),
        "flute" => voice_files!("flute"),
        "pan-flute" => voice_files!("pan-flute"),
        "recorder" => voice_files!("recorder"),
        "ocarina" => voice_files!("ocarina"),
        "bottle" => voice_files!("bottle"),
        "clarinet" => voice_files!("clarinet"),
        "soprano-sax" => voice_files!("soprano-sax"),
        "tuba" => voice_files!("tuba"),
        "space-voice" => voice_files!("space-voice"),
        _ => [CONNECT, DISCONNECT, PEER_JOIN, PEER_LEAVE, VOICE_FAILED],
    }
}

pub struct Spec {
    pub enabled: &'static str,
    pub volume: &'static str,
    pub file: &'static str,
    pub stored_default: f64,
    pub reset_to: u32,
    pub presets: Option<&'static [(&'static str, gryt_core::lang::Msg)]>,
    builtin: fn(&str) -> &'static [u8],
}

pub static CONNECT_SOUND: Spec = Spec { enabled: "connectSoundEnabled", volume: "connectSoundVolume", file: "customConnectSoundFile", stored_default: 60.0, reset_to: 60, presets: Some(&VOICE_INSTRUMENTS), builtin: |id| instrument(id)[0] };
pub static DISCONNECT_SOUND: Spec = Spec { enabled: "disconnectSoundEnabled", volume: "disconnectSoundVolume", file: "customDisconnectSoundFile", stored_default: 60.0, reset_to: 60, presets: Some(&VOICE_INSTRUMENTS), builtin: |id| instrument(id)[1] };
pub static MESSAGE_SOUND: Spec = Spec { enabled: "messageSoundEnabled", volume: "messageSoundVolume", file: "customMessageSoundFile", stored_default: 60.0, reset_to: 60, presets: Some(&MESSAGE_SOUNDS), builtin: preset };
pub static RINGTONE: Spec = Spec { enabled: "ringtoneEnabled", volume: "ringtoneVolume", file: "customRingtoneFile", stored_default: 40.0, reset_to: 40, presets: Some(&RINGTONES), builtin: ringtone };

// An instrument is all five voice sounds, so picking one on either row sets both; an uploaded file stays put.
pub fn instrument_rows(spec: &'static Spec) -> Vec<&'static Spec> {
    let pair = [&CONNECT_SOUND, &DISCONNECT_SOUND];
    if !pair.iter().any(|s| std::ptr::eq(*s, spec)) {
        return vec![spec];
    }
    pair.into_iter().filter(|s| std::ptr::eq(*s, spec) || !matches!(resolve_sound(s.stored().as_deref(), &VOICE_INSTRUMENTS), Sound::File(_))).collect()
}

impl Spec {
    pub fn enabled(&self) -> bool {
        crate::user_store_file::read().get(self.enabled, serde_json::json!(true)).as_bool().unwrap_or(true)
    }

    pub fn volume(&self) -> u32 {
        let v = crate::user_store_file::read().get(self.volume, serde_json::json!(self.stored_default));
        v.as_f64().unwrap_or(self.stored_default).clamp(0.0, 100.0).round() as u32
    }

    pub fn stored(&self) -> Option<String> {
        let store = crate::user_store_file::read();
        let read = |key: &str| store.get(key, serde_json::Value::Null).as_str().map(str::to_string);
        // A voice row with nothing saved plays the instrument picked on the other row.
        let partner = match self.file {
            "customConnectSoundFile" => Some("customDisconnectSoundFile"),
            "customDisconnectSoundFile" => Some("customConnectSoundFile"),
            _ => None,
        };
        read(self.file).or_else(|| partner.and_then(read).filter(|s| s.starts_with("preset:")))
    }

    fn bytes(&self, stored: Option<&str>) -> Option<std::borrow::Cow<'static, [u8]>> {
        let first = self.presets.map_or("", |p| p[0].0);
        let sound = match self.presets {
            Some(p) => resolve_sound(stored, p),
            None => stored.filter(|s| !s.is_empty()).map_or(Sound::Preset(""), |s| Sound::File(s.to_string())),
        };
        match sound {
            Sound::Preset(id) => Some(std::borrow::Cow::Borrowed((self.builtin)(if id.is_empty() { first } else { id }))),
            Sound::File(url) => data_url_bytes(&url).map(std::borrow::Cow::Owned),
        }
    }

    fn gain(&self) -> Option<f32> {
        self.enabled().then(|| slider_to_gain(self.volume() as f64, 100.0) as f32)
    }
}

fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let (_, b64) = url.strip_prefix("data:")?.split_once(";base64,")?;
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}

fn sound_now(spec: &Spec) {
    if let (Some(gain), Some(bytes)) = (spec.gain(), spec.bytes(spec.stored().as_deref())) {
        play(&bytes, gain);
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Voice {
    Connect,
    Disconnect,
    PeerJoin,
    PeerLeave,
    Failed,
}

pub fn voice(which: Voice) {
    // voiceSound: the others follow the instrument picked, and an uploaded file only replaces its own sound.
    let played = |spec: &Spec, ix: usize| match resolve_sound(spec.stored().as_deref(), &VOICE_INSTRUMENTS) {
        Sound::Preset(id) => Some(instrument(id)[ix]),
        Sound::File(_) => Some(instrument("marimba")[ix]),
    };
    let (spec, fixed) = match which {
        Voice::Connect => (&CONNECT_SOUND, None),
        Voice::Disconnect => (&DISCONNECT_SOUND, None),
        Voice::PeerJoin => (&CONNECT_SOUND, played(&CONNECT_SOUND, 2)),
        Voice::PeerLeave => (&DISCONNECT_SOUND, played(&DISCONNECT_SOUND, 3)),
        Voice::Failed => (&DISCONNECT_SOUND, played(&DISCONNECT_SOUND, 4)),
    };
    match (fixed, spec.gain()) {
        (Some(bytes), Some(gain)) => {
            println!("sound    {which:?} at gain {gain:.2}");
            play(bytes, gain);
        }
        (None, _) => sound_now(spec),
        _ => {}
    }
}

pub fn preview(spec: &Spec, stored: Option<&str>, volume: u32) {
    if let Some(bytes) = spec.bytes(stored) {
        play_preview(&bytes, slider_to_gain(volume as f64, 100.0) as f32);
    }
}

const SETTLE_MS: i64 = 300;
static SETTLING: std::sync::Mutex<Option<(&'static Spec, u32, i64)>> = std::sync::Mutex::new(None);

pub fn preview_when_still(spec: &'static Spec, volume: u32) {
    *SETTLING.lock().expect("settling") = Some((spec, volume, crate::now_ms()));
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS as u64 + 10));
        crate::wake();
    });
}

static MESSAGE_WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static NOTIFIED: std::sync::Mutex<std::collections::VecDeque<(String, String)>> = std::sync::Mutex::new(std::collections::VecDeque::new());

// The server sends a new message once per open socket, so a second socket to the same server must not notify twice.
pub fn first_arrival(host: &str, message_id: &str) -> bool {
    let mut seen = NOTIFIED.lock().expect("notified");
    if seen.iter().any(|(h, id)| h == host && id == message_id) {
        return false;
    }
    if seen.len() == 64 {
        seen.pop_front();
    }
    seen.push_back((host.to_string(), message_id.to_string()));
    true
}

pub fn message_arrived() {
    MESSAGE_WAITING.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::wake();
}

static TEST_RING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn test_ring() {
    TEST_RING.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
    crate::wake();
}

pub fn tick(ringing: bool) {
    let ringing = ringing || TEST_RING.load(std::sync::atomic::Ordering::Relaxed);
    if MESSAGE_WAITING.swap(false, std::sync::atomic::Ordering::Relaxed) {
        sound_now(&MESSAGE_SOUND);
    }
    let settled = {
        let mut s = SETTLING.lock().expect("settling");
        match *s {
            Some((spec, volume, at)) if crate::now_ms() - at >= SETTLE_MS => {
                *s = None;
                Some((spec, volume))
            }
            _ => None,
        }
    };
    if let Some((spec, volume)) = settled {
        preview(spec, spec.stored().as_deref(), volume);
    }
    RING.with(|r| {
        let mut r = r.borrow_mut();
        match (ringing, r.is_some()) {
            (true, false) => {
                *r = RINGTONE.gain().zip(RINGTONE.bytes(RINGTONE.stored().as_deref())).and_then(|(g, b)| start_loop(&b, g));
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
        let speaker = crate::user_store_file::devices().1;
        if let Some(uid) = Some(speaker).filter(|s| !s.is_empty()).and_then(|s| crate::audio_devices::output_uid(&s)) {
            sound.setPlaybackDeviceIdentifier(Some(&objc2_foundation::NSString::from_str(&uid)));
        }
        Some(sound)
    }

    thread_local! {
        static PREVIEW: std::cell::RefCell<Option<Retained<NSSound>>> = const { std::cell::RefCell::new(None) };
    }

    pub fn play_preview(bytes: &[u8], gain: f32) {
        let Some(sound) = sound(bytes, gain) else { return };
        PREVIEW.with(|p| {
            if let Some(old) = p.borrow_mut().take() {
                old.stop();
            }
            sound.play();
            *p.borrow_mut() = Some(sound);
        });
    }

    pub fn play(bytes: &[u8], gain: f32) {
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

    pub fn start_loop(bytes: &[u8], gain: f32) -> Option<Loop> {
        let sound = sound(bytes, gain)?;
        sound.setLoops(true);
        sound.play();
        Some(Loop(sound))
    }
}

#[cfg(windows)]
#[path = "sounds_windows.rs"]
mod platform;

#[cfg(target_os = "linux")]
#[path = "sounds_linux.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
    pub fn play(_bytes: &[u8], _gain: f32) {}
    pub fn play_preview(_bytes: &[u8], _gain: f32) {}
    pub struct Loop;
    pub fn start_loop(_bytes: &[u8], _gain: f32) -> Option<Loop> {
        None
    }
}

use platform::{play, play_preview, start_loop, Loop};

#[cfg(test)]
mod tests {
    use super::data_url_bytes;

    #[test]
    fn an_uploaded_sound_comes_back_out_of_its_data_url() {
        assert_eq!(data_url_bytes("data:audio/mpeg;base64,SUQz").as_deref(), Some(&b"ID3"[..]));
        assert_eq!(data_url_bytes("preset:chime"), None);
        assert_eq!(data_url_bytes("data:audio/mpeg,plain"), None);
    }
}

#[cfg(test)]
mod first_arrival_tests {
    #[test]
    fn a_message_notifies_once_per_server() {
        assert!(super::first_arrival("a.test", "m-once-1"));
        assert!(!super::first_arrival("a.test", "m-once-1"));
        assert!(super::first_arrival("b.test", "m-once-1"));
    }
}
