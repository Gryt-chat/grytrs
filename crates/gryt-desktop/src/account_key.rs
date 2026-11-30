//! `accountKeyCall` and what `SignInApproval` and `SaveWordsDialog` do with it: a reset when every
//! device is lost, stopping somebody else's, restoring with the 24 words, and the reminder to save them.

use std::sync::{Arc, Mutex};

use gryt_core::account_cert;
use gryt_core::identity::Identity;
use gryt_core::oidc::{self, Tokens};
use gryt_core::pairing as p;
use serde_json::Value;

use crate::{local_store, toasts, Client, Shared};

const WORDS_UNSAVED: &str = "gryt_words_unsaved";
const REMIND_AFTER: &str = "gryt_words_remind_after";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// `POST /api/v1/account-key/<path>` with a fresh key's JWK and the seed's proof for it. The
/// service reads only the seed key from the proof, so the JWK needn't be the stored one.
fn call(path: &str, tokens: &Tokens, seed: &[u8; 32]) -> Option<Value> {
    let sub = oidc::claims(&tokens.access_token)?["sub"].as_str()?.to_string();
    let proof_key = gryt_core::seed::local_identity(seed, account_cert::PROOF_SCOPE).ok()?;
    let jwk = Identity::generate();
    let proof = account_cert::proof(&proof_key, &sub, jwk.public_jwk(), crate::now_ms() / 1000);
    let body = account_cert::account_key_body(jwk.public_jwk(), &proof, &sealed_name(seed)).to_string();
    let url = account_cert::account_key_url(&crate::account::identity_service(), path);
    let sent = gryt_core::http::Body::json(body.as_bytes());
    let r = crate::account::block_on(gryt_core::http::send("POST", &url, 64 * 1024, Some(&tokens.access_token), Some(&sent))).ok()?;
    (200..300).contains(&r.status).then(|| serde_json::from_slice(&r.body).ok()).flatten()
}

/// `sealedName`: what this device is called, for your other devices' list of keys.
pub fn sealed_name(seed: &[u8; 32]) -> String {
    gryt_core::device_name::seal(seed, &crate::mls_desktop::device_name())
}

fn toast(shared: &Arc<Mutex<Shared>>, text: &str, tone: toasts::Tone) {
    let mut st = shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("account-key", text, tone, crate::now_ms()));
    drop(st);
    crate::wake();
}

/// `showKeptKey`: once, on the device that kept the account key. It stays until it's closed.
fn kept_key(shared: &Arc<Mutex<Shared>>) {
    let mut st = shared.lock().expect("ui state");
    toasts::push(
        &mut st,
        toasts::Toast {
            id: "kept-account-key".into(),
            text: format!("{}\n{}", p::KEPT_TITLE, p::KEPT_BODY),
            action: Some((p::KEPT_APPROVE.into(), toasts::Action::YourDevices)),
            until: i64::MAX,
            tone: toasts::Tone::Plain,
            stacked: true,
            close: true,
            second: None,
        },
    );
    drop(st);
    crate::wake();
}

/// Signed in, at launch: somebody else's reset under way, the one-time claim for an account with
/// several keys, a key the service no longer knows, and the words reminder.
pub fn at_launch(shared: Arc<Mutex<Shared>>, tokens: Tokens) {
    let snoozed = local_store::get_item(REMIND_AFTER).and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > crate::now_ms());
    if words_need_saving() && !snoozed {
        shared.lock().expect("ui state").save_words = Some(None);
    }
    std::thread::spawn(move || {
        let Ok(seed) = crate::seed_store::seed() else { return };
        let Some(s) = call("status", &tokens, &seed) else { return };
        if s["known"] == true && s["resetIsYours"] != true {
            if let Some(at) = s["resetAt"].as_i64() {
                shared.lock().expect("ui state").pairing.warning = Some(at);
                crate::wake();
            }
        }
        // One key per account: the first device of a several-key account to get here keeps its key.
        if s["known"] == true && s["multi"] == true && call("claim", &tokens, &seed).is_some_and(|r| r["result"] == "kept") {
            kept_key(&shared);
        }
        if s["known"] != true {
            crate::account::recertify(&shared);
        }
    });
}

