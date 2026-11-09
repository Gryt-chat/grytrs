//! The client's `sessionRecovery.ts`: what to do when a server says the session
//! is over. Recovering after a deliberate sign-out would sign somebody back in
//! on the device they left.

const DELIBERATE: [&str; 2] = ["signed_out_elsewhere", "user_token_version_mismatch"];

pub const FIRST_RETRY_MS: u64 = 1_000;
pub const MAX_RETRY_MS: u64 = 30_000;
pub const MAX_RETRIES: u32 = 5;
/// This long without a revocation and the next one gets a fresh budget.
pub const QUIET_PERIOD_MS: i64 = 120_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecoveryState {
    pub retries: u32,
    pub last_retry_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Deliberate,
    OutOfRetries,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryPlan {
    Retry { delay_ms: u64, retry: u32 },
    Stop(Stop),
}

pub fn idle_recovery() -> RecoveryState {
    RecoveryState::default()
}

pub fn is_deliberate_revocation(reason: Option<&str>) -> bool {
    reason.is_some_and(|r| DELIBERATE.contains(&r))
}

/// `planRecovery`: one `token:revoked` judged against the last, given the clock.
pub fn plan_recovery(state: RecoveryState, reason: Option<&str>, now: i64) -> (RecoveryPlan, RecoveryState) {
    if is_deliberate_revocation(reason) {
        return (RecoveryPlan::Stop(Stop::Deliberate), idle_recovery());
    }
    let spent = if now - state.last_retry_at >= QUIET_PERIOD_MS { 0 } else { state.retries };
    if spent >= MAX_RETRIES {
        // Left alone, so a server shoving over and over can't hold the budget shut.
        return (RecoveryPlan::Stop(Stop::OutOfRetries), state);
    }
    let retry = spent + 1;
    let delay_ms = (FIRST_RETRY_MS << spent).min(MAX_RETRY_MS);
    (RecoveryPlan::Retry { delay_ms, retry }, RecoveryState { retries: retry, last_retry_at: now })
}
