//! `channelKind.ts`: the four things a channel can be, and the fields they
//! map to. Out of the picker so both dialogs and the sidebar editor use one
//! mapping.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// What the dialog opens on unless it was opened for another.
    #[default]
    Chat,
    Voice,
    Forum,
    Automated,
}

/// What a member gets from a channel until they pick their own level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Level {
    /// Where three of the four kinds start.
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

/// `NOTIFICATION_LEVEL_OPTIONS`: the same three words as the member's own
/// menu, so the two read alike.
pub const LEVELS: [(&str, Level); 3] = [
    ("Everything", Level::All),
    ("Only mentions", Level::Mentions),
    ("Nothing", Level::None),
];

/// `defaultLevelForKind`: an automated channel is quiet until somebody says
/// otherwise.
pub fn default_level(kind: Kind) -> Level {
    match kind {
        Kind::Automated => Level::None,
        _ => Level::All,
    }
}

/// The stored fields a kind maps onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fields {
    pub kind: &'static str,
    pub layout: &'static str,
    pub automated: bool,
}

/// `kindToFields`.
pub fn to_fields(kind: Kind) -> Fields {
    match kind {
        Kind::Voice => Fields { kind: "voice", layout: "chat", automated: false },
        Kind::Forum => Fields { kind: "text", layout: "forum", automated: false },
        Kind::Automated => Fields { kind: "text", layout: "chat", automated: true },
        Kind::Chat => Fields { kind: "text", layout: "chat", automated: false },
    }
}

/// `fieldsToKind`, in its order: voice first, then automated, then forum.
pub fn from_fields(kind: Option<&str>, layout: Option<&str>, automated: bool) -> Kind {
    if kind == Some("voice") {
        return Kind::Voice;
    }
    if automated {
        return Kind::Automated;
    }
    if layout == Some("forum") {
        return Kind::Forum;
    }
    Kind::Chat
}

/// What the picker draws: four cards, two to a row.
pub const PICKER: [(Kind, &str, &str); 4] = [
    (Kind::Chat, "Chat", "Normal real-time messages."),
    (Kind::Voice, "Voice", "Talk and screen share."),
    (Kind::Forum, "Forum", "Topics you can browse and solve."),
    (Kind::Automated, "Automated", "Only bots and the system post."),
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
        // Voice wins over everything, which is why a voice channel marked
        // automated still reads as voice.
        assert_eq!(from_fields(Some("voice"), Some("forum"), true), Kind::Voice);
        assert_eq!(from_fields(Some("text"), Some("forum"), true), Kind::Automated);
        assert_eq!(from_fields(Some("text"), Some("forum"), false), Kind::Forum);
        assert_eq!(from_fields(None, None, false), Kind::Chat);
    }

    #[test]
    fn a_round_trip_keeps_the_kind() {
        for kind in [Kind::Chat, Kind::Voice, Kind::Forum, Kind::Automated] {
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