/// Set when this device made a brand-new seed, cleared once the words are saved or came from elsewhere.
pub fn set_words_unsaved(unsaved: bool) {
    if unsaved {
        local_store::set_item(WORDS_UNSAVED, "1".into());
    } else {
        local_store::remove_item(WORDS_UNSAVED);
    }
}

fn words_need_saving() -> bool {
    local_store::get_item(WORDS_UNSAVED).as_deref() == Some("1")
}

/// `SaveWordsDialog`'s Save my 24 words.
pub fn show_words(c: &mut Client) {
    let words = crate::seed_store::seed().and_then(|s| gryt_core::seed::seed_to_words(&s));
    let mut st = c.shared.lock().expect("ui state");
    match words {
        Ok(w) => st.save_words = Some(Some(w)),
        Err(e) => toasts::push(&mut st, toasts::line("account-key", e, toasts::Tone::Bad, crate::now_ms())),
    }
}

/// I've saved them.
pub fn words_saved(c: &mut Client) {
    set_words_unsaved(false);
    c.shared.lock().expect("ui state").save_words = None;
}

/// Remind me tomorrow, and closing the dialog any other way.
pub fn remind_later(c: &mut Client) {
    local_store::set_item(REMIND_AFTER, (crate::now_ms() + DAY_MS).to_string());
    c.shared.lock().expect("ui state").save_words = None;
}

/// I've lost every device: the 30-day reset, for the sign-in still waiting for approval.
pub fn reset(c: &mut Client) {
    let shared = c.shared.clone();
    let Some((tokens, _)) = crate::account::pending() else { return toast(&shared, p::TRY_AGAIN, toasts::Tone::Bad) };
    std::thread::spawn(move || {
        let at = crate::seed_store::seed().ok().and_then(|seed| call("reset", &tokens, &seed)).and_then(|r| r["at"].as_i64());
        match at {
            Some(at) => {
                shared.lock().expect("ui state").pairing.sign_in = Some(Some(at));
                crate::wake();
            }
            None => toast(&shared, p::TRY_AGAIN, toasts::Tone::Bad),
        }
    });
}

/// It wasn't me, stop it.
pub fn stop(c: &mut Client) {
    let shared = c.shared.clone();
    let Some(tokens) = crate::account::stored().map(|s| s.tokens) else { return };
    std::thread::spawn(move || {
        let ok = crate::seed_store::seed().ok().and_then(|seed| call("reset/cancel", &tokens, &seed)).is_some_and(|r| r["ok"] == true);
        if ok {
            shared.lock().expect("ui state").pairing.warning = None;
            toast(&shared, p::WARNING_STOPPED, toasts::Tone::Good);
        } else {
            toast(&shared, p::TRY_AGAIN, toasts::Tone::Bad);
        }
    });
}

/// Use these words: the words' seed in place of this one, the waiting sign-in certified under it,
/// and a fresh start, as Gryt reloads.
pub fn restore(c: &mut Client, typed: &str) {
    let shared = c.shared.clone();
    if typed.trim().is_empty() {
        return toast(&shared, "Type your 24 words first.", toasts::Tone::Bad);
    }
    let seed = match gryt_core::seed::words_to_seed(typed) {
        Ok(s) => s,
        Err(e) => return toast(&shared, &e, toasts::Tone::Bad),
    };
    std::thread::spawn(move || match crate::recovery_key::become_seed(&seed).and_then(|()| crate::account::finish_pending(&seed)) {
        Ok(()) => crate::crash::relaunch(),
        Err(e) => toast(&shared, &e, toasts::Tone::Bad),
    });
}
