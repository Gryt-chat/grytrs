//! `lib/cloud.ts` and `useCloudUsage.ts`: what Gryt Cloud says about a server
//! the signed-in account owns there.

use serde::Deserialize;

/// `CLOUD_CONSOLE_URL`.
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

/// `CloudUsage`.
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

/// `encodeURIComponent`.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub fn usage_url(host: &str) -> String {
    format!("{CONSOLE}/api/app/servers/{}/usage", encode(host))
}

/// Anything short of a plan and storage is no answer.
pub fn usage_from(body: &[u8]) -> Option<Usage> {
    serde_json::from_slice(body).ok()
}

pub const PLAN: &str = "Plan";
pub const STORAGE: &str = "Storage";
pub const TRANSFER: &str = "Transfer this month";
pub const TRANSFER_NOTE: &str = "What the server sent this month. It starts again at zero on the 1st.";
pub const MANAGE: &str = "Manage in Gryt Cloud";
pub const NOT_COUNTED: &str = "Not counted yet";

pub fn cycle_label(cycle: &str) -> &'static str {
    if cycle == "yearly" { "Billed yearly" } else { "Billed monthly" }
}

pub fn plan_chip(u: &Usage) -> String {
    format!("{} plan", u.plan.name)
}

pub fn manage_url(u: &Usage) -> String {
    format!("{CONSOLE}{}", u.manage)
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
}
