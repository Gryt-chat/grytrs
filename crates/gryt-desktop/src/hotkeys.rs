use gpui::{App, KeyBinding};
use gryt_core::hotkeys as hk;
use std::sync::Mutex;

static BINDINGS: Mutex<[String; 5]> = Mutex::new([const { String::new() }; 5]);
pub const PTT: usize = 3;
pub const PTM: usize = 4;
static PTT_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LISTENING: Mutex<Option<usize>> = Mutex::new(None);

fn intern(keys: String) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().expect("hotkeys");
    if let Some(found) = seen.iter().find(|s| **s == keys) {
        return found;
    }
    let leaked: &'static str = Box::leak(keys.into_boxed_str());
    seen.push(leaked);
    leaked
}

const STORE_KEYS: [&str; 5] = ["muteHotkey", "deafenHotkey", "disconnectHotkey", gryt_core::push_to_talk::KEY_STORE, gryt_core::push_to_talk::MUTE_KEY_STORE];

pub fn load() {
    let store = crate::user_store_file::read();
    let mut held = BINDINGS.lock().expect("hotkeys");
    for (slot, key) in held.iter_mut().zip(STORE_KEYS) {
        *slot = store.get(key, serde_json::json!("")).as_str().unwrap_or_default().to_string();
    }
    drop(held);
    register();
}

fn register() {
    let mut combos = BINDINGS.lock().expect("hotkeys").to_vec();
    let ptt = PTT_MODE.load(std::sync::atomic::Ordering::Relaxed);
    combos[PTT] = gryt_core::push_to_talk::binding(ptt, &combos[PTT]);
    combos[PTM] = gryt_core::push_to_talk::binding(!ptt, &combos[PTM]);
    crate::global_hotkeys::set_bindings(&combos);
}

pub fn set_ptt_mode(on: bool) -> bool {
    if PTT_MODE.swap(on, std::sync::atomic::Ordering::Relaxed) == on {
        return false;
    }
    register();
    true
}

pub fn binding(i: usize) -> String {
    BINDINGS.lock().expect("hotkeys")[i].clone()
}

static TYPING_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

pub fn note_typing() {
    TYPING_FRAME.store(crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed), std::sync::atomic::Ordering::Relaxed);
}

pub fn blocked_by_typing(i: usize) -> bool {
    let mouse = gryt_core::hotkey_match::parse_combo(&binding(i)).is_some_and(|p| p.mouse_button.is_some());
    !mouse && TYPING_FRAME.load(std::sync::atomic::Ordering::Relaxed) == crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn listening() -> Option<usize> {
    *LISTENING.lock().expect("hotkeys")
}

pub fn listen(i: Option<usize>) {
    *LISTENING.lock().expect("hotkeys") = i;
}

pub fn apply(cx: &mut App) {
    cx.clear_key_bindings();
    crate::composer::bind_keys(cx);
    crate::bind_keys(cx);
    if crate::global_hotkeys::running() {
        return;
    }
    let set = BINDINGS.lock().expect("hotkeys").clone();
    cx.bind_keys(window_bindings(&set));
}

// Off in the composer, as the global hook is, so the key types there instead.
const NOT_TYPING: Option<&str> = Some("!GrytComposer");

fn window_bindings(set: &[String]) -> Vec<KeyBinding> {
    let keys = set.iter().take(PTT).map(|combo| hk::gpui_keystroke(combo).map(intern));
    keys.enumerate()
        .filter_map(|(i, keys)| {
            Some(match i {
                0 => KeyBinding::new(keys?, crate::ToggleMute, NOT_TYPING),
                1 => KeyBinding::new(keys?, crate::ToggleDeafen, NOT_TYPING),
                _ => KeyBinding::new(keys?, crate::Disconnect, NOT_TYPING),
            })
        })
        .collect()
}

pub fn set(i: usize, combo: String, cx: &mut App) {
    crate::user_store_file::set(STORE_KEYS[i], serde_json::json!(combo));
    BINDINGS.lock().expect("hotkeys")[i] = combo;
    register();
    apply(cx);
}

pub fn intercept(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        if crate::ptt_modal::open() && listening().is_none() {
            let k = &event.keystroke;
            if !k.key.eq_ignore_ascii_case("escape") {
                let code = hk::code_for_key(&k.key);
                let combo = hk::build_key_combo(code.as_deref(), k.modifiers.control, k.modifiers.shift, k.modifiers.alt, k.modifiers.platform);
                if !combo.is_empty() {
                    crate::ptt_modal::capture(combo);
                }
            }
            cx.stop_propagation();
            window.refresh();
            return;
        }
        let Some(i) = listening() else { return };
        let k = &event.keystroke;
        if k.key.eq_ignore_ascii_case("escape") {
            listen(None);
        } else {
            let code = hk::code_for_key(&k.key);
            let combo = hk::build_key_combo(code.as_deref(), k.modifiers.control, k.modifiers.shift, k.modifiers.alt, k.modifiers.platform);
            if combo.is_empty() {
                return;
            }
            listen(None);
            set(i, combo, cx);
        }
        cx.stop_propagation();
        window.refresh();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use gpui::{KeyContext, Keymap, Keystroke};

    #[test]
    fn window_hotkeys_stay_out_of_the_composer() {
        let set = ["KeyM", "KeyD", "F9"].map(String::from);
        let keymap = Keymap::new(super::window_bindings(&set));
        let stack = |names: &[&str]| names.iter().map(|n| KeyContext::parse(n).unwrap()).collect::<Vec<_>>();
        let found = |key: &'static str, names: &[&str]| keymap.bindings_for_input(&[Keystroke::parse(key).unwrap()], &stack(names)).0.len();
        assert_eq!(found("m", &["Gryt"]), 1);
        assert_eq!(found("f9", &["Gryt"]), 1);
        assert_eq!(found("m", &["Gryt", "GrytComposer"]), 0);
        assert_eq!(found("f9", &["Gryt", "GrytComposer"]), 0);
    }
}
