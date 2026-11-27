use gryt_server::{Config, serve};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    if let Some(code) = gryt_server::cli::run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    let cfg = Config::from_env();
    if let Some(e) = cfg.startup_error() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    let db = gryt_server::db::open(&cfg.data_dir).inspect_err(|e| eprintln!("SQLite initialization failed: {e}")).ok();
    match gryt_server::auth::server_key::ServerKey::load(&cfg.data_dir) {
        Ok(k) => eprintln!("Server identity key ready ({})", k.key_id),
        Err(e) => eprintln!("Server identity initialization failed: {e}"),
    }
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    eprintln!("gryt-server listening on {}", listener.local_addr()?);
    let r = tokio::select! {
        r = serve(listener, cfg, db) => r,
        _ = tokio::signal::ctrl_c() => Ok(()),
        _ = terminated() => Ok(()),
    };
    gryt_server::mdns::stop().await;
    r
}

/// SIGTERM, as TS handles it beside SIGINT. shortcut: Windows has no SIGTERM, so only ctrl_c ends it there.
async fn terminated() {
    #[cfg(unix)]
    if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        s.recv().await;
        return;
    }
    std::future::pending::<()>().await
}
