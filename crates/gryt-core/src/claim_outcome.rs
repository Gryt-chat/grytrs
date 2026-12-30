use crate::lang::tr;
use std::collections::HashMap;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Success,
    Info,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toast {
    pub tone: Tone,
    pub message: &'static str,
}

pub fn claim_outcome_toast(outcome: &Value) -> Option<Toast> {
    let (tone, message) = match outcome.as_str()? {
        "carried" => (Tone::Success, tr("Moved the guest to your account.")),
        "merged" => (Tone::Success, tr("Moved your guest messages to your account. Your account keeps its name, picture and roles.")),
        "no_prior_membership" => (Tone::Info, tr("This server doesn't have a guest from this device, so nothing moved.")),
        "failed" => (Tone::Error, tr("The server couldn't move the guest to your account.")),
        _ => return None,
    };
    Some(Toast { tone, message })
}

pub fn guest_is_gone(outcome: &Value) -> bool {
    matches!(outcome.as_str(), Some("carried" | "merged" | "no_prior_membership"))
}

pub const CLAIM_OUTCOME_WAIT_MS: i64 = 20_000;

#[derive(Debug, Clone, Default)]
pub struct ClaimWaits(HashMap<String, i64>);

impl ClaimWaits {
    pub fn expect(&mut self, host: &str, now: i64) {
        self.0.insert(host.to_string(), now + CLAIM_OUTCOME_WAIT_MS);
    }

    pub fn take(&mut self, host: &str, now: i64) -> bool {
        self.0.remove(host).is_some_and(|until| now <= until)
    }
}
