use crate::lang::{Msg, msg};
use serde_json::Value;

pub const INPUT_MODE_KEY: &str = "inputMode";
pub const KEY_STORE: &str = "pushToTalkKey";

pub const ROW_TITLE: Msg = msg("Push to Talk Key");
pub const ROW_TEXT: Msg = msg("Hold this key or mouse button to transmit your microphone.");

pub const MUTE_KEY_STORE: &str = "pushToMuteKey";

pub const MUTE_ROW_TITLE: Msg = msg("Push to mute");
pub const MUTE_ROW_TEXT: Msg = msg("Hold this key or mouse button to mute your microphone. Let go and it's back on.");

pub const MODAL_TITLE: Msg = msg("Bind push to talk");
pub const MODAL_TEXT: Msg = msg("Push to talk is on, but nothing is bound to it yet. Press a key, or the middle or a side mouse button.");
pub const MODAL_WAITING: Msg = msg("Press a key or button...");
pub const MODAL_CHANGE: Msg = msg("Press something else to change it, or confirm below.");
pub const CANCEL: Msg = msg("Cancel");
pub const CONFIRM: Msg = msg("Confirm");

pub fn sending(muted: bool, push_to_talk: bool, held: bool) -> bool {
    !muted && (!push_to_talk || held)
}

pub fn binding(push_to_talk: bool, key: &str) -> String {
    if push_to_talk { key.to_string() } else { String::new() }
}

pub fn needs_key(push_to_talk: bool, key: &str) -> bool {
    push_to_talk && key.is_empty()
}

pub fn input_mode(push_to_talk: bool) -> &'static str {
    if push_to_talk { "push_to_talk" } else { "voice_activity" }
}

pub fn is_push_to_talk(stored: Option<&Value>) -> bool {
    stored.and_then(Value::as_str) == Some("push_to_talk")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_gate_opens_only_while_held_and_never_when_muted() {
        assert!(sending(false, false, false), "voice activity sends");
        assert!(!sending(false, true, false), "push to talk starts closed");
        assert!(sending(false, true, true));
        assert!(!sending(true, true, true), "muted wins over a held key");
        assert!(!sending(true, false, false));
    }

    #[test]
    fn the_key_counts_only_in_push_to_talk() {
        assert_eq!(binding(true, "KeyV"), "KeyV");
        assert_eq!(binding(false, "KeyV"), "");
        assert!(needs_key(true, ""));
        assert!(!needs_key(true, "Mouse4"));
        assert!(!needs_key(false, ""));
    }

    #[test]
    fn the_mode_round_trips_through_the_store() {
        assert!(is_push_to_talk(Some(&json!(input_mode(true)))));
        assert!(!is_push_to_talk(Some(&json!(input_mode(false)))));
        assert!(!is_push_to_talk(None));
        assert!(!is_push_to_talk(Some(&json!(3))));
    }
}
