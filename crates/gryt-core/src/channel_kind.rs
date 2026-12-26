#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Chat,
    Voice,
    Forum,
    Automated,
    Readme,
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

pub const LEVELS: [(&str, Level); 3] = [
    ("Everything", Level::All),
    ("Only mentions", Level::Mentions),
    ("Nothing", Level::None),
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

pub const PICKER: [(Kind, &str, &str); 5] = [
    (Kind::Chat, "Chat", "Normal real-time messages."),
    (Kind::Voice, "Voice", "Talk and screen share."),
    (Kind::Forum, "Forum", "Topics you can browse and solve."),
    (Kind::Automated, "Automated", "Only bots and the system post."),
    (Kind::Readme, "Readme", "Pages to read, like rules or a guide."),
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
    fn only_an_automated_channel_starts_quiet() {
        assert_eq!(default_level(Kind::Automated), Level::None);
        assert_eq!(default_level(Kind::Chat), Level::All);
        assert_eq!(default_level(Kind::Voice), Level::All);
        assert_eq!(Level::Mentions.wire(), "mentions");
    }
}
