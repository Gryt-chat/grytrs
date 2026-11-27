//! `useIdentityClaim`: moving this device's guest on one server onto the signed-in account, or
//! keeping them apart. The guest history and the answers sit in local storage as Gryt keeps them.

use std::collections::HashSet;
use std::sync::Mutex;

use gryt_core::claim_outcome::{self as co, ClaimWaits};
use gryt_core::guest_claims::{self as gc, Decision};

use crate::{local_store, toasts, Client, Shared};

/// Scopes waved off with Ask me later since launch. Deliberately not kept.
static POSTPONED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static WAITS: Mutex<Option<ClaimWaits>> = Mutex::new(None);

/// `identityScopeFor`.
pub fn scope_for(host: &str) -> String {
    let origin = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).origin_key_id(host);
    gryt_core::seed::identity_scope_for(host, origin.as_deref())
}

fn history() -> Option<String> {
    local_store::get_item(gc::HISTORY_KEY)
}

fn claims() -> Option<String> {
    local_store::get_item(gc::CLAIMS_KEY)
}

fn signed_in() -> bool {
    crate::account::stored().is_some()
}

/// Whether this connection's challenge signs the link proof.
pub fn signs_link(host: &str) -> bool {
    gc::signs_link(claims().as_deref(), history().as_deref(), &scope_for(host))
}

/// `canClaim`, for the rail's "I've used this server before".
pub fn can_claim(host: &str) -> bool {
    signed_in() && gc::can_claim(claims().as_deref(), &scope_for(host))
}

/// On every join: the guest visit, what the server did with a yes, and whether to ask.
pub fn joined(st: &mut Shared, s: &gryt_core::session::Session) {
    let (host, scope, now) = (st.host.clone(), s.identity_scope(), crate::now_ms());
    if s.answered_as_guest() {
        local_store::set_item(gc::HISTORY_KEY, gc::remember(history().as_deref(), &scope, now));
    }
    let outcome = s.identity_claim().cloned().unwrap_or_default();
    // No guest left there now, so stop offering to move one. Sign-out clears the answers, not this.
    if co::guest_is_gone(&outcome) {
        if let Some(h) = gc::forget(history().as_deref(), &scope) {
            local_store::set_item(gc::HISTORY_KEY, h);
        }
    }
    let expected = WAITS.lock().unwrap().get_or_insert_with(Default::default).take(&host, now);
    if let Some(t) = co::claim_outcome_toast(&outcome).filter(|_| expected) {
        let (tone, ms) = match t.tone {
            co::Tone::Success => (toasts::Tone::Good, 6000),
            co::Tone::Error => (toasts::Tone::Bad, 8000),
            co::Tone::Info => (toasts::Tone::Plain, 6000),
        };
        let mut toast = toasts::line("identity-claim", t.message, tone, now);
        toast.until = now + ms;
        toasts::push(st, toast);
    }
    offer(st);
}

/// `IdentityClaimPrompt`'s question for this server: asked before the join too, since an
/// account the server won't let in without the guest is the case that most needs it.
pub fn offer(st: &mut Shared) {
    let scope = scope_for(&st.host);
    let postponed = POSTPONED.lock().unwrap().as_ref().is_some_and(|p| p.contains(&scope));
    st.claim_ask = match gc::should_ask(claims().as_deref(), history().as_deref(), &scope) {
        Some(last_used) if signed_in() && !postponed => Some((if st.server.is_empty() { st.host.clone() } else { st.server.clone() }, last_used)),
        _ => None,
    };
}

/// Dismissing is "not now": nothing is stored, and it's offered again next launch.
pub fn postpone(c: &mut Client) {
    let mut st = c.shared.lock().expect("ui state");
    st.claim_ask = None;
    POSTPONED.lock().unwrap().get_or_insert_with(Default::default).insert(scope_for(&st.host));
}

/// `claim` and `decline`. Either way the server is joined again, as the account.
pub fn answer(c: &mut Client, host: &str, d: Decision) {
    let scope = scope_for(host);
    local_store::set_item(gc::CLAIMS_KEY, gc::set_decision(claims().as_deref(), &scope, d));
    if d == Decision::Yes {
        WAITS.lock().unwrap().get_or_insert_with(Default::default).expect(host, crate::now_ms());
    }
    let Some(server) = c.servers.iter().find(|s| s.host == host) else { return };
    let mut st = server.shared.lock().expect("ui state");
    st.claim_ask = None;
    // A refused join keeps its socket, and one waiting to retry reads the Close on its next try.
    st.rejoin = true;
    let _ = server.commands.send(gryt_core::session::Command::Close);
    if let Some(nudge) = st.retry_now.clone() {
        nudge.notify_one();
    }
}

/// `clearClaimDecisions`, on sign-out: the next account is asked for itself.
pub fn clear_decisions() {
    local_store::remove_item(gc::CLAIMS_KEY);
}
