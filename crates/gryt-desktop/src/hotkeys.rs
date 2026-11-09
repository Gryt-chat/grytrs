//! `HotkeySettings` and the bindings behind it. Gryt ships with every hotkey
//! unset, so this does too. A binding is a window key binding here: GPUI has
//! no global shortcut, so they only work while the window has focus.

use gpui::{App, KeyBinding};
use gryt_core::hotkeys as hk;
use std::sync::Mutex;

/// Mute, deafen and disconnect, as combos. Kept for the whole app rather than
/// per server, the way Gryt's settings are.
static BINDINGS: Mutex<[String; 3]> = Mutex::new([String::new(), String::new(), String::new()]);
/// Which action is waiting for a key, by its index in `hk::ACTIONS`.
static LISTENING: Mutex<Option<usize>> = Mutex::new(None);

/// `KeyBinding::new` takes a `&'static str`. Each distinct keystroke is
/// leaked once and reused, so rebinding doesn't leak again.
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

pub fn binding(i: usize) -> String {
    BINDINGS.lock().expect("hotkeys")[i].clone()
}

pub fn listening() -> Option<usize> {
    *LISTENING.lock().expect("hotkeys")
}

pub fn listen(i: Option<usize>) {
    *LISTENING.lock().expect("hotkeys") = i;
}

/// Puts the window's bindings back: the fixed ones, the composer's, and
/// whatever hotkeys are set.
pub fn apply(cx: &mut App) {
    cx.clear_key_bindings();
    crate::composer::bind_keys(cx);
    crate::bind_keys(cx);
    let set = BINDINGS.lock().expect("hotkeys").clone();
    let mut extra = Vec::new();
    for (i, combo) in set.iter().enumerate() {
        let Some(keys) = hk::gpui_keystroke(combo).map(intern) else { continue };
        extra.push(match i {
            0 => KeyBinding::new(keys, crate::ToggleMute, None),
            1 => KeyBinding::new(keys, crate::ToggleDeafen, None),
            _ => KeyBinding::new(keys, crate::Disconnect, None),
        });
    }
    cx.bind_keys(extra);
}

pub fn set(i: usize, combo: String, cx: &mut App) {
    BINDINGS.lock().expect("hotkeys")[i] = combo;
    apply(cx);
}

/// `HotkeyCapture`'s keydown listener, for every window: while an action is
/// listening, the next key becomes its combo and goes no further. Escape
/// cancels.
pub fn intercept(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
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
