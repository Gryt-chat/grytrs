use crate::lang::{msg, Msg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    InVoice,
    Online,
    Offline,
}

pub fn placement(status: Option<&str>, voice_channel_id: Option<&str>) -> Where {
    match status {
        Some("in_voice") if voice_channel_id.is_some_and(|c| !c.is_empty()) => Where::InVoice,
        Some("offline") | None => Where::Offline,
        Some(_) => Where::Online,
    }
}

pub const IN_VOICE: Msg = msg("In voice");
pub const ONLINE: Msg = msg("Online");
pub const OFFLINE: Msg = msg("Offline");
pub const VOICE_FALLBACK: Msg = msg("Voice");
pub const JOIN: Msg = msg("Join");

pub fn search_shortcut(mac: bool) -> &'static str {
    if mac { "\u{2318}K" } else { "Ctrl K" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_voice_needs_a_channel_to_send_you_to() {
        assert_eq!(placement(Some("in_voice"), Some("c1")), Where::InVoice);
        assert_eq!(placement(Some("in_voice"), None), Where::Online);
        assert_eq!(placement(Some("in_voice"), Some("")), Where::Online);
    }

    #[test]
    fn somebody_the_member_list_is_not_carrying_reads_as_offline() {
        assert_eq!(placement(None, None), Where::Offline);
        assert_eq!(placement(Some("offline"), None), Where::Offline);
        assert_eq!(placement(Some("online"), None), Where::Online);
        assert_eq!(placement(Some("afk"), None), Where::Online);
    }

    #[test]
    fn the_shortcut_is_the_platforms_own() {
        assert_eq!(search_shortcut(true), "\u{2318}K");
        assert_eq!(search_shortcut(false), "Ctrl K");
    }
}
