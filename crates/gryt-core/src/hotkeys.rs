pub fn code_for_key(key: &str) -> Option<String> {
    let k = key.to_ascii_lowercase();
    if matches!(k.as_str(), "control" | "shift" | "alt" | "platform" | "function" | "capslock") {
        return None;
    }
    let mut chars = k.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        if c.is_ascii_lowercase() {
            return Some(format!("Key{}", c.to_ascii_uppercase()));
        }
        if c.is_ascii_digit() {
            return Some(format!("Digit{c}"));
        }
        let punct = match c {
            '-' => "Minus",
            '=' => "Equal",
            '[' => "BracketLeft",
            ']' => "BracketRight",
            '\\' => "Backslash",
            ';' => "Semicolon",
            '\'' => "Quote",
            ',' => "Comma",
            '.' => "Period",
            '/' => "Slash",
            '`' => "Backquote",
            _ => return Some(c.to_string()),
        };
        return Some(punct.into());
    }
    if let Some(n) = k.strip_prefix('f').filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        return Some(format!("F{n}"));
    }
    Some(
        match k.as_str() {
            "space" => "Space",
            "escape" => "Escape",
            "enter" => "Enter",
            "tab" => "Tab",
            "backspace" => "Backspace",
            "delete" => "Delete",
            "insert" => "Insert",
            "home" => "Home",
            "end" => "End",
            "pageup" => "PageUp",
            "pagedown" => "PageDown",
            "up" => "ArrowUp",
            "down" => "ArrowDown",
            "left" => "ArrowLeft",
            "right" => "ArrowRight",
            other => return Some(other.to_string()),
        }
        .into(),
    )
}

pub fn build_key_combo(code: Option<&str>, ctrl: bool, shift: bool, alt: bool, meta: bool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if ctrl {
        parts.push("Ctrl");
    }
    if shift {
        parts.push("Shift");
    }
    if alt {
        parts.push("Alt");
    }
    if meta {
        parts.push("Meta");
    }
    if let Some(code) = code {
        parts.push(code);
    }
    parts.join("+")
}

fn is_mouse_token(part: &str) -> bool {
    part.len() == 6 && part.starts_with("Mouse") && matches!(part.as_bytes()[5], b'1'..=b'5')
}

