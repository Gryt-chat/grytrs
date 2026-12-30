use gryt_core::lang::tr;
use std::sync::{Arc, Mutex};

use gryt_core::account_cert;
use gryt_core::identity::Identity;
use gryt_core::key_book;
use gryt_core::oidc::{self, Tokens};
use gryt_core::pairing as p;
use serde_json::Value;

use crate::{local_store, toasts, Client, Shared};

const WORDS_UNSAVED: &str = "gryt_words_unsaved";
const REMIND_AFTER: &str = "gryt_words_remind_after";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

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

pub fn sealed_name(seed: &[u8; 32]) -> String {
    gryt_core::device_name::seal(seed, &crate::mls_desktop::device_name())
}

#[track_caller]
fn toast(shared: &Arc<Mutex<Shared>>, text: &str, tone: toasts::Tone) {
    let mut st = shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("account-key", text, tone, crate::now_ms()));
    drop(st);
    crate::wake();
}

fn kept_key(shared: &Arc<Mutex<Shared>>) {
    let mut st = shared.lock().expect("ui state");
    toasts::push(
        &mut st,
        toasts::Toast {
            id: "kept-account-key".into(),
            text: format!("{}\n{}", tr(p::KEPT_TITLE), tr(p::KEPT_BODY)),
            action: Some((tr(p::KEPT_APPROVE).into(), toasts::Action::YourDevices)),
            until: i64::MAX,
            tone: toasts::Tone::Plain,
            stacked: true,
            close: true,
            second: None,
            place: None,
            icon: None,
        },
    );
    drop(st);
    crate::wake();
}

fn watch_key_book(shared: &Arc<Mutex<Shared>>, seed: &[u8; 32]) {
    let mut sub = crate::account::stored().map(|s| s.certificate.sub);
    for _ in 0..30 {
        if sub.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        sub = crate::account::stored().map(|s| s.certificate.sub);
    }
    let Some(sub) = sub else { return };
    let url = key_book::book_url(&crate::account::identity_service(), &sub);
    let book = crate::account::block_on(gryt_core::http::get(&url, 256 * 1024)).ok().filter(|r| (200..300).contains(&r.status)).and_then(|r| key_book::read_book(&r.body));
    let mine = gryt_core::seed::local_identity(seed, account_cert::PROOF_SCOPE).ok().map(|k| k.public_jwk().thumbprint());
    let (Some(book), Some(mine)) = (book, mine) else { return };
    let store = key_book::seen_key(&sub);
    let Some(look) = key_book::look(&book, &mine, local_store::get_item(&store).as_deref()) else { return };
    local_store::set_item(&store, look.store);
    if let Some(day) = look.day.filter(|d| !d.is_empty()) {
        shared.lock().expect("ui state").pairing.new_key = Some(day);
        crate::wake();
    }
}

fn call_signed_in(path: &str, seed: &[u8; 32]) -> Option<Value> {
    call(path, &crate::account::block_on(crate::account::fresh_tokens())?, seed)
}

pub fn at_launch(shared: Arc<Mutex<Shared>>) {
    let snoozed = local_store::get_item(REMIND_AFTER).and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t > crate::now_ms());
    if words_need_saving() && !snoozed {
        shared.lock().expect("ui state").save_words = Some(None);
    }
    std::thread::spawn(move || {
        let Ok(seed) = crate::seed_store::seed() else { return };
        std::thread::spawn({
            let shared = shared.clone();
            move || watch_key_book(&shared, &seed)
        });
        let Some(s) = call_signed_in("status", &seed) else { return };
        if s["known"] == true && s["resetIsYours"] != true {
            if let Some(at) = s["resetAt"].as_i64() {
                shared.lock().expect("ui state").pairing.warning = Some(at);
                crate::wake();
            }
        }
        if s["known"] == true && s["multi"] == true && call_signed_in("claim", &seed).is_some_and(|r| r["result"] == "kept") {
            kept_key(&shared);
        }
        if s["known"] != true {
            crate::account::recertify(&shared);
        }
    });
}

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

pub fn show_words(c: &mut Client) {
    let words = crate::seed_store::seed().and_then(|s| gryt_core::seed::seed_to_words(&s));
    let mut st = c.shared.lock().expect("ui state");
    match words {
        Ok(w) => st.save_words = Some(Some(w)),
        Err(e) => toasts::push(&mut st, toasts::line("account-key", e, toasts::Tone::Bad, crate::now_ms())),
    }
}

pub fn words_saved(c: &mut Client) {
    set_words_unsaved(false);
    c.shared.lock().expect("ui state").save_words = None;
}

pub fn remind_later(c: &mut Client) {
    local_store::set_item(REMIND_AFTER, (crate::now_ms() + DAY_MS).to_string());
    c.shared.lock().expect("ui state").save_words = None;
}

pub fn reset(c: &mut Client) {
    let shared = c.shared.clone();
    if crate::account::pending().is_none() {
        return toast(&shared, tr(p::TRY_AGAIN), toasts::Tone::Bad);
    }
    std::thread::spawn(move || {
        let tokens = match crate::account::fresh_pending() {
            Ok(t) => t,
            Err(e) => return toast(&shared, &e, toasts::Tone::Bad),
        };
        let at = crate::seed_store::seed().ok().and_then(|seed| call("reset", &tokens, &seed)).and_then(|r| r["at"].as_i64());
        match at {
            Some(at) => {
                shared.lock().expect("ui state").pairing.sign_in = Some(Some(at));
                crate::wake();
            }
            None => toast(&shared, tr(p::TRY_AGAIN), toasts::Tone::Bad),
        }
    });
}

pub fn stop(c: &mut Client) {
    let shared = c.shared.clone();
    if crate::account::stored().is_none() {
        return;
    }
    std::thread::spawn(move || {
        let ok = crate::seed_store::seed().ok().and_then(|seed| call_signed_in("reset/cancel", &seed)).is_some_and(|r| r["ok"] == true);
        if ok {
            shared.lock().expect("ui state").pairing.warning = None;
            toast(&shared, tr(p::WARNING_STOPPED), toasts::Tone::Good);
        } else {
            toast(&shared, tr(p::TRY_AGAIN), toasts::Tone::Bad);
        }
    });
}

pub fn restore(c: &mut Client, typed: &str) {
    let shared = c.shared.clone();
    if typed.trim().is_empty() {
        return toast(&shared, tr("Type your 24 words first."), toasts::Tone::Bad);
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
