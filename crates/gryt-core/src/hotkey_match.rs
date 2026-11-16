//! The background half of Gryt's hotkeys, from `electron/main.ts` and `parseCombo` in
//! `lib/hotkeys.ts`: a combo read into a key or mouse button with its modifiers, and a
//! keyboard and mouse hook's events matched against the bindings.

/// `parseCombo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub code: Option<String>,
    pub mouse_button: Option<u8>,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

pub fn parse_combo(combo: &str) -> Option<Parsed> {
    if combo.is_empty() {
        return None;
    }
    let parts: Vec<&str> = combo.split('+').collect();
    let base = *parts.last()?;
    let has = |m: &str| parts.contains(&m);
    let mouse = (base.len() == 6 && base.starts_with("Mouse")).then(|| base[5..].parse::<u8>().ok()).flatten().filter(|b| (1..=5).contains(b));
    Some(Parsed {
        code: mouse.is_none().then(|| base.to_string()),
        mouse_button: mouse,
        ctrl: has("Ctrl"),
        shift: has("Shift"),
        alt: has("Alt"),
        meta: has("Meta"),
    })
}

/// What a hook reports: a key by its set-1 scan code and extended flag, or a mouse button
/// numbered physically, 3 for the middle and 4 and 5 for the side ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Input {
    Key { scan: u16, extended: bool },
    Mouse(u8),
}

/// A DOM `code` as the scan code Windows reports for that physical key, which is what
/// uiohook's keycodes are too. None for a code with no key behind it.
pub fn input_for_code(code: &str) -> Option<Input> {
    let key = |scan: u16| Some(Input::Key { scan, extended: false });
    let ext = |scan: u16| Some(Input::Key { scan, extended: true });
    const LETTERS: [u16; 26] = [
        0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16,
        0x2f, 0x11, 0x2d, 0x15, 0x2c,
    ];
    if let Some(l) = code.strip_prefix("Key").filter(|l| l.len() == 1) {
        let c = l.as_bytes()[0];
        return c.is_ascii_uppercase().then(|| LETTERS[(c - b'A') as usize]).and_then(key);
    }
    if let Some(d) = code.strip_prefix("Digit").filter(|d| d.len() == 1) {
        let n = d.as_bytes()[0].checked_sub(b'0').filter(|n| *n <= 9)?;
        return key(if n == 0 { 0x0b } else { 0x01 + n as u16 });
    }
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => key(0x3a + n),
            11 => key(0x57),
            12 => key(0x58),
            13..=23 => key(0x64 + n - 13),
            24 => key(0x76),
            _ => None,
        };
    }
    match code {
        "Escape" => key(0x01),
        "Minus" => key(0x0c),
        "Equal" => key(0x0d),
        "Backspace" => key(0x0e),
        "Tab" => key(0x0f),
        "BracketLeft" => key(0x1a),
        "BracketRight" => key(0x1b),
        "Enter" => key(0x1c),
        "Semicolon" => key(0x27),
        "Quote" => key(0x28),
        "Backquote" => key(0x29),
        "Backslash" => key(0x2b),
        "Comma" => key(0x33),
        "Period" => key(0x34),
        "Slash" => key(0x35),
        "Space" => key(0x39),
        "CapsLock" => key(0x3a),
        "NumLock" => ext(0x45),
        "ScrollLock" => key(0x46),
        "Numpad7" => key(0x47),
        "Numpad8" => key(0x48),
        "Numpad9" => key(0x49),
        "NumpadSubtract" => key(0x4a),
        "Numpad4" => key(0x4b),
        "Numpad5" => key(0x4c),
        "Numpad6" => key(0x4d),
        "NumpadAdd" => key(0x4e),
        "Numpad1" => key(0x4f),
        "Numpad2" => key(0x50),
        "Numpad3" => key(0x51),
        "Numpad0" => key(0x52),
        "NumpadDecimal" => key(0x53),
        "NumpadMultiply" => key(0x37),
        "NumpadDivide" => ext(0x35),
        "NumpadEnter" => ext(0x1c),
        "PrintScreen" => ext(0x37),
        "Home" => ext(0x47),
        "ArrowUp" => ext(0x48),
        "PageUp" => ext(0x49),
        "ArrowLeft" => ext(0x4b),
        "ArrowRight" => ext(0x4d),
        "End" => ext(0x4f),
        "ArrowDown" => ext(0x50),
        "PageDown" => ext(0x51),
        "Insert" => ext(0x52),
        "Delete" => ext(0x53),
        _ => None,
    }
}

