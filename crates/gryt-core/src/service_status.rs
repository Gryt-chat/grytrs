use crate::lang::{Msg, msg, tr};

pub const STATUS_API_URL: &str = "https://status.gryt.chat/api/v1/config";
pub const STATUS_PAGE: &str = "https://status.gryt.chat";
pub const POLL_INTERVAL_MS: i64 = 60_000;
pub const FAILURES_BEFORE_BANNER: u32 = 2;
pub const FETCH_TIMEOUT_MS: u64 = 8_000;
pub const STARTUP_TIMEOUT_MS: u64 = 6_000;
pub const INTERNET_CHECK_URLS: [&str; 2] = ["https://status.gryt.chat/", "https://gryt.chat/"];
const MAX_MESSAGE: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Outage,
    Warning,
    Information,
    Operational,
    None,
}

impl Kind {
    fn parse(s: Option<&str>) -> Kind {
        match s {
            Some("outage") => Kind::Outage,
            Some("warning") => Kind::Warning,
            Some("information") => Kind::Information,
            Some("operational") => Kind::Operational,
            _ => Kind::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub message: String,
    pub kind: Kind,
    pub timestamp: String,
}

pub fn pick_announcement(raw: &serde_json::Value) -> Option<Announcement> {
    let list = raw.get("announcements")?.as_array()?;
    list.iter()
        .filter(|a| a.is_object() && a.get("archived").and_then(|v| v.as_bool()) != Some(true))
        .filter_map(|a| {
            let message: String = a.get("message")?.as_str()?.trim().chars().take(MAX_MESSAGE).collect();
            (!message.is_empty()).then(|| Announcement {
                message,
                kind: Kind::parse(a.get("type").and_then(|v| v.as_str())),
                timestamp: a.get("timestamp").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            })
        })
        .filter(|a| a.kind != Kind::Operational)
        .reduce(|newest, a| if a.timestamp > newest.timestamp { a } else { newest })
}

pub fn nm_online(state: u32) -> bool {
    !matches!(state, 10 | 20 | 30)
}

pub fn nlm_online(connectivity: i32) -> bool {
    connectivity & !0x3 != 0
}

pub fn reachability_online(flags: u32) -> bool {
    flags & 0x2 != 0 && flags & 0x4 == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Reachable,
    Unreachable,
    Offline,
}

pub fn classify_reach(os_offline: bool, issuer_ok: bool, internet_ok: bool) -> Reach {
    if os_offline {
        Reach::Offline
    } else if issuer_ok {
        Reach::Reachable
    } else if internet_ok {
        Reach::Unreachable
    } else {
        Reach::Offline
    }
}

pub fn launch_trouble(launch: Option<Reach>) -> Option<Reach> {
    launch.filter(|r| *r != Reach::Reachable)
}

pub fn settle(launch: Option<Reach>, reach: Reach) -> Option<Reach> {
    match launch {
        None | Some(Reach::Reachable) => launch,
        Some(was) if was == reach => launch,
        Some(_) => Some(reach),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    Announced(Announcement),
    Unreachable,
    Offline,
}

pub fn decide_banner(announcement: Option<Announcement>, failures: u32, launch_trouble: Option<Reach>) -> Option<Banner> {
    if let Some(a) = announcement {
        return Some(Banner::Announced(a));
    }
    match launch_trouble {
        Some(Reach::Unreachable) => Some(Banner::Unreachable),
        Some(Reach::Offline) => Some(Banner::Offline),
        _ if failures >= FAILURES_BEFORE_BANNER => Some(Banner::Unreachable),
        _ => None,
    }
}

pub const GENERIC: Msg = msg("Can't reach Gryt accounts right now. Servers you're already in still work. You can't sign in or out until accounts are back.");
pub const OFFLINE: Msg = msg("You're offline, so Gryt couldn't check your account. It'll check again once you're back online.");
pub const STATUS_LINK: Msg = msg("Status page");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Warning,
    WarningCircle,
    Info,
    CheckCircle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Danger,
    Warning,
    Accent,
}

pub fn content(banner: &Banner) -> (&str, Glyph, Tone, bool) {
    match banner {
        Banner::Announced(a) => {
            let (glyph, tone) = match a.kind {
                Kind::Outage => (Glyph::Warning, Tone::Danger),
                Kind::Warning => (Glyph::WarningCircle, Tone::Warning),
                Kind::Information => (Glyph::Info, Tone::Accent),
                Kind::Operational => (Glyph::CheckCircle, Tone::Warning),
                Kind::None => (Glyph::Info, Tone::Warning),
            };
            (&a.message, glyph, tone, true)
        }
        Banner::Unreachable => (tr(GENERIC), Glyph::Warning, Tone::Warning, true),
        Banner::Offline => (tr(OFFLINE), Glyph::Info, Tone::Warning, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_newest_live_announcement_wins() {
        let raw = json!({ "announcements": [
            { "message": "old", "type": "warning", "timestamp": "2026-01-01" },
            { "message": "archived", "type": "outage", "timestamp": "2026-12-01", "archived": true },
            { "message": "all clear", "type": "operational", "timestamp": "2026-11-30" },
            { "message": "  new  ", "type": "mystery", "timestamp": "2026-11-01" },
            { "message": "", "type": "outage", "timestamp": "2026-11-02" },
        ]});
        let a = pick_announcement(&raw).unwrap();
        assert_eq!((a.message.as_str(), a.kind), ("new", Kind::None));
        assert_eq!(pick_announcement(&json!({})), None);
    }

    #[test]
    fn the_banner_follows_the_evidence() {
        assert_eq!(decide_banner(None, 1, None), None);
        assert_eq!(decide_banner(None, 2, None), Some(Banner::Unreachable));
        assert_eq!(decide_banner(None, 0, Some(Reach::Offline)), Some(Banner::Offline));
        assert_eq!(classify_reach(false, false, false), Reach::Offline);
        assert_eq!(classify_reach(false, false, true), Reach::Unreachable);
        assert!(!content(&Banner::Offline).3);
    }

    #[test]
    fn each_os_state_says_whether_the_machine_is_online() {
        assert_eq!([0, 10, 20, 30, 40, 50, 60, 70].map(nm_online), [true, false, false, false, true, true, true, true]);
        assert_eq!([0, 1, 2, 3, 0x10, 0x20, 0x40, 0x400].map(nlm_online), [false, false, false, false, true, true, true, true]);
        assert_eq!([0, 0x2, 0x6, 0x3].map(reachability_online), [false, true, false, true]);
    }

    #[test]
    fn launch_trouble_only_moves_toward_the_truth() {
        assert_eq!(settle(None, Reach::Unreachable), None);
        assert_eq!(settle(Some(Reach::Reachable), Reach::Unreachable), Some(Reach::Reachable));
        assert_eq!(settle(Some(Reach::Offline), Reach::Unreachable), Some(Reach::Unreachable));
        assert_eq!(launch_trouble(settle(Some(Reach::Unreachable), Reach::Reachable)), None);
        assert_eq!(launch_trouble(Some(Reach::Offline)), Some(Reach::Offline));
    }
}
