//! `lib/identityClaimOutcome.ts`: what the server did with a yes to moving this
//! device's guest onto the account, from `identityClaim` on `server:joined`.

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

/// `claimOutcomeToast`. A server too old to say sends nothing, and gets no toast.
pub fn claim_outcome_toast(outcome: &Value) -> Option<Toast> {
    let (tone, message) = match outcome.as_str()? {
        "carried" => (Tone::Success, "Moved the guest to your account."),
        "merged" => (Tone::Success, "Moved your guest messages to your account. Your account keeps its name, picture and roles."),
        "no_prior_membership" => (Tone::Info, "This server doesn't have a guest from this device, so nothing moved."),
        "failed" => (Tone::Error, "The server couldn't move the guest to your account."),
        _ => return None,
    };
    Some(Toast { tone, message })
}

/// `guestIsGone`: after this answer the server has no guest from this device.
pub fn guest_is_gone(outcome: &Value) -> bool {
    matches!(outcome.as_str(), Some("carried" | "merged" | "no_prior_membership"))
}

/// A join answers well inside this, so a later one isn't the answer to this yes.
pub const CLAIM_OUTCOME_WAIT_MS: i64 = 20_000;

/// `expectClaimOutcome` and `takeClaimOutcome`. Every rejoin reports the stored yes
/// again, so only the one right after the click gets a toast.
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