/// The modifiers held when a hook's event came.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Binding {
    input: Input,
    mods: Mods,
}

/// `hotkeyBindings` and `hotkeyHeld`: a binding per action index, and which are down.
#[derive(Debug, Default)]
pub struct Matcher {
    bindings: Vec<Option<Binding>>,
    held: Vec<usize>,
}

impl Matcher {
    /// `registerHotkeys`: one combo per action, an empty or unreadable one left unbound.
    pub fn new(combos: &[String]) -> Matcher {
        let bindings = combos
            .iter()
            .map(|c| {
                let p = parse_combo(c)?;
                let input = match (&p.code, p.mouse_button) {
                    (_, Some(b)) => Input::Mouse(b),
                    (Some(code), None) => input_for_code(code)?,
                    (None, None) => return None,
                };
                Some(Binding { input, mods: Mods { ctrl: p.ctrl, shift: p.shift, alt: p.alt, meta: p.meta } })
            })
            .collect();
        Matcher { bindings, held: Vec::new() }
    }

    /// `onHotkeyPress`: the action whose input and modifiers match exactly, once per hold,
    /// since a held key repeats.
    pub fn press(&mut self, input: Input, mods: Mods) -> Option<usize> {
        let action = self.bindings.iter().position(|b| b.is_some_and(|b| b.input == input && b.mods == mods))?;
        if self.held.contains(&action) {
            return None;
        }
        self.held.push(action);
        Some(action)
    }

    /// `onHotkeyRelease`: modifiers ignored, since letting go of Shift first is normal.
    pub fn release(&mut self, input: Input) -> Option<usize> {
        let at = self.held.iter().position(|a| self.bindings[*a].is_some_and(|b| b.input == input))?;
        Some(self.held.remove(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_parse_as_gryt_reads_them() {
        assert_eq!(parse_combo(""), None);
        let p = parse_combo("Ctrl+Shift+KeyM").unwrap();
        assert_eq!((p.code.as_deref(), p.mouse_button, p.ctrl, p.shift, p.alt, p.meta), (Some("KeyM"), None, true, true, false, false));
        let m = parse_combo("Alt+Mouse4").unwrap();
        assert_eq!((m.code, m.mouse_button, m.alt), (None, Some(4), true));
    }

    #[test]
    fn codes_are_the_physical_keys() {
        assert_eq!(input_for_code("KeyA"), Some(Input::Key { scan: 0x1e, extended: false }));
        assert_eq!(input_for_code("KeyM"), Some(Input::Key { scan: 0x32, extended: false }));
        assert_eq!(input_for_code("Digit0"), Some(Input::Key { scan: 0x0b, extended: false }));
        assert_eq!(input_for_code("Digit1"), Some(Input::Key { scan: 0x02, extended: false }));
        assert_eq!(input_for_code("F10"), Some(Input::Key { scan: 0x44, extended: false }));
        assert_eq!(input_for_code("F13"), Some(Input::Key { scan: 0x64, extended: false }));
        assert_eq!(input_for_code("ArrowLeft"), Some(Input::Key { scan: 0x4b, extended: true }));
        assert_eq!(input_for_code("Numpad4"), Some(Input::Key { scan: 0x4b, extended: false }));
        assert_eq!(input_for_code("Nonsense"), None);
    }

    #[test]
    fn a_press_matches_exactly_and_a_release_ignores_modifiers() {
        let mut m = Matcher::new(&["Ctrl+KeyM".into(), String::new(), "Mouse5".into()]);
        let key_m = Input::Key { scan: 0x32, extended: false };
        let ctrl = Mods { ctrl: true, ..Mods::default() };
        assert_eq!(m.press(key_m, Mods::default()), None, "no Ctrl");
        assert_eq!(m.press(key_m, ctrl), Some(0));
        assert_eq!(m.press(key_m, ctrl), None, "key repeat");
        assert_eq!(m.release(key_m), Some(0), "Ctrl let go first");
        assert_eq!(m.release(key_m), None);
        assert_eq!(m.press(Input::Mouse(5), Mods::default()), Some(2));
        assert_eq!(m.press(Input::Mouse(4), Mods::default()), None);
    }
}
