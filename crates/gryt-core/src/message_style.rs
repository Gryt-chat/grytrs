use crate::lang::{Msg, msg};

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

pub const TITLE: Msg = msg("Messages");
pub const STYLE_GROUP: Msg = msg("Message style");
pub const STYLE_TEXT: Msg = msg("How messages look in channels and direct messages, on this device only.");
pub const SIDE_GROUP: Msg = msg("Your messages");
pub const SIDE_TEXT: Msg = msg("Where the messages you send sit. Everyone else's stay on the left.");

pub const STYLES: [(Style, Msg, Msg); 3] = [
    (Style::Cozy, msg("Cozy"), msg("Pictures and names, like it's always been.")),
    (Style::Compact, msg("Compact"), msg("No pictures, one line per message.")),
    (Style::Bubbles, msg("Bubbles"), msg("Each message in its own bubble.")),
];
pub const SIDES: [(Side, Msg, Msg); 2] = [
    (Side::Left, msg("On the left"), msg("With everyone else's.")),
    (Side::Right, msg("On the right"), msg("Easier to spot what you said.")),
];

pub const OTHERS: [u32; 2] = [0xe58aa8, 0x8cc0ea];
pub const MINE: u32 = 0xe8a96b;

pub fn parse_style(s: &str) -> Option<Style> {
    STYLES.iter().find(|(_, label, _)| label.english().eq_ignore_ascii_case(s)).map(|(v, ..)| *v)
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
