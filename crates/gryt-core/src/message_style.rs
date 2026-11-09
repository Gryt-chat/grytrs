//! `MessageStyleSettings`: how messages are drawn, and which side yours go on.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Cozy,
    Compact,
    Bubbles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

pub const TITLE: &str = "Messages";
pub const STYLE_GROUP: &str = "Message style";
pub const STYLE_TEXT: &str = "How messages look in channels and direct messages, on this device only.";
pub const SIDE_GROUP: &str = "Your messages";
pub const SIDE_TEXT: &str = "Where the messages you send sit. Everyone else's stay on the left.";

pub const STYLES: [(Style, &str, &str); 3] = [
    (Style::Cozy, "Cozy", "Pictures and names, like it's always been."),
    (Style::Compact, "Compact", "No pictures, one line per message."),
    (Style::Bubbles, "Bubbles", "Each message in its own bubble."),
];
pub const SIDES: [(Side, &str, &str); 2] = [
    (Side::Left, "On the left", "With everyone else's."),
    (Side::Right, "On the right", "Easier to spot what you said."),
];

/// The previews' colours: two other people, then you.
pub const OTHERS: [u32; 2] = [0xe58aa8, 0x8cc0ea];
pub const MINE: u32 = 0xe8a96b;

pub fn parse_style(s: &str) -> Option<Style> {
    STYLES.iter().find(|(_, label, _)| label.eq_ignore_ascii_case(s)).map(|(v, ..)| *v)
}

pub fn parse_side(s: &str) -> Option<Side> {
    match s {
        "left" => Some(Side::Left),
        "right" => Some(Side::Right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        assert_eq!(parse_style("compact"), Some(Style::Compact));
        assert_eq!(parse_style("Bubbles"), Some(Style::Bubbles));
        assert_eq!(parse_style("tight"), None);
        assert_eq!(parse_side("right"), Some(Side::Right));
    }
}
