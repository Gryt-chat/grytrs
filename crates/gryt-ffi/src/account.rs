use gryt_core::lang::tr;
use gryt_core::trf;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gryt_core::oidc::Pkce;
use gryt_core::session::Command;
use gryt_session::account::{self, Where};
use gryt_session::storage::{seed_or_create, Storage};
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::{push, Events, HostStorage};

static PENDING: PerAccount<Mutex<Option<(Pkce, Where, Option<PathBuf>)>>> = PerAccount::new();
static SHOWN: PerAccount<Mutex<gryt_core::approve_ticket::Shown>> = PerAccount::new();

// Another device of this account asks to be approved; shown only once the ticket checks out, as on the desktop.
pub fn asked(store: Arc<HostStorage>, events: &Events, ask_id: String, ticket: String) {
    use gryt_core::approve_ticket as at;
    let events = events.clone();
    run("approve-ask", move || async move {
        let Some(a) = account::load(&*store) else { return };
        let Ok(r) = gryt_core::http::get(&at::jwks_url(&a.at.identity_service), 64 * 1024).await else { return };
        if !(200..300).contains(&r.status) {
            return;
        }
        let keys = at::keys_from(&r.body);
        let device = at::check(&ticket, &a.certificate.sub, gryt_core::pairing_relay::now_ms(), &keys, &mut SHOWN.get().lock().expect("shown"));
        let Some(device) = device else { return };
        let ask = json!({ "type": "approve_ask", "ask_id": ask_id, "title": at::prompt_title(&device), "body": tr(at::PROMPT_BODY), "approve": tr(at::APPROVE), "not_me": tr(at::NOT_ME), "not_me_title": tr(at::NOT_ME_TITLE), "not_me_body": tr(at::NOT_ME_BODY) });
        push(&events, ask);
    });
}

static SESSIONS: PerAccount<Mutex<Vec<UnboundedSender<Command>>>> = PerAccount::new();

pub fn listen(commands: UnboundedSender<Command>) {
    SESSIONS.get().lock().expect("sessions").push(commands);
}

// As the desktop does: every connected server relays the ask to the account's signed-in devices.
async fn certify(at: Where, tokens: gryt_core::oidc::Tokens, seed: &[u8; 32]) -> Result<account::Account, String> {
    account::certify_or_ticket(at, tokens, seed).await.map_err(|(message, ticket)| {
        if let Some(ticket) = ticket {
            SESSIONS.get().lock().expect("sessions").retain(|s| s.send(Command::ApproveAsk(ticket.clone())).is_ok());
        }
        message
    })
}

pub fn device_type(platform: &str) -> &str {
    match platform {
        "ios" => "iPhone",
        "android" => tr("Android phone"),
        other => other,
    }
}

fn error(message: impl Into<String>) -> Option<Value> {
    Some(json!({ "type": "error", "message": message.into() }))
}

// The job is made and boxed on the new thread: these futures run to hundreds of KB, and the caller may be a 512 KB iOS queue.
pub fn run<F: std::future::Future<Output = ()> + 'static>(name: &str, job: impl FnOnce() -> F + Send + 'static) {
    let turn = turn::current();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                turn::during(turn, || rt.block_on(Box::pin(job())));
            }
        })
        .expect("account thread");
}

pub fn handle(command: &Value, storage: Option<Arc<HostStorage>>, events: &Events) -> Option<Value> {
    let Some(store) = storage else { return error("that needs a session with storage") };
    let text = |key: &str| command.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
    match command["type"].as_str() {
        Some("account") => {
            if account::has_old(&*store) {
                let (store, events) = (store.clone(), events.clone());
                run("old-sign-in", move || async move {
                    let Ok(seed) = seed_or_create(&*store) else { return };
                    if account::fresh(&*store, &seed.bytes).await.is_some() {
                        push(&events, account::status(&*store));
                    }
                });
            }
            Some(account::status(&*store))
        }
        Some("account_sign_in") => {
            let mut at = Where::new(text("device").unwrap_or(tr("Phone")), device_type(text("platform").unwrap_or_default()));
            if let (Some(issuer), Some(service)) = (text("issuer"), text("identity_service")) {
                (at.issuer, at.identity_service) = (issuer.into(), service.into());
            }
            let (register, adding) = (command["register"] == true, text("accounts").map(PathBuf::from));
            let (url, pkce) = account::sign_in_url(&at, register, adding.is_some() && !register);
            *PENDING.get().lock().expect("pending sign-in") = Some((pkce, at, adding));
            Some(json!({ "type": "account_sign_in", "url": url }))
        }
        Some("account_callback") => {
            let Some(query) = text("url").map(|u| u.split_once('?').map_or("", |(_, q)| q).to_string()) else { return error("account_callback needs the url") };
            let Some((pkce, at, adding)) = PENDING.get().lock().expect("pending sign-in").take() else { return error("No sign-in was waiting for this.") };
            let events = events.clone();
            run("account-sign-in", move || async move {
                let signed_in = async {
                    let tokens = account::exchange(&at, &query, &pkce).await?;
                    let mail = gryt_core::oidc::claims(&tokens.id_token).and_then(|c| c["email"].as_str().map(str::to_string));
                    if let Some(name) = adding.as_deref().zip(mail).and_then(|(dir, mail)| crate::accounts::signed_in_as(dir, &mail)) {
                        account::log_out(&at, &tokens).await;
                        return Err(trf!("{name} is already here.", name));
                    }
                    let seed = seed_or_create(&*store)?.bytes;
                    // The servers connected now are another account's, and can't pass the ask on.
                    let signed = if adding.is_some() { account::certify(at, tokens, &seed).await } else { certify(at, tokens, &seed).await };
                    account::save(&*store, Some(&signed?))?;
                    gryt_session::mls_dm::note_account_sign_in(&*store, gryt_core::pairing_relay::now_ms())
                };
                match signed_in.await {
                    Ok(()) => push(&events, account::status(&*store)),
                    Err(message) => push(&events, json!({ "type": "account", "signed_in": false, "needs_approval": message == tr(account::APPROVAL), "error": message })),
                }
            });
            None
        }
        Some("account_sign_out") => {
            let events = events.clone();
            run("account-sign-out", move || async move {
                let _ = account::sign_out(&*store).await;
                push(&events, account::status(&*store));
            });
            None
        }
        _ => None,
    }
}

