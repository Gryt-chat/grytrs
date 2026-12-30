use crate::lang::tr;
use crate::trf;
use std::collections::HashMap;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMute {
    pub until: Option<f64>,
}

impl TextMute {
    fn is_over(&self, now: f64) -> bool {
        self.until.is_some_and(|u| u <= now)
    }
}

#[derive(Debug, Clone, Default)]
pub struct TextMutes {
    mutes: HashMap<String, TextMute>,
}

impl TextMutes {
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

    pub fn mute_for(&self, host: &str, now: f64) -> Option<TextMute> {
        self.mutes.get(host).filter(|m| !host.is_empty() && !m.is_over(now)).copied()
    }

    pub fn reset(&mut self) {
        self.mutes.clear();
    }

    pub fn next_lift(&self, now: f64) -> Option<f64> {
        self.mutes
            .values()
            .filter_map(|m| m.until)
            .filter(|&u| u > now && u - now <= 2_147_483_647.0)
            .min_by(f64::total_cmp)
    }
}

pub fn parse_mute_expiry(value: &Value) -> Option<f64> {
    let at = crate::js::date_parse(value.as_str()?);
    (!at.is_nan()).then_some(at)
}

pub fn muted_toast(muted: bool, reason: Option<&str>, lifts_at: Option<&str>) -> String {
    if !muted {
        return tr("Your server mute has been removed.").into();
    }
    match (reason, lifts_at) {
        (Some("spam"), Some(at)) => trf!("The spam filter muted you until {time}.", time = at),
        _ => tr("You have been server muted by an admin.").into(),
    }
}

pub fn deafened_toast(deafened: bool) -> &'static str {
    if deafened {
        tr("You have been server deafened by an admin.")
    } else {
        tr("Your server deafen has been removed.")
    }
}

pub fn mute_line(lifts_at: Option<&str>) -> String {
    match lifts_at {
        Some(at) => trf!("You\u{2019}re muted on this server until {time}.", time = at),
        None => tr("You\u{2019}re muted on this server.").into(),
    }
}

pub fn moderation_result(event: &str, payload: &Value) -> Option<&'static str> {
    let flag = |k: &str| payload.get(k).is_some_and(crate::js::truthy);
    Some(match event {
        "server:kick:success" => tr("Kicked."),
        "server:ban:success" => tr("Banned."),
        "server:unban:success" => tr("Unbanned."),
        "server:mute:success" if flag("muted") => tr("Server muted."),
        "server:mute:success" => tr("Server mute removed."),
        "server:deafen:success" if flag("deafened") => tr("Server deafened."),
        "server:deafen:success" => tr("Server deafen removed."),
        _ => return None,
    })
}
