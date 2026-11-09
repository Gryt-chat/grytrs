//! `MessagesHome.tsx`: what the messages space shows with no conversation
//! open.
//!
//! Your friends, where they are, and the two ways to start something. Only
//! friends this device added, which is `friend_list.rs`'s book rather than
//! what the server lists.

/// Where a friend goes. In voice beats online, and somebody the member list
/// is not carrying at all reads as offline rather than as missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    InVoice,
    Online,
    Offline,
}

/// A friend in a voice channel is only `InVoice` if the member list says
/// which channel: without one there is nowhere for the tile to send you.
pub fn placement(status: Option<&str>, voice_channel_id: Option<&str>) -> Where {
    match status {
        Some("in_voice") if voice_channel_id.is_some_and(|c| !c.is_empty()) => Where::InVoice,
        Some("offline") | None => Where::Offline,
        // In voice with no channel named falls back to online rather than
        // to a tile that goes nowhere.
        Some(_) => Where::Online,
    }
}

/// The line under a name on a mini card. A game wins over the status, and
/// offline keeps its own label whatever else is on the row.
pub enum Line {
    Offline,
    Playing(String),
    Status(String),
}

pub fn status_line(status: Option<&str>, status_label: Option<&str>, game: Option<&str>) -> Line {
    match status {
        Some("offline") | None => Line::Offline,
        _ => match game.map(str::trim).filter(|g| !g.is_empty()) {
            Some(game) => Line::Playing(game.to_string()),
            None => Line::Status(status_label.unwrap_or_default().to_string()),
        },
    }
}

pub const TITLE: &str = "Talk to someone";
pub const NO_FRIENDS: &str = "Add friends from a member list, and they show up here.";
pub const NEW_MESSAGE: &str = "New message";
pub const SEARCH_MESSAGES: &str = "Search messages";
pub const IN_VOICE: &str = "In voice";
pub const ONLINE: &str = "Online";
pub const OFFLINE: &str = "Offline";
/// `channelName(...) ?? "Voice"`: a tile for a channel this device has not
/// been told the name of still says what it is.
pub const VOICE_FALLBACK: &str = "Voice";
pub const JOIN: &str = "Join";

/// The first half of the summary: how many of your friends are about.
pub fn friends_line(friends: usize, in_voice: usize, online: usize) -> String {
    if friends == 0 {
        return NO_FRIENDS.into();
    }
    let about = in_voice + online;
    let verb = if about == 1 { "is" } else { "are" };
    let voice = if in_voice > 0 {
        format!(", {in_voice} in voice")
    } else {
        String::new()
    };
    format!("{about} of your friends {verb} online{voice}.")
}

/// The second half: who has unread. Two are named, and the rest counted.
pub fn waiting_line(names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let who = if names.len() > 2 {
        format!("{} and {} more", names[..2].join(", "), names.len() - 2)
    } else {
        names.join(" and ")
    };
    let verb = if names.len() == 1 { "has" } else { "have" };
    format!("{who} {verb} new messages.")
}

/// Both halves, with the separator only where both are there.
pub fn summary(friends: usize, in_voice: usize, online: usize, waiting: &[String]) -> String {
    [friends_line(friends, in_voice, online), waiting_line(waiting)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// How a conversation is named in the waiting line. A group is named by what
/// it is rather than by its title alone, so "Saturday raid has new messages"
/// does not read as a person.
pub fn waiting_name(is_group: bool, title: &str) -> String {
    if is_group {
        format!("your group with {title}")
    } else {
        title.to_string()
    }
}

/// `⌘K` on a Mac, `Ctrl K` anywhere else.
pub fn search_shortcut(mac: bool) -> &'static str {
    if mac { "\u{2318}K" } else { "Ctrl K" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn in_voice_needs_a_channel_to_send_you_to() {
        assert_eq!(placement(Some("in_voice"), Some("c1")), Where::InVoice);
        // In voice with no channel named is a tile that goes nowhere.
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
    fn one_friend_online_reads_as_is_rather_than_are() {
        assert_eq!(friends_line(3, 0, 1), "1 of your friends is online.");
        assert_eq!(friends_line(3, 0, 2), "2 of your friends are online.");
        // None about is still "are", since zero is plural.
        assert_eq!(friends_line(3, 0, 0), "0 of your friends are online.");
    }

    #[test]
    fn the_voice_clause_only_shows_when_somebody_is_in_one() {
        assert_eq!(friends_line(5, 2, 1), "3 of your friends are online, 2 in voice.");
        assert_eq!(friends_line(5, 0, 1), "1 of your friends is online.");
        // One person, in voice, still counts once.
        assert_eq!(friends_line(5, 1, 0), "1 of your friends is online, 1 in voice.");
    }

    #[test]
    fn no_friends_at_all_says_where_to_get_some() {
        assert_eq!(friends_line(0, 0, 0), NO_FRIENDS);
        // Nothing can be online without a friend to be online, so the count
        // never contradicts this.
        assert_eq!(friends_line(0, 0, 0), friends_line(0, 9, 9));
    }

    #[test]
    fn the_waiting_line_names_two_and_counts_the_rest() {
        assert_eq!(waiting_line(&names(&[])), "");
        assert_eq!(waiting_line(&names(&["Kari"])), "Kari has new messages.");
        assert_eq!(waiting_line(&names(&["Kari", "Ole"])), "Kari and Ole have new messages.");
        assert_eq!(
            waiting_line(&names(&["Kari", "Ole", "Al"])),
            "Kari, Ole and 1 more have new messages."
        );
        assert_eq!(
            waiting_line(&names(&["Kari", "Ole", "Al", "Mira", "Carlo"])),
            "Kari, Ole and 3 more have new messages."
        );
    }

    #[test]
    fn a_group_is_named_by_what_it_is() {
        assert_eq!(waiting_name(true, "Saturday raid"), "your group with Saturday raid");
        assert_eq!(waiting_name(false, "Kari"), "Kari");
    }

    #[test]
    fn the_summary_joins_both_halves_and_drops_an_empty_one() {
        assert_eq!(
            summary(3, 1, 1, &names(&["Kari"])),
            "2 of your friends are online, 1 in voice. Kari has new messages."
        );
        assert_eq!(summary(3, 0, 1, &names(&[])), "1 of your friends is online.");
    }

    #[test]
    fn a_game_wins_over_the_status_unless_they_are_offline() {
        assert!(matches!(
            status_line(Some("online"), Some("Online"), Some("Factorio")),
            Line::Playing(g) if g == "Factorio"
        ));
        assert!(matches!(
            status_line(Some("online"), Some("Online"), None),
            Line::Status(s) if s == "Online"
        ));
        // An empty game name is no game.
        assert!(matches!(
            status_line(Some("afk"), Some("AFK"), Some("  ")),
            Line::Status(s) if s == "AFK"
        ));
        // Offline keeps its own label whatever is on the row.
        assert!(matches!(
            status_line(Some("offline"), Some("Offline"), Some("Factorio")),
            Line::Offline
        ));
        assert!(matches!(status_line(None, None, None), Line::Offline));
    }

    #[test]
    fn the_shortcut_is_the_platforms_own() {
        assert_eq!(search_shortcut(true), "\u{2318}K");
        assert_eq!(search_shortcut(false), "Ctrl K");
    }
}