// What the React Native app signed in with, as it's the same account service and the same phone.
pub fn keep_old(store: &dyn Storage, command: &Value) -> Result<(), String> {
    let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
    let Some(token) = text(&command["refresh_token"]).filter(|_| account::load(store).is_none()) else { return Ok(()) };
    let mut at = Where::new(text(&command["device"]).as_deref().unwrap_or(tr("Phone")), device_type(command["platform"].as_str().unwrap_or_default()));
    let own: Value = command["values"]["auth-server"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    at.issuer = text(&own["issuer"]).unwrap_or(at.issuer);
    at.identity_service = text(&own["identityUrl"]).unwrap_or(at.identity_service);
    account::remember_old(store, &token, &at)
}

pub fn adopt(store: &dyn Storage, tokens: &gryt_core::pairing_new_device::Tokens, from: Option<&gryt_core::pairing_envelope::Account>, device: &str, platform: &str) -> Result<(), String> {
    let refresh_token = tokens.refresh_token.clone().ok_or(tr("The sign-in gave no refresh token."))?;
    let expires_at_ms = gryt_core::pairing_relay::now_ms() + (tokens.expires_in.unwrap_or(300.0) * 1000.0) as i64;
    let tokens = gryt_core::oidc::Tokens { access_token: tokens.access_token.clone(), refresh_token, id_token: tokens.id_token.clone(), expires_at_ms };
    let mut at = Where::new(device, device_type(platform));
    if let Some(a) = from {
        (at.issuer, at.identity_service) = (a.issuer.clone(), a.identity_url.clone());
    }
    let seed = seed_or_create(store)?.bytes;
    // The pairing callback already runs inside a runtime, so the certificate request gets a thread of its own.
    let certified = std::thread::scope(|s| {
        s.spawn(|| tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(certify(at, tokens, &seed)))
            .join()
            .map_err(|_| "the certificate request crashed".to_string())?
    })?;
    account::save(store, Some(&certified))?;
    gryt_session::mls_dm::note_account_sign_in(store, gryt_core::pairing_relay::now_ms())
}

fn usage_summary(host: &str, usage: &gryt_core::cloud::Usage) -> Value {
    use gryt_core::{cloud, discord_import::format_file_size as size};
    let manage = usage.manage.starts_with('/') && !usage.manage.starts_with("//");
    json!({
        "type":"cloud_usage", "host":host, "available":true,
        "plan":cloud::plan_chip(usage), "cycle":cloud::cycle_label(&usage.cycle),
        "used":usage.storage.used.map(size), "limit":size(usage.storage.limit),
        "sent":usage.transfer.sent.map(size), "month":usage.transfer.month,
        "manage":manage.then(|| cloud::manage_url(usage))
    })
}

pub(super) fn cloud_usage(host: String, storage: Option<Arc<HostStorage>>, events: Events) {
    run("cloud-usage", move || async move {
        let summary = async {
            let store = storage.as_deref()?;
            let seed = store.seed().ok()??;
            let account = account::fresh(store, &seed).await?;
            let url = gryt_core::cloud::usage_url(&host);
            let response = gryt_core::http::send("GET", &url, 65536, Some(&account.tokens.access_token), None).await.ok()?;
            if response.status != 200 || account::load(store)?.certificate.sub != account.certificate.sub { return None; }
            Some(usage_summary(&host, &gryt_core::cloud::usage_from(&response.body)?))
        }.await;
        push(&events, summary.unwrap_or_else(|| json!({"type":"cloud_usage","host":host,"available":false})));
    });
}

#[test]
fn cloud_summary_preserves_missing_counts_and_uses_the_console_origin() {
    let mut usage = gryt_core::cloud::Usage { manage: "https://example.org".into(), ..Default::default() };
    let summary = usage_summary("server.gryt.host", &usage);
    assert!(summary["used"].is_null() && summary["sent"].is_null() && summary["manage"].is_null());
    usage.manage = "/servers/example".into();
    usage.transfer.sent = Some(0);
    let summary = usage_summary("server.gryt.host", &usage);
    assert_eq!(summary["manage"], "https://cloud.gryt.chat/servers/example");
    assert_eq!(summary["sent"], "0 B");
}
