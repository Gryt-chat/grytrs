//! The client's `hooks/textMute.ts`: a server mute stops text as well as voice,
//! so the composer has to know about it. Keyed by host, since a mute belongs to
//! one server. The clock is passed in.

use std::collections::HashMap;

use serde_json::Value;

/// `until` is epoch milliseconds, `None` when the server named no end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMute {
    pub until: Option<f64>,
}

impl TextMute {
    /// A mute whose end has passed is over, whatever the server last said.
    fn is_over(&self, now: f64) -> bool {
        self.until.is_some_and(|u| u <= now)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TextMutes {
    mutes: HashMap<String, TextMute>,
}

impl TextMutes {
    /// `setTextMute`: a `server:muted` push, or a send the server refused. `None` unmutes.
    /// A lapsed entry stays, as the record that this host's mute already ended.
    pub fn set(&mut self, host: &str, mute: Option<TextMute>) {
        if host.is_empty() {
            return;
        }
        match mute {
            Some(m) => {
                self.mutes.insert(host.to_string(), m);
            }
            None => {
                self.mutes.remove(host);
            }
        }
    }

    /// `noteServerMute`: the member list's flag, which carries no expiry and can
    /// still say muted after one lapsed. It starts a mute, never restarts one.
    pub fn note_server_mute(&mut self, host: &str, muted: bool) {
        if host.is_empty() {
            return;
        }
        if !muted {
            self.set(host, None);
        } else if !self.mutes.contains_key(host) {
            self.set(host, Some(TextMute { until: None }));
        }
    }

    /// `textMuteFor`: the mute in force on a server right now.
    pub fn mute_for(&self, host: &str, now: f64) -> Option<TextMute> {
        self.mutes.get(host).filter(|m| !host.is_empty() && !m.is_over(now)).copied()
    }

    /// `resetTextMutes`.
    pub fn reset(&mut self) {
        self.mutes.clear();
    }

    /// When the soonest mute still running lifts, for a redraw then.
    /// Gryt's timer skips one more than 2^31 - 1 ms off.
    pub fn next_lift(&self, now: f64) -> Option<f64> {
        self.mutes
            .values()
            .filter_map(|m| m.until)
            .filter(|&u| u > now && u - now <= 2_147_483_647.0)
            .min_by(f64::total_cmp)
    }
}

/// `parseMuteExpiry`: anything that isn't a usable date string is no end.
pub fn parse_mute_expiry(value: &Value) -> Option<f64> {
    let at = crate::js::date_parse(value.as_str()?);
    (!at.is_nan()).then_some(at)
}

/// The `server:muted` toast. `lifts_at` is `muteLiftsAt`, when there's an end.
pub fn muted_toast(muted: bool, reason: Option<&str>, lifts_at: Option<&str>) -> String {
    if !muted {
        return "Your server mute has been removed.".into();
    }
    match (reason, lifts_at) {
        // Nobody pressed a button for a spam timeout, so "by an admin" would be wrong.
        (Some("spam"), Some(at)) => format!("The spam filter muted you until {at}."),
        _ => "You have been server muted by an admin.".into(),
    }
}

pub fn deafened_toast(deafened: bool) -> &'static str {
    if deafened {
        "You have been server deafened by an admin."
    } else {
        "Your server deafen has been removed."
    }
}

/// What the composer says instead of letting you type.
pub fn mute_line(lifts_at: Option<&str>) -> String {
    match lifts_at {
        Some(at) => format!("You\u{2019}re muted on this server until {at}."),
        None => "You\u{2019}re muted on this server.".into(),
    }
}

/// `moderationResult`: the quiet success toast after a moderation action of ours.
pub fn moderation_result(event: &str, payload: &Value) -> Option<&'static str> {
    let flag = |k: &str| payload.get(k).is_some_and(crate::js::truthy);
    Some(match event {
        "server:kick:success" => "Kicked.",
        "server:ban:success" => "Banned.",
        "server:unban:success" => "Unbanned.",
        "server:mute:success" if flag("muted") => "Server muted.",
        "server:mute:success" => "Server mute removed.",
        "server:deafen:success" if flag("deafened") => "Server deafened.",
        "server:deafen:success" => "Server deafen removed.",
        _ => return None,
    })
}
