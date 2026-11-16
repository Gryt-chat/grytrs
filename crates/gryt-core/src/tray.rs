//! The tray icon from Gryt's `electron/main.ts`: which picture it shows, what its tooltip says
//! and what its right-click menu holds, for the voice state the window reports.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceState {
    pub in_voice: bool,
    pub muted: bool,
    pub deafened: bool,
    pub server_name: Option<String>,
}

/// `currentTrayIconPath` on Windows and Linux: the build's `tray-*.png`.
pub fn icon(v: &VoiceState) -> &'static str {
    if !v.in_voice {
        "tray-idle"
    } else if v.deafened {
        "tray-deafened"
    } else if v.muted {
        "tray-muted"
    } else {
        "tray-live"
    }
}

/// `trayTooltip`.
pub fn tooltip(v: &VoiceState) -> String {
    if !v.in_voice {
        return "Gryt".into();
    }
    let at = v.server_name.as_deref().filter(|n| !n.is_empty()).map_or(String::new(), |n| format!(" \u{2014} {n}"));
    if v.deafened {
        format!("Gryt \u{2014} deafened{at}")
    } else if v.muted {
        format!("Gryt \u{2014} muted{at}")
    } else {
        format!("Gryt \u{2014} in voice{at}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    ToggleWindow,
    ToggleMute,
    ToggleDeafen,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Action { label: String, command: Command, checked: Option<bool>, enabled: bool },
    Label(String),
    Separator,
}

fn action(label: impl Into<String>, command: Command) -> Item {
    Item::Action { label: label.into(), command, checked: None, enabled: true }
}

/// `buildTrayContextMenu`, less the update entries, which wait for an installer.
pub fn menu(v: &VoiceState, window_visible: bool) -> Vec<Item> {
    let mut items = vec![action(if window_visible { "Hide Gryt" } else { "Show Gryt" }, Command::ToggleWindow)];
    if v.in_voice {
        items.push(Item::Separator);
        items.push(Item::Label(v.server_name.as_deref().filter(|n| !n.is_empty()).map_or("Voice".into(), |n| format!("Voice \u{2014} {n}"))));
        items.push(Item::Action { label: "Mute".into(), command: Command::ToggleMute, checked: Some(v.muted), enabled: !v.deafened });
        items.push(Item::Action { label: "Deafen".into(), command: Command::ToggleDeafen, checked: Some(v.deafened), enabled: true });
        items.push(Item::Separator);
    } else {
        items.push(Item::Separator);
    }
    items.push(action("Quit", Command::Quit));
    items
}

/// `closeToTray`, stored in `gryt-config.json` and on unless somebody turned it off.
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
    fn the_icon_and_tooltip_follow_the_call() {
        let idle = VoiceState::default();
        assert_eq!((icon(&idle), tooltip(&idle).as_str()), ("tray-idle", "Gryt"));
        assert_eq!((icon(&voice(false, false)), tooltip(&voice(false, false))), ("tray-live", "Gryt \u{2014} in voice \u{2014} Bokhylla".into()));
        assert_eq!(icon(&voice(true, false)), "tray-muted");
        assert_eq!(tooltip(&voice(true, true)), "Gryt \u{2014} deafened \u{2014} Bokhylla");
        let nameless = VoiceState { server_name: None, ..voice(true, false) };
        assert_eq!(tooltip(&nameless), "Gryt \u{2014} muted");
    }

    #[test]
    fn the_menu_has_voice_only_in_a_call() {
        assert_eq!(menu(&VoiceState::default(), true), vec![action("Hide Gryt", Command::ToggleWindow), Item::Separator, action("Quit", Command::Quit)]);
        let deaf = menu(&voice(true, true), false);
        assert_eq!(deaf[0], action("Show Gryt", Command::ToggleWindow));
        assert_eq!(deaf[2], Item::Label("Voice \u{2014} Bokhylla".into()));
        assert_eq!(deaf[3], Item::Action { label: "Mute".into(), command: Command::ToggleMute, checked: Some(true), enabled: false });
        assert_eq!(deaf[4], Item::Action { label: "Deafen".into(), command: Command::ToggleDeafen, checked: Some(true), enabled: true });
        assert_eq!(deaf.last(), Some(&action("Quit", Command::Quit)));
    }

    #[test]
    fn closing_hides_unless_turned_off() {
        assert!(close_to_tray(None));
        assert!(close_to_tray(Some(&serde_json::json!({ "other": 1 }))));
        assert!(!close_to_tray(Some(&serde_json::json!({ "closeToTray": false }))));
    }
}
