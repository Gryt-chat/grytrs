//! `gryt-push`: the relay binary, configured from the environment like the TS one.

use std::sync::Arc;

use gryt_push::app::{App, Senders};

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("{e}");
    std::process::exit(1);
}

#[tokio::main]
async fn main() {
    let cfg = gryt_push::config::Config::from_env().unwrap_or_else(|e| fail(e));
    let store = gryt_push::store::Store::open(&cfg.data_dir).unwrap_or_else(|e| fail(e));
    let senders = Senders::default();
    let app = Arc::new(App::new(cfg, store, senders, gryt_push::now_ms));
    if let Err(e) = gryt_push::server::run(app).await {
        fail(e);
    }
}
