use crate::lang::{Msg, msg, tr};
use crate::trf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceState {
    pub in_voice: bool,
    pub muted: bool,
    pub deafened: bool,
    pub server_name: Option<String>,
}

pub fn tooltip(v: &VoiceState) -> String {
    if !v.in_voice {
        return "Gryt".into();
    }
    let at = v.server_name.as_deref().filter(|n| !n.is_empty()).map_or(String::new(), |n| format!(" \u{2014} {n}"));
    if v.deafened {
        format!("{}{at}", tr("Gryt \u{2014} deafened"))
    } else if v.muted {
        format!("{}{at}", tr("Gryt \u{2014} muted"))
    } else {
        format!("{}{at}", tr("Gryt \u{2014} in voice"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ToggleWindow,
    ToggleMute,
    ToggleDeafen,
    Restart,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Action { label: String, command: Command, checked: Option<bool> },
    Label(String),
    Separator,
}

fn action(label: impl Into<String>, command: Command) -> Item {
    Item::Action { label: label.into(), command, checked: None }
}

pub const DEAFENED_MUTE: Msg = msg("You're deafened. Undeafen to unmute.");

pub fn menu(v: &VoiceState, window_visible: bool) -> Vec<Item> {
    let mut items = vec![action(if window_visible { tr("Hide Gryt") } else { tr("Show Gryt") }, Command::ToggleWindow)];
    if v.in_voice {
        items.push(Item::Separator);
        items.push(Item::Label(v.server_name.as_deref().filter(|n| !n.is_empty()).map_or(tr("Voice").into(), |n| trf!("Voice \u{2014} {server}", server = n))));
        items.push(Item::Action { label: tr("Mute").into(), command: Command::ToggleMute, checked: Some(v.muted) });
        items.push(Item::Action { label: tr("Deafen").into(), command: Command::ToggleDeafen, checked: Some(v.deafened) });
        items.push(Item::Separator);
    } else {
        items.push(Item::Separator);
    }
    items.push(action(tr("Restart Gryt"), Command::Restart));
    items.push(action(tr("Quit"), Command::Quit));
    items
}

pub fn close_to_tray(config: Option<&serde_json::Value>) -> bool {
    config.and_then(|c| c.get("closeToTray")).and_then(serde_json::Value::as_bool).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(muted: bool, deafened: bool) -> VoiceState {
        VoiceState { in_voice: true, muted, deafened, server_name: Some("Bokhylla".into()) }
    }

    #[test]
    fn the_tooltip_follows_the_call() {
        assert_eq!(tooltip(&VoiceState::default()), "Gryt");
        assert_eq!(tooltip(&voice(false, false)), "Gryt \u{2014} in voice \u{2014} Bokhylla");
        assert_eq!(tooltip(&voice(true, true)), "Gryt \u{2014} deafened \u{2014} Bokhylla");
        let nameless = VoiceState { server_name: None, ..voice(true, false) };
        assert_eq!(tooltip(&nameless), "Gryt \u{2014} muted");
    }

    #[test]
    fn the_menu_has_voice_only_in_a_call() {
        assert_eq!(menu(&VoiceState::default(), true), vec![action("Hide Gryt", Command::ToggleWindow), Item::Separator, action("Restart Gryt", Command::Restart), action("Quit", Command::Quit)]);
        let deaf = menu(&voice(true, true), false);
        assert_eq!(deaf[0], action("Show Gryt", Command::ToggleWindow));
        assert_eq!(deaf[2], Item::Label("Voice \u{2014} Bokhylla".into()));
        assert_eq!(deaf[3], Item::Action { label: "Mute".into(), command: Command::ToggleMute, checked: Some(true) });
        assert_eq!(deaf[4], Item::Action { label: "Deafen".into(), command: Command::ToggleDeafen, checked: Some(true) });
        assert_eq!(deaf.last(), Some(&action("Quit", Command::Quit)));
    }

    #[test]
    fn closing_hides_unless_turned_off() {
        assert!(close_to_tray(None));
        assert!(close_to_tray(Some(&serde_json::json!({ "other": 1 }))));
        assert!(!close_to_tray(Some(&serde_json::json!({ "closeToTray": false }))));
    }
}
