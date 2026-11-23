//! The parts of `ChatView.tsx` that decide words: the composer's placeholder,
//! the offline line from `serverView`, and which glyph leads the header.

pub const READ_ONLY_LINE: &str = "You can read here, but not post.";
/// `renderThreadComposer`'s placeholder where the channel takes posts.
pub const THREAD_PLACEHOLDER: &str = "Reply to thread\u{2026}";

/// `connectionLine(...).long`.
pub fn connection_line(reconnecting: bool, unreachable: bool, name: &str) -> Option<String> {
    if reconnecting {
        Some(format!("Reconnecting to {name}\u{2026}"))
    } else if unreachable {
        Some(format!("Can\u{2019}t reach {name}"))
    } else {
        None
    }
}

pub struct Placeholder<'a> {
    pub offline_line: Option<&'a str>,
    pub voice_text_hidden: bool,
    pub may_read: bool,
    pub may_send: bool,
    pub wait_seconds: u32,
    pub channel_name: Option<&'a str>,
    pub dm: bool,
    pub in_clear: bool,
}

/// `placeholderFor`, in its order: offline first, then why you can't post.
pub fn placeholder_for(s: &Placeholder) -> String {
    if let Some(line) = s.offline_line {
        return line.to_string();
    }
    if s.voice_text_hidden {
        return "Can't chat here right now".into();
    }
    if !s.may_read {
        return "This channel is not readable with your role.".into();
    }
    if !s.may_send {
        return READ_ONLY_LINE.into();
    }
    if s.wait_seconds > 0 {
        return format!("Please wait {} seconds...", s.wait_seconds);
    }
    match s.channel_name.filter(|n| !n.is_empty()) {
        None => "Chat with your friends!".into(),
        Some(name) if !s.dm => format!("Message #{name}"),
        Some(name) => format!("Message {name}{}", if s.in_clear { " (not encrypted)" } else { "" }),
    }
}

/// `editorDisabled` in `ChatView`: nothing goes in while offline, shut out of a voice
/// channel's text, unable to read or post, or held by MLS. A rate limit only waits.
pub fn editor_disabled(s: &Placeholder, mls_held: bool) -> bool {
    s.offline_line.is_some() || s.voice_text_hidden || !s.may_send || !s.may_read || mls_held
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Forum,
    Automated,
    Voice,
    Chat,
}

/// `HeaderGlyph`: forum, then a webhook-only channel, then voice.
pub fn header_glyph(forum: bool, automated: bool, voice: bool) -> Glyph {
    if forum {
        Glyph::Forum
    } else if automated {
        Glyph::Automated
    } else if voice {
        Glyph::Voice
    } else {
        Glyph::Chat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Placeholder<'static> {
        Placeholder {
            offline_line: None,
            voice_text_hidden: false,
            may_read: true,
            may_send: true,
            wait_seconds: 0,
            channel_name: Some("General"),
            dm: false,
            in_clear: false,
        }
    }

    #[test]
    fn the_editor_is_shut_for_each_reason_but_a_rate_limit() {
        assert!(!editor_disabled(&base(), false));
        assert!(!editor_disabled(&Placeholder { wait_seconds: 5, ..base() }, false));
        assert!(editor_disabled(&Placeholder { offline_line: Some("Reconnecting"), ..base() }, false));
        assert!(editor_disabled(&Placeholder { voice_text_hidden: true, ..base() }, false));
        assert!(editor_disabled(&Placeholder { may_read: false, ..base() }, false));
        assert!(editor_disabled(&Placeholder { may_send: false, ..base() }, false));
        assert!(editor_disabled(&base(), true));
    }

    #[test]
    fn a_channel_names_itself_with_a_hash() {
        assert_eq!(placeholder_for(&base()), "Message #General");
        assert_eq!(placeholder_for(&Placeholder { dm: true, channel_name: Some("Carlo"), ..base() }), "Message Carlo");
        assert_eq!(
            placeholder_for(&Placeholder { dm: true, in_clear: true, channel_name: Some("Carlo"), ..base() }),
            "Message Carlo (not encrypted)"
        );
        assert_eq!(placeholder_for(&Placeholder { channel_name: None, ..base() }), "Chat with your friends!");
    }

    #[test]
    fn why_you_cannot_post_wins_in_order() {
        let off = Placeholder { offline_line: Some("Can\u{2019}t reach Bokhylla"), may_send: false, ..base() };
        assert_eq!(placeholder_for(&off), "Can\u{2019}t reach Bokhylla");
        assert_eq!(placeholder_for(&Placeholder { may_read: false, may_send: false, ..base() }), "This channel is not readable with your role.");
        assert_eq!(placeholder_for(&Placeholder { may_send: false, ..base() }), READ_ONLY_LINE);
        assert_eq!(placeholder_for(&Placeholder { wait_seconds: 3, ..base() }), "Please wait 3 seconds...");
    }

    #[test]
    fn the_offline_line_and_the_glyph() {
        assert_eq!(connection_line(true, true, "B").as_deref(), Some("Reconnecting to B\u{2026}"));
        assert_eq!(connection_line(false, true, "B").as_deref(), Some("Can\u{2019}t reach B"));
        assert_eq!(connection_line(false, false, "B"), None);
        assert_eq!(header_glyph(true, true, true), Glyph::Forum);
        assert_eq!(header_glyph(false, false, false), Glyph::Chat);
    }
}

/// `emptyLine` for a DM, which here is always sealed (MLS).
pub const DM_EMPTY_LINE: &str = "Nothing here yet. What you send is encrypted on this device, so the server stores something it can\u{2019}t open.";

/// `historyLine` for a DM.
pub fn dm_history_line(server_name: &str) -> String {
    let server = if server_name.is_empty() { "this server" } else { server_name };
    format!("This conversation is on {server}. Messaging them on another server starts a separate one.")
}

/// Under a message held until the server answers (`waitingNote`'s fallback).
pub const WAITING_LINE: &str = "Waiting for the server";

/// `discord-import-tag` beside an imported message's time, and its tooltip.
pub const DISCORD_TAG: &str = "Discord";
pub const DISCORD_TAG_TIP: &str = "Imported from Discord";
/// Between the last imported message and the first one after it.
pub const DISCORD_ENDS: &str = "Discord history ends here";
