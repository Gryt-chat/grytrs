//! `gryt-push`: the relay binary, configured from the environment like the TS one.

use std::sync::Arc;

use gryt_push::app::{App, Senders};

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("{e}");
    std::process::exit(1);
}

/// Where the parity script points a sender at its fakes. A release build refuses them, so nothing
/// can hand a signed assertion to another host.
fn test_url(name: &str, default: &str) -> String {
    match std::env::var(name).ok().filter(|v| !v.is_empty()) {
        Some(v) if cfg!(debug_assertions) => v,
        Some(_) => fail(format!("{name} is for tests and only a debug build reads it")),
        None => default.into(),
    }
}

#[tokio::main]
async fn main() {
    let mut cfg = gryt_push::config::Config::from_env().unwrap_or_else(|e| fail(e));
    let store = gryt_push::store::Store::open(&cfg.data_dir).unwrap_or_else(|e| fail(e));
    let mut senders = Senders::default();
    if let Some(apns) = cfg.apns.take() {
        gryt_push::apns::ApnsSender::new(apns).unwrap_or_else(|e| fail(e));
        gryt_push::log::warn("APNS_KEY is set, but APNs needs HTTP/2 and this build has none, so iOS is off");
    }
    if let Some(fcm) = cfg.fcm.take() {
        let (token_url, origin) = (test_url("PUSH_FCM_TOKEN_URL", gryt_push::fcm::TOKEN_URL), test_url("PUSH_FCM_ORIGIN", gryt_push::fcm::SEND_ORIGIN));
        let fcm = Arc::new(gryt_push::fcm::FcmSender::new(fcm, token_url, origin).unwrap_or_else(|e| fail(e)));
        senders.android = Some(Box::new(move |token, alert, opens| {
            let fcm = fcm.clone();
            Box::pin(async move { fcm.send(&token, &alert, opens, gryt_push::now_ms()).await })
        }));
    }
    let app = Arc::new(App::new(cfg, store, senders, gryt_push::now_ms));
    if let Err(e) = gryt_push::server::run(app).await {
        fail(e);
    }
}