pub fn format_combo(combo: &str) -> String {
    if combo.is_empty() {
        return "Not set".into();
    }
    combo
        .split('+')
        .map(|part| match part {
            "Escape" => "Esc".to_string(),
            p if p.starts_with("Key") => p[3..].to_string(),
            p if p.starts_with("Digit") => p[5..].to_string(),
            p if is_mouse_token(p) => format!("Mouse {}", &p[5..]),
            p => p.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

pub fn gpui_keystroke(combo: &str) -> Option<String> {
    let parts: Vec<&str> = combo.split('+').filter(|p| !p.is_empty()).collect();
    let (base, mods) = parts.split_last()?;
    let mut out: Vec<String> = mods
        .iter()
        .map(|m| match *m {
            "Ctrl" => "ctrl".to_string(),
            "Shift" => "shift".to_string(),
            "Alt" => "alt".to_string(),
            "Meta" => "cmd".to_string(),
            other => other.to_lowercase(),
        })
        .collect();
    let key = match *base {
        "Ctrl" | "Shift" | "Alt" | "Meta" => return None,
        b if is_mouse_token(b) => return None,
        b if b.starts_with("Key") => b[3..].to_lowercase(),
        b if b.starts_with("Digit") => b[5..].to_string(),
        "Space" => "space".into(),
        "ArrowUp" => "up".into(),
        "ArrowDown" => "down".into(),
        "ArrowLeft" => "left".into(),
        "ArrowRight" => "right".into(),
        "Minus" => "-".into(),
        "Equal" => "=".into(),
        "BracketLeft" => "[".into(),
        "BracketRight" => "]".into(),
        "Backslash" => "\\".into(),
        "Semicolon" => ";".into(),
        "Quote" => "'".into(),
        "Comma" => ",".into(),
        "Period" => ".".into(),
        "Slash" => "/".into(),
        "Backquote" => "`".into(),
        b => b.to_lowercase(),
    };
    out.push(key);
    Some(out.join("-"))
}

// The XDG shortcuts format the GlobalShortcuts portal takes: modifiers, then an xkb keysym name.
pub fn xdg_trigger(combo: &str) -> Option<String> {
    let parts: Vec<&str> = combo.split('+').filter(|p| !p.is_empty()).collect();
    let (base, mods) = parts.split_last()?;
    let mut out: Vec<String> = mods
        .iter()
        .map(|m| match *m {
            "Ctrl" => "CTRL".to_string(),
            "Meta" => "LOGO".to_string(),
            other => other.to_uppercase(),
        })
        .collect();
    let key = match *base {
        "Ctrl" | "Shift" | "Alt" | "Meta" => return None,
        b if is_mouse_token(b) => return None,
        b if b.starts_with("Key") => b[3..].to_lowercase(),
        b if b.starts_with("Digit") => b[5..].to_string(),
        b if b.starts_with("Numpad") => format!("KP_{}", &b[6..]),
        "Space" => "space".into(),
        "Enter" => "Return".into(),
        "Backspace" => "BackSpace".into(),
        "ArrowUp" => "Up".into(),
        "ArrowDown" => "Down".into(),
        "ArrowLeft" => "Left".into(),
        "ArrowRight" => "Right".into(),
        "PageUp" => "Page_Up".into(),
        "PageDown" => "Page_Down".into(),
        "PrintScreen" => "Print".into(),
        "CapsLock" => "Caps_Lock".into(),
        "ScrollLock" => "Scroll_Lock".into(),
        "NumLock" => "Num_Lock".into(),
        "BracketLeft" => "bracketleft".into(),
        "BracketRight" => "bracketright".into(),
        "Quote" => "apostrophe".into(),
        "Backquote" => "grave".into(),
        "Minus" | "Equal" | "Backslash" | "Semicolon" | "Comma" | "Period" | "Slash" => base.to_lowercase(),
        b => b.to_string(),
    };
    out.push(key);
    Some(out.join("+"))
}

pub const TITLE: &str = "Hotkeys";
pub const SHORTCUTS: &str = "Shortcuts";
pub const SHORTCUTS_TEXT: &str = "Bind a key, or the middle or a side mouse button. In the desktop app they work while Gryt is in the background. Press Escape to cancel binding.";
pub const NO_PORTAL: &str = "Your desktop has no global shortcuts portal. Mute, deafen and disconnect only work while Gryt is in front, and push to talk doesn't work at all. KDE Plasma 6 and Hyprland have it.";
pub const LISTENING: &str = "Press a key or button...";
pub const EDIT: &str = "Edit";
pub const CANCEL: &str = "Cancel";
pub const CLEAR: &str = "Clear";

pub const ACTIONS: [(&str, &str, &str); 3] = [
    ("mute", "Toggle mute", "Toggle your microphone on or off."),
    ("deafen", "Toggle deafen", "Mute all incoming audio and your microphone."),
    ("disconnect", "Disconnect", "Disconnect from the current voice channel."),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_become_xdg_triggers() {
        assert_eq!(xdg_trigger("Ctrl+Shift+KeyM").as_deref(), Some("CTRL+SHIFT+m"));
        assert_eq!(xdg_trigger("Meta+Alt+F12").as_deref(), Some("LOGO+ALT+F12"));
        assert_eq!(xdg_trigger("Numpad5").as_deref(), Some("KP_5"));
        assert_eq!(xdg_trigger("Ctrl+Backquote").as_deref(), Some("CTRL+grave"));
        assert_eq!(xdg_trigger("Mouse4"), None);
        assert_eq!(xdg_trigger("Ctrl+Shift"), None);
        assert_eq!(xdg_trigger(""), None);
    }

    #[test]
    fn keys_become_dom_codes() {
        assert_eq!(code_for_key("m").as_deref(), Some("KeyM"));
        assert_eq!(code_for_key("5").as_deref(), Some("Digit5"));
        assert_eq!(code_for_key("f12").as_deref(), Some("F12"));
        assert_eq!(code_for_key("up").as_deref(), Some("ArrowUp"));
        assert_eq!(code_for_key("-").as_deref(), Some("Minus"));
        assert_eq!(code_for_key("shift"), None);
    }

    #[test]
    fn combos_build_and_read_like_gryts() {
        let c = build_key_combo(Some("KeyM"), true, true, false, false);
        assert_eq!(c, "Ctrl+Shift+KeyM");
        assert_eq!(format_combo(&c), "Ctrl + Shift + M");
        assert_eq!(format_combo(""), "Not set");
        assert_eq!(format_combo("Alt+Mouse4"), "Alt + Mouse 4");
        assert_eq!(format_combo("Escape"), "Esc");
        assert_eq!(build_key_combo(None, true, false, false, false), "Ctrl");
    }

    #[test]
    fn only_keys_bind_in_gpui() {
        assert_eq!(gpui_keystroke("Ctrl+Shift+KeyM").as_deref(), Some("ctrl-shift-m"));
        assert_eq!(gpui_keystroke("F9").as_deref(), Some("f9"));
        assert_eq!(gpui_keystroke("Alt+Mouse4"), None);
        assert_eq!(gpui_keystroke("Ctrl"), None);
        assert_eq!(gpui_keystroke(""), None);
    }
}
