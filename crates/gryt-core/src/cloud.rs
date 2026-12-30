use crate::lang::{Msg, msg, tr};
use crate::trf;
use serde::Deserialize;

pub const CONSOLE: &str = "https://cloud.gryt.chat";

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Plan {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Storage {
    #[serde(default)]
    pub used: Option<u64>,
    #[serde(default)]
    pub limit: u64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Transfer {
    #[serde(default)]
    pub sent: Option<u64>,
    #[serde(default)]
    pub month: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub plan: Plan,
    #[serde(default)]
    pub cycle: String,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub failed_on: Option<i64>,
    pub storage: Storage,
    #[serde(default)]
    pub transfer: Transfer,
    #[serde(default)]
    pub manage: String,
}

pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub fn usage_url(host: &str) -> String {
    format!("{CONSOLE}/api/app/servers/{}/usage", encode(host))
}

pub fn usage_from(body: &[u8]) -> Option<Usage> {
    serde_json::from_slice(body).ok()
}

pub const SERVERS_SEEN: &str = "gryt:cloudServersSeen";

pub fn app_servers_url() -> String {
    format!("{CONSOLE}/api/app/servers")
}

// A host in seen was removed on purpose, so it isn't joined again.
pub fn to_join(body: &[u8], have: &[String], seen: &[String]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else { return Vec::new() };
    let hosts = v["servers"].as_array().into_iter().flatten().filter_map(|h| h.as_str()).map(crate::invites::normalize_host);
    let mut out: Vec<String> = Vec::new();
    for host in hosts {
        if !host.is_empty() && !have.contains(&host) && !seen.contains(&host) && !out.contains(&host) {
            out.push(host);
        }
    }
    out
}

pub const PLAN: Msg = msg("Plan");
pub const STORAGE: Msg = msg("Storage");
pub const TRANSFER: Msg = msg("Transfer this month");
pub const TRANSFER_NOTE: Msg = msg("What the server sent this month. It starts again at zero on the 1st.");
pub const MANAGE: Msg = msg("Manage in Gryt Cloud");
pub const NOT_COUNTED: Msg = msg("Not counted yet");

pub fn cycle_label(cycle: &str) -> &'static str {
    if cycle == "yearly" { tr("Billed yearly") } else { tr("Billed monthly") }
}

pub fn plan_chip(u: &Usage) -> String {
    trf!("{plan} plan", plan = u.plan.name)
}

pub fn manage_url(u: &Usage) -> String {
    format!("{CONSOLE}{}", u.manage)
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Status {
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub until: Option<String>,
    #[serde(default)]
    pub deleted_on: Option<String>,
}

pub fn is_cloud_host(host: &str) -> bool {
    host.to_ascii_lowercase().ends_with(".gryt.host")
}

pub fn status_url(host: &str) -> String {
    format!("{CONSOLE}/api/public/servers/{}", encode(&host.to_ascii_lowercase()))
}

pub fn deleted_on(status: u16, body: &[u8]) -> Option<String> {
    if status != 410 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    (v.get("error")?.as_str()? == "deleted").then(|| v.get("deleted_on")?.as_str().map(str::to_string)).flatten()
}

pub fn day(iso: &str) -> String {
    let mut parts = iso.splitn(3, '-').skip(1);
    let (Some(m), Some(d)) = (parts.next().and_then(|m| m.parse::<usize>().ok()), parts.next().and_then(|d| d.get(..2)?.parse::<i64>().ok())) else {
        return iso.to_string();
    };
    if !(1..=12).contains(&m) {
        return iso.to_string();
    }
    crate::lang::dates::Moment::day(0, m, d).show(crate::lang::tr("{day} {mon}"))
}

pub async fn fetch_status(host: &str) -> Option<Status> {
    if !is_cloud_host(host) {
        return None;
    }
    let r = crate::http::send("GET", &status_url(host), 16 * 1024, None, None).await.ok()?;
    ((200..300).contains(&r.status) || r.status == 404).then(|| serde_json::from_slice(&r.body).ok()).flatten()
}

pub fn status_line(s: Option<&Status>, fallback_name: &str) -> Option<String> {
    let s = s?;
    let name = s.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(fallback_name);
    let payment = s.reason.as_deref() == Some("payment");
    match s.state.as_str() {
        "deleted" => {
            let date = day(s.deleted_on.as_deref().unwrap_or_default());
            Some(if payment { trf!("{name} was closed. It was deleted on {date}.", name, date) } else { trf!("{name} was closed by its owner. It was deleted on {date}.", name, date) })
        }
        "paused" => Some(if payment { trf!("{name} is paused. Its plan wasn\u{2019}t renewed.", name) } else { trf!("{name} is paused. Its owner cancelled it.", name) }),
        "down" => Some(trf!("{name} is down on Gryt Cloud\u{2019}s side. It comes back by itself.", name)),
        _ => None,
    }
}

pub async fn status_line_for(host: &str) -> Option<String> {
    status_line(fetch_status(host).await.as_ref(), host)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Away {
    Gone { title: String, line: String },
    Paused { title: String, text: String },
    Down { title: String, text: String },
}

pub fn away(server: &str, status: Option<&Status>, gone_on: Option<&str>) -> Option<Away> {
    let gone = |on: &str, reason: Option<&str>| Away::Gone {
        title: if reason == Some("payment") { trf!("{server} was closed", server) } else { trf!("{server} was closed by its owner", server) },
        line: trf!("It was deleted on {date}, with its messages and files.", date = day(on)),
    };
    if let Some(s) = status.filter(|s| s.state == "deleted")
        && let Some(on) = &s.deleted_on
    {
        return Some(gone(on, s.reason.as_deref()));
    }
    if let Some(on) = gone_on {
        return Some(gone(on, None));
    }
    let s = status?;
    match s.state.as_str() {
        "paused" => {
            let why = if s.reason.as_deref() == Some("payment") { tr("Its plan wasn\u{2019}t renewed.") } else { tr("Its owner cancelled it.") };
            let until = s.until.as_deref().map(|u| trf!("They can still restore it until {date}, and then it\u{2019}s deleted.", date = day(u)));
            Some(Away::Paused { title: trf!("{server} is paused", server), text: [why].into_iter().chain(until.as_deref()).collect::<Vec<_>>().join(" ") })
        }
        "down" => Some(Away::Down {
            title: trf!("{server} is down", server),
            text: tr("The Gryt Cloud machine it runs on stopped answering. That\u{2019}s on our side, and nothing you did. It comes back by itself.").into(),
        }),
        _ => None,
    }
}

pub const STATUS_PAGE: &str = "https://status.gryt.chat";
pub const LEAVE: Msg = msg("Leave server");
pub const START_NEW: Msg = msg("Start a new server");

pub fn welcome_key(host: &str) -> String {
    format!("gryt:cloud-welcome:{host}")
}

pub const WELCOME_TITLE: Msg = msg("Welcome to your brand new server! \u{1f389}");
pub const WELCOME_INVITE: Msg = msg("Invite your friends");
pub const WELCOME_COPY: Msg = msg("Copy invite");
pub const WELCOME_COPIED: Msg = msg("Copied");
pub const WELCOME_SETTINGS: Msg = msg("Server settings");
pub const WELCOME_SETTINGS_LINE: Msg = msg("Channels, roles, members");

pub fn welcome_line(server: &str) -> String {
    trf!("{server} is yours. Here\u{2019}s where to start.", server)
}

pub fn server_url(host: &str) -> String {
    format!("{CONSOLE}/servers/{}", encode(host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_usage_and_builds_urls() {
        let u = usage_from(br#"{"plan":{"id":"p","name":"Small"},"cycle":"yearly","amount":4,"failedOn":null,"storage":{"used":null,"limit":5368709120},"transfer":{"sent":1024,"month":"2026-11"},"manage":"/servers/a"}"#).unwrap();
        assert_eq!((u.plan.name.as_str(), u.storage.used, u.transfer.sent), ("Small", None, Some(1024)));
        assert_eq!(cycle_label(&u.cycle), "Billed yearly");
        assert_eq!(plan_chip(&u), "Small plan");
        assert_eq!(manage_url(&u), "https://cloud.gryt.chat/servers/a");
        assert_eq!(usage_url("a.gryt.host:443"), "https://cloud.gryt.chat/api/app/servers/a.gryt.host%3A443/usage");
        assert!(usage_from(br#"{"plan":{"id":"p","name":"S"}}"#).is_none());
    }

    #[test]
    fn a_status_line_for_the_join_dialog() {
        let s = |state: &str, reason: Option<&str>| Status { state: state.into(), reason: reason.map(str::to_string), deleted_on: Some("2026-12-03".into()), ..Default::default() };
        assert_eq!(status_line(Some(&s("deleted", Some("payment"))), "h.gryt.host").as_deref(), Some("h.gryt.host was closed. It was deleted on 3 Dec."));
        assert_eq!(status_line(Some(&Status { name: Some("Home".into()), ..s("deleted", None) }), "h").as_deref(), Some("Home was closed by its owner. It was deleted on 3 Dec."));
        assert_eq!(status_line(Some(&s("paused", None)), "h").as_deref(), Some("h is paused. Its owner cancelled it."));
        assert_eq!(status_line(Some(&s("paused", Some("payment"))), "h").as_deref(), Some("h is paused. Its plan wasn\u{2019}t renewed."));
        assert_eq!(status_line(Some(&s("down", None)), "h").as_deref(), Some("h is down on Gryt Cloud\u{2019}s side. It comes back by itself."));
        assert_eq!(status_line(Some(&s("live", None)), "h"), None);
        assert_eq!(status_line(None, "h"), None);
    }

    #[test]
    fn away_follows_the_unreachable_order() {
        assert!(is_cloud_host("Home.GRYT.host") && !is_cloud_host("chat.example.com"));
        assert_eq!(day("2026-12-03"), "3 Dec");
        assert_eq!(deleted_on(410, br#"{"error":"deleted","deleted_on":"2026-12-03"}"#).as_deref(), Some("2026-12-03"));
        assert_eq!(deleted_on(404, br#"{"error":"deleted","deleted_on":"2026-12-03"}"#), None);
        let s = Status { state: "deleted".into(), reason: Some("payment".into()), deleted_on: Some("2026-12-03".into()), ..Default::default() };
        assert_eq!(away("Home", Some(&s), None), Some(Away::Gone { title: "Home was closed".into(), line: "It was deleted on 3 Dec, with its messages and files.".into() }));
        assert!(matches!(away("Home", None, Some("2026-12-03")), Some(Away::Gone { title, .. }) if title == "Home was closed by its owner"));
        let p = Status { state: "paused".into(), until: Some("2027-01-02".into()), ..Default::default() };
        assert!(matches!(away("Home", Some(&p), None), Some(Away::Paused { text, .. }) if text == "Its owner cancelled it. They can still restore it until 2 Jan, and then it\u{2019}s deleted."));
        assert!(matches!(away("Home", Some(&Status { state: "down".into(), ..Default::default() }), None), Some(Away::Down { .. })));
        assert_eq!(away("Home", Some(&Status { state: "live".into(), ..Default::default() }), None), None);
    }

    #[test]
    fn joins_only_cloud_servers_this_device_never_had() {
        let s = |v: &[&str]| v.iter().map(|h| h.to_string()).collect::<Vec<_>>();
        let body = br#"{"servers":["a.gryt.host","https://b.gryt.host/","c.gryt.host","a.gryt.host",7,""]}"#;
        assert_eq!(to_join(body, &s(&["a.gryt.host"]), &s(&["c.gryt.host"])), s(&["b.gryt.host"]));
        assert!(to_join(b"nope", &[], &[]).is_empty() && to_join(br#"{"servers":"x"}"#, &[], &[]).is_empty());
    }
}
