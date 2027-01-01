use crate::trn;
use crate::lang::{Msg, msg, tr};
use crate::trf;

pub const READ_ONLY_LINE: Msg = msg("You can read here, but not post.");
pub const THREAD_PLACEHOLDER: Msg = msg("Reply to thread\u{2026}");

pub fn connection_line(reconnecting: bool, unreachable: bool, name: &str) -> Option<String> {
    if reconnecting {
        Some(trf!("Reconnecting to {name}\u{2026}", name))
    } else if unreachable {
        Some(trf!("Can\u{2019}t reach {name}", name))
    } else {
        None
    }
}

pub struct Placeholder<'a> {
    pub offline_line: Option<&'a str>,
    pub plan_line: Option<&'a str>,
    pub voice_text_hidden: bool,
    pub may_read: bool,
    pub may_send: bool,
    pub wait_seconds: u32,
    pub channel_name: Option<&'a str>,
    pub dm: bool,
    pub in_clear: bool,
}

// A server's own emoji can't be drawn in plain text, so its `:code:` is left out. A name that's only codes stays.
fn without_emoji_codes(name: &str) -> String {
    let (mut out, mut rest) = (String::new(), name);
    while let Some(at) = rest.find(':') {
        let after = &rest[at + 1..];
        let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).filter(|&e| e > 0 && after[e..].starts_with(':'));
        out.push_str(&rest[..at]);
        match end {
            Some(e) if out.chars().next_back().is_none_or(char::is_whitespace) => rest = &after[e + 1..],
            _ => {
                out.push(':');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() { name.to_string() } else { out }
}

pub fn placeholder_for(s: &Placeholder) -> String {
    if let Some(line) = s.offline_line.or(s.plan_line) {
        return line.to_string();
    }
    if s.voice_text_hidden {
        return tr("Can't chat here right now").into();
    }
    if !s.may_read {
        return tr("This channel is not readable with your role.").into();
    }
    if !s.may_send {
        return tr(READ_ONLY_LINE).into();
    }
    if s.wait_seconds > 0 {
        return trn!(s.wait_seconds, "Please wait {count} second...", "Please wait {count} seconds...");
    }
    match s.channel_name.filter(|n| !n.is_empty()) {
        None => tr("Chat with your friends!").into(),
        Some(name) if !s.dm => trf!("Message #{channel}", channel = without_emoji_codes(name)),
        Some(name) if s.in_clear => trf!("Message {name} (not encrypted)", name),
        Some(name) => trf!("Message {name}", name),
    }
}

pub const VOICE_TEXT_NOTICE: Msg =
    msg("There\u{2019}s no text chat here right now. It\u{2019}s either switched off for this channel, or you need to join the call first.");

pub fn voice_text_hidden(is_call_channel: bool, connected: bool, text_in_voice: bool) -> bool {
    is_call_channel && !(connected && text_in_voice)
}

pub fn editor_disabled(s: &Placeholder, mls_held: bool) -> bool {
    s.offline_line.is_some() || s.plan_line.is_some() || s.voice_text_hidden || !s.may_send || !s.may_read || mls_held
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Forum,
    Automated,
    Voice,
    Chat,
}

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

    #[test]
    fn says_who_replied_to_whom() {
        let to = |who| Some((Some(who), "Wren"));
        assert_eq!(replied(Some("me"), "Otter", to("me"), "me", false), "You replied to yourself");
        assert_eq!(replied(Some("me"), "Otter", to("w"), "me", false), "You replied");
        assert_eq!(replied(Some("w"), "Wren", to("me"), "me", false), "Replied to you");
        assert_eq!(replied(Some("f"), "Finch", to("w"), "me", true), "Finch replied to Wren");
        assert_eq!(replied(Some("f"), "Finch", None, "me", true), "Finch replied to a message");
    }

    fn base() -> Placeholder<'static> {
        Placeholder {
            offline_line: None,
            plan_line: None,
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
        assert!(editor_disabled(&Placeholder { plan_line: Some("Read-only"), ..base() }, false));
        assert!(editor_disabled(&Placeholder { voice_text_hidden: true, ..base() }, false));
        assert!(editor_disabled(&Placeholder { may_read: false, ..base() }, false));
        assert!(editor_disabled(&Placeholder { may_send: false, ..base() }, false));
        assert!(editor_disabled(&base(), true));
    }

    #[test]
    fn a_call_channels_chat_needs_the_call_and_the_setting() {
        assert!(!voice_text_hidden(true, true, true));
        assert!(voice_text_hidden(true, false, true));
        assert!(voice_text_hidden(true, true, false));
        assert!(!voice_text_hidden(false, false, false));
    }

    #[test]
    fn a_channel_names_itself_with_a_hash() {
        assert_eq!(placeholder_for(&base()), "Message #General");
        for (name, want) in [(":spin: General", "Message #General"), ("a:b", "Message #a:b"), ("10:30:15 talk", "Message #10:30:15 talk"), (":spin:", "Message #:spin:")] {
            assert_eq!(placeholder_for(&Placeholder { channel_name: Some(name), ..base() }), want);
        }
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
        assert_eq!(placeholder_for(&Placeholder { plan_line: Some("Bokhylla is read-only for now"), may_send: false, ..base() }), "Bokhylla is read-only for now");
        assert_eq!(placeholder_for(&Placeholder { may_read: false, may_send: false, ..base() }), "This channel is not readable with your role.");
        assert_eq!(placeholder_for(&Placeholder { may_send: false, ..base() }), tr(READ_ONLY_LINE));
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

    fn row(v: serde_json::Value) -> crate::protocol::Message {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn only_a_plain_row_from_a_person_is_marked() {
        assert!(marked_unencrypted(&row(serde_json::json!({ "messageId": "a", "text": "hi", "senderServerUserId": "u1" }))));
        assert!(!marked_unencrypted(&row(serde_json::json!({ "messageId": "b", "sealed": "{}", "senderServerUserId": "u1" }))));
        assert!(!marked_unencrypted(&row(serde_json::json!({ "messageId": "c", "text": "joined", "senderServerUserId": "system" }))));
        assert!(!marked_unencrypted(&row(serde_json::json!({ "messageId": "d", "text": "x", "mls_placeholder": { "seq": 1 } }))));
    }

    #[test]
    fn older_pages_start_at_the_oldest_row_until_the_server_says_stop() {
        let rows = [row(serde_json::json!({ "messageId": "a", "createdAt": "2026-12-01T10:00:00.000Z" })), row(serde_json::json!({ "messageId": "b", "createdAt": "2026-12-02T10:00:00.000Z" }))];
        assert_eq!(older_cursor(&rows, false, false), Some(("2026-12-01T10:00:00.000Z".into(), "a".into())));
        assert_eq!(older_cursor(&rows, true, false), None);
        assert_eq!(older_cursor(&rows, false, true), None);
        assert_eq!(older_cursor(&[], false, false), None);
        let of = |more| crate::protocol::PageOf { has_more: more, ..Default::default() };
        assert!(!has_older(&of(Some(false)), 50, 50));
        assert!(has_older(&of(Some(true)), 3, 50));
        assert!(has_older(&of(None), 50, 50));
        assert!(!has_older(&of(None), 12, 50));
    }

    #[test]
    fn deleting_a_thread_root_counts_the_replies_going_with_it() {
        assert_eq!(delete_description(0), "This deletes the message for everyone. You can't undo it.");
        assert_eq!(delete_description(1), "This deletes the message and the 1 reply in its thread. You can't undo it.");
        assert_eq!(delete_description(3), "This deletes the message and the 3 replies in its thread. You can't undo it.");
    }

    #[test]
    fn a_reaction_names_who_left_it() {
        let users = ["me".to_string(), "b".to_string(), "c".to_string()];
        let name_of = |id: &str| (id == "b").then(|| "Kari".to_string());
        assert_eq!(reacted_by(&users, "me", name_of), "You, Kari, c");
        assert_eq!(reacted_by(&users, "me", |id| Some(id.to_uppercase())), "ME, B, C");
    }

    #[test]
    fn a_dm_shows_its_newest_rows_until_older_ones_are_asked_for() {
        assert_eq!(archive_page(120, 50), (70, false));
        assert_eq!(archive_page(120, 150), (0, true));
        assert_eq!(archive_page(50, 50), (0, true));
        assert_eq!(archive_page(0, 50), (0, true));
    }

    #[test]
    fn the_counter_shows_from_3500_and_counts_utf16() {
        assert_eq!(counter(&"a".repeat(3499)), None);
        assert_eq!(counter(&"a".repeat(3500)), Some(("500".into(), false)));
        assert_eq!(counter(&format!("  {}  ", "a".repeat(4000))), Some(("0".into(), false)));
        assert_eq!(counter(&"a".repeat(4001)), Some(("-1".into(), true)));
        assert_eq!(counter(&"a".repeat(5200)), Some(("-1,200".into(), true)));
        assert_eq!(counter(&"\u{1F600}".repeat(1800)), Some(("400".into(), false)));
        assert!(too_long(&"\u{1F600}".repeat(2001)));
        assert!(!too_long(&format!("{} ", "a".repeat(4000))));
    }

    #[test]
    fn up_edits_your_newest_plain_message() {
        let rows = [
            row(serde_json::json!({ "messageId": "a", "text": "first", "senderServerUserId": "me" })),
            row(serde_json::json!({ "messageId": "b", "text": "second", "senderServerUserId": "me" })),
            row(serde_json::json!({ "messageId": "c", "text": "theirs", "senderServerUserId": "u2" })),
            row(serde_json::json!({ "messageId": "d", "text": "", "senderServerUserId": "me" })),
            row(serde_json::json!({ "messageId": "e", "text": "sealed", "sealed": "{}", "senderServerUserId": "me" })),
            row(serde_json::json!({ "messageId": "f", "text": "sending", "waiting": true, "senderServerUserId": "me" })),
            row(serde_json::json!({ "messageId": "g", "text": "lost", "failed": true, "senderServerUserId": "me" })),
        ];
        assert_eq!(last_editable(&rows, "me").map(|m| m.message_id.as_str()), Some("b"));
        let mut opened = rows.clone();
        opened[4].sealed_state = Some(crate::sealed_message::SealedState::Open);
        assert_eq!(last_editable(&opened, "me").map(|m| m.message_id.as_str()), Some("e"));
        assert_eq!(last_editable(&rows, "u3").map(|m| m.message_id.as_str()), None);
        assert_eq!(last_editable(&rows, "").map(|m| m.message_id.as_str()), None);
    }
}

pub const DM_EMPTY_LINE: Msg = msg("Nothing here yet. What you send is encrypted on this device, so the server stores something it can\u{2019}t open.");
pub const DM_COPY_ASKING: Msg = msg("Getting your messages from your other devices");
pub const DM_COPY_MISSING: Msg = msg("Your older messages aren\u{2019}t on this device yet. Open Gryt on one that has them and they\u{2019}ll come over.");
pub const DM_EMPTY_CLEAR_LINE: Msg = msg("Nothing here yet. This one isn\u{2019}t encrypted, so whoever runs the server can read it.");

pub fn dm_history_line(server_name: &str) -> String {
    let server = if server_name.is_empty() { tr("this server") } else { server_name };
    trf!("This conversation is on {server}. Messaging them on another server starts a separate one.", server)
}

pub const WAITING_LINE: Msg = msg("Waiting for the server");
pub const NEW_LINE_READ_MS: i64 = 3_000;
pub const FAR_SCREENS: f32 = 2.0;
pub const AT_BOTTOM_PX: f32 = 120.0;
pub const NEWER_PX: f32 = 200.0;
pub const OLDER_PX: f32 = 200.0;

pub const FAILED_LINE: Msg = msg("Failed to send");

pub const DISCORD_TAG: &str = "Discord";
pub const DISCORD_TAG_TIP: Msg = msg("Imported from Discord");
pub const DISCORD_ENDS: Msg = msg("Discord history ends here");
pub const ENCRYPTED_FROM: Msg = msg("Encrypted from here on");
pub const NOT_ENCRYPTED_TIP: Msg = msg("Not encrypted. Whoever runs this server can read this message.");

pub fn marked_unencrypted(m: &crate::protocol::Message) -> bool {
    m.sealed.is_none() && m.mls_placeholder.is_none() && !m.is_system_line()
}

pub fn older_cursor(rows: &[crate::protocol::Message], loading: bool, exhausted: bool) -> Option<(String, String)> {
    if loading || exhausted {
        return None;
    }
    let oldest = rows.first()?;
    Some((oldest.fetch_cursor()?, oldest.message_id.clone()))
}

pub fn has_older(of: &crate::protocol::PageOf, got: usize, page: usize) -> bool {
    of.has_more.unwrap_or(got >= page)
}

pub fn archive_page(len: usize, shown: usize) -> (usize, bool) {
    (len.saturating_sub(shown), len <= shown)
}

// Above a reply in Bubbles: who answered whom, the way the phones say it.
pub fn replied(sender: Option<&str>, name: &str, to: Option<(Option<&str>, &str)>, me: &str, group: bool) -> String {
    let mine = sender == Some(me);
    let say = |you: Msg, them: Msg, short: Msg| if mine { tr(you).to_string() } else if group { trf!(them, name) } else { tr(short).to_string() };
    match to {
        None => say(msg("You replied to a message"), msg("{name} replied to a message"), msg("Replied to a message")),
        Some((to, _)) if to == sender => say(msg("You replied to yourself"), msg("{name} replied to themself"), msg("Replied to themself")),
        Some((to, _)) if to == Some(me) => say(msg("You replied to you"), msg("{name} replied to you"), msg("Replied to you")),
        Some((_, author)) if group && mine => trf!("You replied to {author}", author),
        Some((_, author)) if group => trf!("{name} replied to {author}", name, author),
        Some(_) => say(msg("You replied"), msg("{name} replied"), msg("Replied")),
    }
}

pub const DELETE_TITLE: Msg = msg("Delete message?");

pub fn delete_description(replies: u64) -> String {
    if replies == 0 {
        return tr("This deletes the message for everyone. You can't undo it.").into();
    }
    trn!(replies, "This deletes the message and the {count} reply in its thread. You can't undo it.", "This deletes the message and the {count} replies in its thread. You can't undo it.")
}

pub fn reacted_by(users: &[String], me: &str, name_of: impl Fn(&str) -> Option<String>) -> String {
    let name = |id: &String| name_of(id).unwrap_or_else(|| if id == me { crate::lang::tr("You").into() } else { id.clone() });
    users.iter().map(name).collect::<Vec<_>>().join(", ")
}

pub const MESSAGE_MAX_LENGTH: usize = 4000;
pub const COUNTER_VISIBLE_FROM: usize = MESSAGE_MAX_LENGTH - 500;

// UTF-16 units, as JavaScript's length counts.
fn length(text: &str) -> usize {
    text.trim().encode_utf16().count()
}

pub fn too_long(text: &str) -> bool {
    length(text) > MESSAGE_MAX_LENGTH
}

pub fn counter(text: &str) -> Option<(String, bool)> {
    let len = length(text);
    if len < COUNTER_VISIBLE_FROM {
        return None;
    }
    let left = MESSAGE_MAX_LENGTH as i64 - len as i64;
    let shown = crate::discord_import::fmt_count(left.unsigned_abs());
    Some((if left < 0 { format!("-{shown}") } else { shown }, left < 0))
}

pub fn last_editable<'a>(rows: &'a [crate::protocol::Message], me: &str) -> Option<&'a crate::protocol::Message> {
    if me.is_empty() {
        return None;
    }
    rows.iter().rev().find(|m| {
        m.sender_id.as_deref() == Some(me) && !m.body().is_empty() && m.readable() && !m.waiting && !m.failed
    })
}
