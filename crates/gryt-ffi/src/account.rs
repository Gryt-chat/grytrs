use std::sync::{Arc, Mutex};

use gryt_core::oidc::Pkce;
use gryt_session::account::{self, Where};
use gryt_session::storage::{seed_or_create, Storage};
use serde_json::{json, Value};

use crate::{push, Events, HostStorage};

static PENDING: Mutex<Option<(Pkce, Where)>> = Mutex::new(None);

pub fn device_type(platform: &str) -> &str {
    match platform {
        "ios" => "iPhone",
        "android" => "Android phone",
        other => other,
    }
}

fn error(message: impl Into<String>) -> Option<Value> {
    Some(json!({ "type": "error", "message": message.into() }))
}

fn run(name: &str, job: impl std::future::Future<Output = ()> + Send + 'static) {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                rt.block_on(job);
            }
        })
        .expect("account thread");
}

pub fn handle(command: &Value, storage: Option<Arc<HostStorage>>, events: &Events) -> Option<Value> {
    let Some(store) = storage else { return error("that needs a session with storage") };
    let text = |key: &str| command.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
    match command["type"].as_str() {
        Some("account") => Some(account::status(&*store)),
        Some("account_sign_in") => {
            let mut at = Where::new(text("device").unwrap_or("Phone"), device_type(text("platform").unwrap_or_default()));
            if let (Some(issuer), Some(service)) = (text("issuer"), text("identity_service")) {
                (at.issuer, at.identity_service) = (issuer.into(), service.into());
            }
            let (url, pkce) = account::sign_in_url(&at, command["register"] == true);
            *PENDING.lock().expect("pending sign-in") = Some((pkce, at));
            Some(json!({ "type": "account_sign_in", "url": url }))
        }
        Some("account_callback") => {
            let Some(query) = text("url").map(|u| u.split_once('?').map_or("", |(_, q)| q).to_string()) else { return error("account_callback needs the url") };
            let Some((pkce, at)) = PENDING.lock().expect("pending sign-in").take() else { return error("No sign-in was waiting for this.") };
            let events = events.clone();
            run("account-sign-in", async move {
                let signed_in = async {
                    let tokens = account::exchange(&at, &query, &pkce).await?;
                    let seed = seed_or_create(&*store)?.bytes;
                    account::save(&*store, Some(&account::certify(at, tokens, &seed).await?))?;
                    gryt_session::mls_dm::note_account_sign_in(&*store, gryt_core::pairing_relay::now_ms())
                };
                match signed_in.await {
                    Ok(()) => push(&events, account::status(&*store)),
                    Err(message) => push(&events, json!({ "type": "account", "signed_in": false, "error": message })),
                }
            });
            None
        }
        Some("account_sign_out") => {
            let events = events.clone();
            run("account-sign-out", async move {
                let _ = account::sign_out(&*store).await;
                push(&events, account::status(&*store));
            });
            None
        }
        _ => None,
    }
}

pub fn adopt(store: &dyn Storage, tokens: &gryt_core::pairing_new_device::Tokens, from: Option<&gryt_core::pairing_envelope::Account>, device: &str, platform: &str) -> Result<(), String> {
    let refresh_token = tokens.refresh_token.clone().ok_or("The sign-in gave no refresh token.")?;
    let expires_at_ms = gryt_core::pairing_relay::now_ms() + (tokens.expires_in.unwrap_or(300.0) * 1000.0) as i64;
    let tokens = gryt_core::oidc::Tokens { access_token: tokens.access_token.clone(), refresh_token, id_token: tokens.id_token.clone(), expires_at_ms };
    let mut at = Where::new(device, device_type(platform));
    if let Some(a) = from {
        (at.issuer, at.identity_service) = (a.issuer.clone(), a.identity_url.clone());
    }
    let seed = seed_or_create(store)?.bytes;
    // The pairing callback already runs inside a runtime, so the certificate request gets a thread of its own.
    let certified = std::thread::scope(|s| {
        s.spawn(|| tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(account::certify(at, tokens, &seed)))
            .join()
            .map_err(|_| "the certificate request crashed".to_string())?
    })?;
    account::save(store, Some(&certified))?;
    gryt_session::mls_dm::note_account_sign_in(store, gryt_core::pairing_relay::now_ms())
}
