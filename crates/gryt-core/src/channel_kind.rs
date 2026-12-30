use crate::lang::{Msg, msg};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Chat,
    Voice,
    Forum,
    Automated,
    Readme,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Chat => "chat",
            Kind::Voice => "voice",
            Kind::Forum => "forum",
            Kind::Automated => "automated",
            Kind::Readme => "readme",
        }
    }

    pub fn parse(id: &str) -> Option<Kind> {
        PICKER.iter().map(|(kind, ..)| *kind).find(|kind| kind.id() == id)
    }

    // Phosphor's name for it, drawn in the fill weight.
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Chat => "chat-teardrop-text",
            Kind::Voice => "speaker-high",
            Kind::Forum => "chats-teardrop",
            Kind::Automated => "robot",
            Kind::Readme => "file-text",
        }
    }
}

// The kinds a server takes; one that's already a readme keeps it on offer.
pub fn picker(readme: bool) -> &'static [(Kind, Msg, Msg)] {
    &PICKER[..if readme { 5 } else { 4 }]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Level {
    #[default]
    All,
    Mentions,
    None,
}

impl Level {
    pub fn wire(self) -> &'static str {
        match self {
            Level::All => "all",
            Level::Mentions => "mentions",
            Level::None => "none",
        }
    }
}

pub const LEVELS: [(Msg, Level); 3] = [
    (msg("Everything"), Level::All),
    (msg("Only mentions"), Level::Mentions),
    (msg("Nothing"), Level::None),
];

// The most a voice channel lets anybody send, in bits a second.
pub const BITRATES: [(Msg, Option<i64>); 7] = [
    (msg("Default"), None),
    (msg("32 kbps"), Some(32_000)),
    (msg("64 kbps"), Some(64_000)),
    (msg("96 kbps"), Some(96_000)),
    (msg("128 kbps"), Some(128_000)),
    (msg("256 kbps"), Some(256_000)),
    (msg("510 kbps"), Some(510_000)),
];

pub fn default_level(kind: Kind) -> Level {
    match kind {
        Kind::Automated => Level::None,
        _ => Level::All,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fields {
    pub kind: &'static str,
    pub layout: &'static str,
    pub automated: bool,
}

pub fn to_fields(kind: Kind) -> Fields {
    match kind {
        Kind::Voice => Fields { kind: "voice", layout: "chat", automated: false },
        Kind::Forum => Fields { kind: "text", layout: "forum", automated: false },
        Kind::Automated => Fields { kind: "text", layout: "chat", automated: true },
        Kind::Readme => Fields { kind: "text", layout: "readme", automated: false },
        Kind::Chat => Fields { kind: "text", layout: "chat", automated: false },
    }
}

pub fn from_fields(kind: Option<&str>, layout: Option<&str>, automated: bool) -> Kind {
    if kind == Some("voice") {
        return Kind::Voice;
    }
    if layout == Some("readme") {
        return Kind::Readme;
    }
    if automated {
        return Kind::Automated;
    }
    if layout == Some("forum") {
        return Kind::Forum;
    }
    Kind::Chat
}

pub const PICKER: [(Kind, Msg, Msg); 5] = [
    (Kind::Chat, msg("Chat"), msg("Normal real-time messages.")),
    (Kind::Voice, msg("Voice"), msg("Talk and screen share.")),
    (Kind::Forum, msg("Forum"), msg("Topics you can browse and solve.")),
    (Kind::Automated, msg("Automated"), msg("Only bots and the system post.")),
    (Kind::Readme, msg("Readme"), msg("Pages to read, like rules or a guide.")),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_maps_onto_three_fields() {
        assert_eq!(
            to_fields(Kind::Forum),
            Fields { kind: "text", layout: "forum", automated: false }
        );
        assert_eq!(
            to_fields(Kind::Automated),
            Fields { kind: "text", layout: "chat", automated: true }
        );
        assert_eq!(to_fields(Kind::Voice).kind, "voice");
    }

    #[test]
    fn the_fields_map_back_in_their_own_order() {
        assert_eq!(from_fields(Some("voice"), Some("forum"), true), Kind::Voice);
        assert_eq!(from_fields(Some("text"), Some("forum"), true), Kind::Automated);
        assert_eq!(from_fields(Some("text"), Some("forum"), false), Kind::Forum);
        assert_eq!(from_fields(None, None, false), Kind::Chat);
    }

    #[test]
    fn a_round_trip_keeps_the_kind() {
        for kind in [Kind::Chat, Kind::Voice, Kind::Forum, Kind::Automated, Kind::Readme] {
            let f = to_fields(kind);
            assert_eq!(from_fields(Some(f.kind), Some(f.layout), f.automated), kind);
        }
    }

    #[test]
    fn every_kind_has_an_id_and_an_icon_of_its_own() {
        let icons: std::collections::HashSet<_> = PICKER.iter().map(|(k, ..)| k.icon()).collect();
        assert_eq!(icons.len(), PICKER.len());
        for (kind, ..) in PICKER {
            assert_eq!(Kind::parse(kind.id()), Some(kind));
            assert!(crate::card_icons::path(kind.icon()).is_some(), "{kind:?}");
        }
        assert!(Kind::parse("loud").is_none());
        assert!(!picker(false).iter().any(|(k, ..)| *k == Kind::Readme) && picker(true).len() == 5);
    }

    #[test]
    fn only_an_automated_channel_starts_quiet() {
        assert_eq!(default_level(Kind::Automated), Level::None);
        assert_eq!(default_level(Kind::Chat), Level::All);
        assert_eq!(default_level(Kind::Voice), Level::All);
        assert_eq!(Level::Mentions.wire(), "mentions");
    }
}
