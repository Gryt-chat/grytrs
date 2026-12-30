use crate::trn;
use crate::lang::tr;
use serde_json::Value;

use crate::server_ring::Link;

pub const CARD_OPEN_MS: i64 = 600;
pub const CARD_CLOSE_MS: i64 = 300;
pub const TIP_OPEN_MS: i64 = 600;
pub const TIP_GROUP_MS: i64 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Warning,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice {
    pub live: bool,
    pub muted: bool,
    pub reconnecting: bool,
}

pub fn voice_label(v: Voice) -> &'static str {
    match (v.live, v.muted, v.reconnecting) {
        (false, _, true) => tr("Reconnecting to voice"),
        (false, _, false) => tr("Joining voice"),
        (true, true, _) => tr("In voice, muted"),
        (true, false, _) => tr("Connected to voice"),
    }
}

pub fn statuses(link: Link, starting: bool, awaiting: bool, voice: Option<Voice>) -> Vec<(&'static str, Tone)> {
    let mut out = Vec::new();
    if let Some(v) = voice {
        out.push((voice_label(v), if v.live { Tone::Accent } else { Tone::Warning }));
    }
    if awaiting {
        out.push((tr("Requested access"), Tone::Warning));
    }
    if link == Link::Down && !starting && !awaiting {
        out.push((tr("Can\u{2019}t reach it"), Tone::Warning));
    }
    if link == Link::Reconnecting && !starting {
        out.push((tr("Reconnecting"), Tone::Warning));
    }
    if starting {
        out.push((tr("Starting your server"), Tone::Accent));
    }
    if link == Link::Connecting && !starting {
        out.push((tr("Connecting"), Tone::Warning));
    }
    out
}

pub fn voice_nicknames(roster: &crate::held_presence::Roster) -> Vec<String> {
    let mut seen: Vec<(String, String)> = Vec::new();
    for (client, c) in roster {
        let Some(channel) = c.get("voiceChannelId").and_then(Value::as_str) else { continue };
        if channel.is_empty() || channel.starts_with("dm_") {
            continue;
        }
        let key = c.get("serverUserId").and_then(Value::as_str).unwrap_or(client).to_string();
        let name = c.get("nickname").and_then(Value::as_str).unwrap_or_default().to_string();
        match seen.iter_mut().find(|(k, _)| *k == key) {
            Some(entry) => entry.1 = name,
            None => seen.push((key, name)),
        }
    }
    seen.into_iter().map(|(_, name)| name).collect()
}

pub fn in_voice_line(names: &[String]) -> String {
    if names.len() <= 4 {
        return names.join(", ");
    }
    trn!(names.len() - 3, "{names} and {count} more", "{names} and {count} more", names = names[..3].join(", "))
}

pub fn duplicate_line(others: usize) -> Option<String> {
    match others {
        0 => None,
        n => Some(trn!(n, "Also in your list under another address", "Also in your list under {count} other addresses")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn statuses_follow_the_web_client_order_and_colours() {
        assert_eq!(statuses(Link::Up, false, false, None), vec![]);
        assert_eq!(statuses(Link::Connecting, false, false, None), vec![("Connecting", Tone::Warning)]);
        assert_eq!(statuses(Link::Down, false, false, None), vec![("Can\u{2019}t reach it", Tone::Warning)]);
        assert_eq!(statuses(Link::Down, false, true, None), vec![("Requested access", Tone::Warning)]);
        assert_eq!(statuses(Link::Down, true, false, None), vec![("Starting your server", Tone::Accent)]);
        assert_eq!(statuses(Link::Reconnecting, false, false, None), vec![("Reconnecting", Tone::Warning)]);
        let joining = Voice { live: false, muted: false, reconnecting: false };
        assert_eq!(statuses(Link::Up, false, false, Some(joining)), vec![("Joining voice", Tone::Warning)]);
        let muted = Voice { live: true, muted: true, reconnecting: false };
        assert_eq!(statuses(Link::Reconnecting, false, false, Some(muted)), vec![("In voice, muted", Tone::Accent), ("Reconnecting", Tone::Warning)]);
        assert_eq!(voice_label(Voice { live: false, muted: false, reconnecting: true }), "Reconnecting to voice");
        assert_eq!(voice_label(Voice { live: true, muted: false, reconnecting: false }), "Connected to voice");
    }

    #[test]
    fn in_voice_names_once_each_and_never_a_dm_call() {
        let roster = vec![
            ("c1".to_string(), json!({ "serverUserId": "a", "nickname": "Druid", "voiceChannelId": "voice" })),
            ("c2".to_string(), json!({ "serverUserId": "b", "nickname": "Kari", "voiceChannelId": "dm_x" })),
            ("c3".to_string(), json!({ "serverUserId": "c", "nickname": "Echo" })),
            ("c4".to_string(), json!({ "serverUserId": "a", "nickname": "Druid 2", "voiceChannelId": "other" })),
            ("c5".to_string(), json!({ "nickname": "Nils", "voiceChannelId": "voice" })),
        ];
        assert_eq!(voice_nicknames(&roster), ["Druid 2", "Nils"]);
    }

    #[test]
    fn the_line_names_four_then_counts() {
        let names: Vec<String> = ["A", "B", "C", "D", "E", "F"].iter().map(|s| s.to_string()).collect();
        assert_eq!(in_voice_line(&names[..4]), "A, B, C, D");
        assert_eq!(in_voice_line(&names), "A, B, C and 3 more");
        assert_eq!(duplicate_line(0), None);
        assert_eq!(duplicate_line(2).as_deref(), Some("Also in your list under 2 other addresses"));
    }
}
